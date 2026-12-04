//! Low-level keyboard and mouse hooks plus raw mouse input, all on one
//! dedicated thread with its own message loop.
//!
//! The low-level hooks see every event before applications and can swallow
//! it. Raw input (WM_INPUT, `RIDEV_INPUTSINK`) supplies real device deltas:
//! the hook only reports cursor positions, which stop changing when the
//! pointer is pushed against a screen edge or when moves are swallowed while
//! the mouse is forwarded.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::JoinHandle;

use baton_core::geometry::Point;
use baton_core::keys::{self, Key};
use windows_sys::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
    WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC_EX, MapVirtualKeyW};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_DEVICENAME,
    RIM_TYPEKEYBOARD, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG, MSLLHOOKSTRUCT,
    PM_NOREMOVE, PeekMessageW, PostThreadMessageW, RegisterClassW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_INPUT, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_USER, WM_XBUTTONDOWN,
    WM_XBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP, XBUTTON2,
};

use super::{INJECT_MAGIC, wide};
use crate::SysError;
use crate::hook::{EventTx, HookCore, HookEvent, HookShared};

/// Upper bound on accumulated raw movement between two hook events.
const RAW_CAP: f64 = 10_000.0;
/// Physical hook moves without any raw event before raw input is declared
/// dead (another component of the process may have taken the registration).
const RAW_DEAD_AFTER: u32 = 64;

struct Ctx {
    core: HookCore,
    /// Raw input is registered and still delivering.
    raw_ok: bool,
    /// Physical hook moves seen since the last raw event.
    moves_since_raw: u32,
    raw_acc: (f64, f64),
    last_pos: Option<(i32, i32)>,
    pressed: HashSet<Key>,
    forwarding_mouse: bool,
}

impl Ctx {
    fn new(core: HookCore) -> Self {
        Self {
            core,
            raw_ok: false,
            moves_since_raw: 0,
            raw_acc: (0.0, 0.0),
            last_pos: None,
            pressed: HashSet::new(),
            forwarding_mouse: false,
        }
    }

    fn sync_forwarding(&mut self) -> bool {
        let (_, mouse) = self.core.shared().forwarding();
        if mouse != self.forwarding_mouse {
            self.forwarding_mouse = mouse;
            self.raw_acc = (0.0, 0.0);
        }
        mouse
    }

    fn on_key(&mut self, vk: u32, scan_code: u32, flags: u32, extra: usize, down: bool) -> bool {
        let injected = extra == INJECT_MAGIC;
        let mut extended = flags & LLKHF_EXTENDED != 0;
        let mut scan = (scan_code & 0xFFFF) as u16;
        if scan == 0 {
            // Some software injects by virtual key only; derive the scan code.
            // SAFETY: pure table lookup in user32.
            let sc = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX) };
            extended = sc & 0xFF00 == 0xE000;
            scan = (sc & 0xFF) as u16;
        }
        match keys::from_win(scan, extended, vk as u16) {
            Some(key) => {
                let repeat = down && !injected && self.pressed.contains(&key);
                if !injected {
                    if down {
                        self.pressed.insert(key);
                    } else {
                        self.pressed.remove(&key);
                    }
                }
                self.core.on_key(key, down, repeat, injected)
            }
            // Unmapped keys (e.g. the fake Ctrl Windows adds to AltGr) stay
            // local, unless the keyboard is being forwarded.
            None => !injected && self.core.shared().forwarding().0,
        }
    }

    fn on_mouse(&mut self, msg: u32, pt: POINT, data: u32, extra: usize) -> bool {
        let injected = extra == INJECT_MAGIC;
        let hi = (data >> 16) as u16;
        match msg {
            WM_MOUSEMOVE => self.on_move(pt, injected),
            WM_LBUTTONDOWN => self.core.on_button(0, true, injected),
            WM_LBUTTONUP => self.core.on_button(0, false, injected),
            WM_RBUTTONDOWN => self.core.on_button(1, true, injected),
            WM_RBUTTONUP => self.core.on_button(1, false, injected),
            WM_MBUTTONDOWN => self.core.on_button(2, true, injected),
            WM_MBUTTONUP => self.core.on_button(2, false, injected),
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let button = if hi == XBUTTON2 { 4 } else { 3 };
                self.core.on_button(button, msg == WM_XBUTTONDOWN, injected)
            }
            WM_MOUSEWHEEL => self.core.on_wheel(0.0, hi as i16 as f64, injected),
            WM_MOUSEHWHEEL => self.core.on_wheel(hi as i16 as f64, 0.0, injected),
            _ => false,
        }
    }

    fn on_move(&mut self, pt: POINT, injected: bool) -> bool {
        let forward_mouse = self.sync_forwarding();
        let pos = Point::new(pt.x as f64, pt.y as f64);
        if !injected {
            self.moves_since_raw = self.moves_since_raw.saturating_add(1);
            if self.raw_ok && self.moves_since_raw > RAW_DEAD_AFTER {
                self.raw_ok = false;
            }
        }
        if !injected && forward_mouse {
            if !self.raw_ok {
                // No raw input: the hook reports where the cursor would go,
                // while the swallowed move leaves the real cursor in place.
                let mut cur = POINT { x: 0, y: 0 };
                // SAFETY: plain query into a local.
                let d = if unsafe { GetCursorPos(&mut cur) } != 0 {
                    ((pt.x - cur.x) as f64, (pt.y - cur.y) as f64)
                } else {
                    (0.0, 0.0)
                };
                self.core.on_mouse_move(pos, d, false);
            }
            // With raw input, WM_INPUT forwards the movement.
            return true;
        }
        let delta = if !injected && self.raw_ok {
            std::mem::take(&mut self.raw_acc)
        } else {
            match self.last_pos {
                Some((x, y)) => ((pt.x - x) as f64, (pt.y - y) as f64),
                None => (0.0, 0.0),
            }
        };
        self.last_pos = Some((pt.x, pt.y));
        self.core.on_mouse_move(pos, delta, injected)
    }

    /// A relative movement reported by a physical mouse through raw input.
    fn on_raw(&mut self, dx: i32, dy: i32) {
        self.moves_since_raw = 0;
        let forward_mouse = self.sync_forwarding();
        if forward_mouse {
            let mut cur = POINT { x: 0, y: 0 };
            // SAFETY: plain query into a local.
            unsafe { GetCursorPos(&mut cur) };
            self.core.on_mouse_move(
                Point::new(cur.x as f64, cur.y as f64),
                (dx as f64, dy as f64),
                false,
            );
        } else {
            self.raw_acc.0 = (self.raw_acc.0 + dx as f64).clamp(-RAW_CAP, RAW_CAP);
            self.raw_acc.1 = (self.raw_acc.1 + dy as f64).clamp(-RAW_CAP, RAW_CAP);
        }
    }
}

thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

/// Run `f` on this thread's context. Never panics: a missing or busy
/// context, or a panic inside `f`, yields `None`.
fn with_ctx<R>(f: impl FnOnce(&mut Ctx) -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(|| {
        CTX.try_with(|c| {
            let mut b = c.try_borrow_mut().ok()?;
            let ctx = b.as_mut()?;
            Some(f(ctx))
        })
        .ok()
        .flatten()
    }))
    .ok()
    .flatten()
}

fn set_ctx(value: Option<Ctx>) {
    let _ = CTX.try_with(|c| {
        if let Ok(mut b) = c.try_borrow_mut() {
            *b = value;
        }
    });
}

/// When an external (USB or Bluetooth) keyboard / pointing device last sent
/// input, in `time::now_ms` (0 = not yet). Windows keeps paired Bluetooth
/// devices listed while they are connected elsewhere, so "external devices
/// present" is judged by recent input rather than by enumeration.
static LAST_EXTERNAL_KEY_MS: AtomicU64 = AtomicU64::new(0);
static LAST_EXTERNAL_POINTER_MS: AtomicU64 = AtomicU64::new(0);
static LAST_LOGITECH_POINTER_MS: AtomicU64 = AtomicU64::new(0);

/// What a raw input device is.
#[derive(Clone, Copy, Default)]
struct DeviceKind {
    external: bool,
    logitech: bool,
}

thread_local! {
    /// Raw input device handle → what it is.
    static DEVICES: RefCell<HashMap<usize, DeviceKind>> = RefCell::new(HashMap::new());
}

/// External keyboard / pointer input seen within the last `window_ms`.
pub fn recent_external_input(window_ms: u64) -> (bool, bool) {
    let now = crate::time::now_ms();
    let fresh = |t: u64| t != 0 && now.saturating_sub(t) <= window_ms;
    (
        fresh(LAST_EXTERNAL_KEY_MS.load(Ordering::Relaxed)),
        fresh(LAST_EXTERNAL_POINTER_MS.load(Ordering::Relaxed)),
    )
}

/// A Logitech mouse moved within the last `window_ms`. Windows keeps a
/// paired Bluetooth mouse listed while it is connected to another computer,
/// so its input is the quick sign that it is connected here now.
pub fn recent_logitech_pointer(window_ms: u64) -> bool {
    let t = LAST_LOGITECH_POINTER_MS.load(Ordering::Relaxed);
    t != 0 && crate::time::now_ms().saturating_sub(t) <= window_ms
}

/// USB and Bluetooth devices carry a vendor id in their interface path:
/// `HID#VID_046D&PID_…` (USB), `HID#{00001812-…}_Dev_VID&…` (Bluetooth LE),
/// `HID#{00001124-…}_VID&…` (Bluetooth). A laptop's own keyboard (`ACPI#…`)
/// and touchpad (`HID#ELAN…`, `HID#VEN_SYNA…`, I2C/SPI) have none.
pub(crate) fn path_is_external(path: &str) -> bool {
    let p = path.to_ascii_uppercase();
    p.contains("VID_") || p.contains("_VID&")
}

/// Logitech's vendor id 046D: `VID_046D` (USB), `_VID&02046D` (Bluetooth LE,
/// with the Bluetooth SIG source prefix) or `_VID&0002046D` (Bluetooth).
pub(crate) fn path_is_logitech(path: &str) -> bool {
    let p = path.to_ascii_uppercase();
    p.contains("VID_046D")
        || p.split("_VID&").skip(1).any(|rest| {
            rest.split(['_', '&', '#'])
                .next()
                .is_some_and(|v| v.ends_with("046D"))
        })
}

fn device_path(device: HANDLE) -> Option<String> {
    let mut len: u32 = 0;
    // SAFETY: size query with a null buffer; `len` receives UTF-16 units.
    unsafe { GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, null_mut(), &mut len) };
    if len == 0 || len > 4096 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` holds the `len` UTF-16 units Windows asked for.
    let n = unsafe {
        GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, buf.as_mut_ptr().cast(), &mut len)
    };
    if n == 0 || n == u32::MAX {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn device_kind(device: HANDLE) -> DeviceKind {
    let key = device as usize;
    let cached = DEVICES
        .try_with(|m| m.try_borrow().ok().and_then(|m| m.get(&key).copied()))
        .ok()
        .flatten();
    if let Some(v) = cached {
        return v;
    }
    let kind = device_path(device)
        .map(|p| DeviceKind {
            external: path_is_external(&p),
            logitech: path_is_logitech(&p),
        })
        .unwrap_or_default();
    let _ = DEVICES.try_with(|m| {
        if let Ok(mut m) = m.try_borrow_mut() {
            if m.len() > 64 {
                m.clear();
            }
            m.insert(key, kind);
        }
    });
    kind
}

fn note_device_input(kind: u32, device: HANDLE) {
    let (slot, mouse) = match kind {
        RIM_TYPEKEYBOARD => (&LAST_EXTERNAL_KEY_MS, false),
        RIM_TYPEMOUSE => (&LAST_EXTERNAL_POINTER_MS, true),
        _ => return,
    };
    let d = device_kind(device);
    if d.external {
        let now = crate::time::now_ms().max(1);
        slot.store(now, Ordering::Relaxed);
        if mouse && d.logitech {
            LAST_LOGITECH_POINTER_MS.store(now, Ordering::Relaxed);
        }
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT valid for this call.
        let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let (vk, scan, flags, extra) = (kb.vkCode, kb.scanCode, kb.flags, kb.dwExtraInfo);
        let msg = wparam as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        if with_ctx(|ctx| ctx.on_key(vk, scan, flags, extra, down)).unwrap_or(false) {
            return 1;
        }
    }
    // SAFETY: passes the event on with the original arguments.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        // SAFETY: for HC_ACTION, lparam points to an MSLLHOOKSTRUCT valid for this call.
        let ms = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        let (pt, data, extra) = (ms.pt, ms.mouseData, ms.dwExtraInfo);
        if with_ctx(|ctx| ctx.on_mouse(wparam as u32, pt, data, extra)).unwrap_or(false) {
            return 1;
        }
    }
    // SAFETY: passes the event on with the original arguments.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn raw_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT {
        // SAFETY: RAWINPUT is plain data; all-zero is a valid value.
        let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
        let mut size = size_of::<RAWINPUT>() as u32;
        // SAFETY: lparam is this WM_INPUT's HRAWINPUT; `raw` is a buffer of `size` bytes.
        let n = unsafe {
            GetRawInputData(
                lparam as HRAWINPUT,
                RID_INPUT,
                (&mut raw as *mut RAWINPUT).cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        // Injected input (ours included) has no device handle.
        let real = n != u32::MAX
            && n as usize >= size_of::<RAWINPUTHEADER>()
            && !raw.header.hDevice.is_null();
        if real {
            let (kind, device) = (raw.header.dwType, raw.header.hDevice);
            let _ = catch_unwind(AssertUnwindSafe(|| note_device_input(kind, device)));
        }
        if real && raw.header.dwType == RIM_TYPEMOUSE {
            // SAFETY: dwType says the union holds a RAWMOUSE.
            let (flags, dx, dy) = unsafe {
                (
                    raw.data.mouse.usFlags,
                    raw.data.mouse.lLastX,
                    raw.data.mouse.lLastY,
                )
            };
            if flags & MOUSE_MOVE_ABSOLUTE == 0 && (dx != 0 || dy != 0) {
                with_ctx(|ctx| ctx.on_raw(dx, dy));
            }
        }
    }
    // SAFETY: default processing (also performs WM_INPUT cleanup).
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Hidden window that receives WM_INPUT for the hook thread.
fn create_raw_window(hinst: HINSTANCE) -> HWND {
    let class = wide("BatonRawInput");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(raw_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: null_mut(),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class.as_ptr(),
    };
    // SAFETY: `wc` and the class name are valid for the call; Windows copies them.
    let atom = unsafe { RegisterClassW(&wc) };
    // SAFETY: plain error query.
    if atom == 0 && unsafe { GetLastError() } != ERROR_CLASS_ALREADY_EXISTS {
        return null_mut();
    }
    // SAFETY: never shown (no WS_VISIBLE); destroyed by the hook thread.
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    }
}

/// Mice (for real movement deltas) and keyboards (to tell external devices
/// from the laptop's own). Returns whether the mouse registration worked.
fn register_raw(hwnd: HWND) -> bool {
    let rids = [
        RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x02,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        },
        RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x06,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        },
    ];
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    // SAFETY: `rids` holds two valid RAWINPUTDEVICEs.
    if unsafe { RegisterRawInputDevices(rids.as_ptr(), 2, size) } != 0 {
        return true;
    }
    // SAFETY: the first entry alone (mouse).
    unsafe { RegisterRawInputDevices(rids.as_ptr(), 1, size) != 0 }
}

fn unregister_raw() {
    let rids = [0x02u16, 0x06].map(|usage| RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: usage,
        dwFlags: RIDEV_REMOVE,
        hwndTarget: null_mut(),
    });
    // SAFETY: two valid RAWINPUTDEVICEs.
    unsafe { RegisterRawInputDevices(rids.as_ptr(), 2, size_of::<RAWINPUTDEVICE>() as u32) };
}

fn unhook(h: HHOOK) {
    if !h.is_null() {
        // SAFETY: a hook installed by this thread, removed once.
        unsafe { UnhookWindowsHookEx(h) };
    }
}

/// Running input hooks. Dropping it stops the hook thread.
pub struct HookHandle {
    thread_id: AtomicU32,
    alive: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl HookHandle {
    pub fn is_running(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub fn stop(&mut self) {
        let tid = self.thread_id.swap(0, Ordering::AcqRel);
        if tid != 0 {
            // SAFETY: the hook thread created its queue before reporting ready.
            unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) };
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for HookHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start_hook(shared: Arc<HookShared>, tx: EventTx) -> Result<HookHandle, SysError> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
    let alive = Arc::new(AtomicBool::new(true));
    let alive_t = alive.clone();
    let stop_tx = tx.clone();
    let thread = std::thread::Builder::new()
        .name("baton-hook".into())
        .spawn(move || {
            // SAFETY: best effort; fails harmlessly when the process already
            // chose an awareness (e.g. through its manifest).
            unsafe {
                SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            }
            // SAFETY: plain kernel32 query.
            let tid = unsafe { GetCurrentThreadId() };
            // SAFETY: MSG is plain data; all-zero is valid.
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            // Create this thread's message queue before anyone posts to it.
            // SAFETY: valid out-buffer; removes nothing.
            unsafe { PeekMessageW(&mut msg, null_mut(), WM_USER, WM_USER, PM_NOREMOVE) };

            set_ctx(Some(Ctx::new(HookCore::new(shared, tx))));
            // SAFETY: handle of the running executable.
            let hinst = unsafe { GetModuleHandleW(null()) };
            // SAFETY: hook procedures are 'static functions; removed below.
            let kb = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), hinst, 0) };
            // SAFETY: as above.
            let ms = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0) };
            if kb.is_null() || ms.is_null() {
                // SAFETY: plain error query.
                let err = unsafe { GetLastError() };
                unhook(kb);
                unhook(ms);
                set_ctx(None);
                alive_t.store(false, Ordering::Release);
                let _ = ready_tx.send(Err(format!("cannot install the input hooks (error {err})")));
                return;
            }

            let hwnd = create_raw_window(hinst);
            let raw_ok = !hwnd.is_null() && register_raw(hwnd);
            with_ctx(|ctx| ctx.raw_ok = raw_ok);
            let _ = ready_tx.send(Ok(tid));

            loop {
                // SAFETY: valid MSG buffer; this thread owns its queue.
                let r = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
                if r == 0 || r == -1 {
                    break;
                }
                // SAFETY: dispatching a message this thread just retrieved.
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            unhook(kb);
            unhook(ms);
            if raw_ok {
                unregister_raw();
            }
            if !hwnd.is_null() {
                // SAFETY: window created by this thread.
                unsafe { DestroyWindow(hwnd) };
            }
            set_ctx(None);
            alive_t.store(false, Ordering::Release);
            let _ = stop_tx.send(HookEvent::Stopped("input hook stopped".into()));
        })
        .map_err(|e| SysError::Other(e.to_string()))?;
    match ready_rx.recv() {
        Ok(Ok(tid)) => Ok(HookHandle {
            thread_id: AtomicU32::new(tid),
            alive,
            thread: Some(thread),
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(SysError::Permission(e))
        }
        Err(_) => Err(SysError::Other("input hook thread exited".into())),
    }
}

#[cfg(test)]
mod device_path_tests {
    use super::{path_is_external, path_is_logitech};

    #[test]
    fn classifies_device_paths() {
        let mx_ble = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&02046d_PID&b034_REV&0007_e1b2c3d4e5f6&Col01#a&1b2c3d4&0&0000#{378de44c-56ef-11d1-bc8c-00a0c91405dd}";
        let logi_usb = r"\\?\HID#VID_046D&PID_C52B&MI_00#7&2a3b4c5d&0&0000#{378de44c-56ef-11d1-bc8c-00a0c91405dd}";
        let classic_bt = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002046d_PID&b015&Col01#8&1a2b3c&0&0000#{378de44c}";
        let nuphy_ble = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&0219fa_PID&0b11_REV&0001#{378de44c}";
        let touchpad = r"\\?\HID#ELAN0788&Col02#5&2b4c1a7&0&0001#{378de44c}";
        let keyboard = r"\\?\ACPI#HPQ8002#4&1a2b3c4d&0#{884b96c3}";
        for p in [mx_ble, logi_usb, classic_bt] {
            assert!(path_is_external(p) && path_is_logitech(p), "{p}");
        }
        assert!(path_is_external(nuphy_ble) && !path_is_logitech(nuphy_ble));
        for p in [touchpad, keyboard] {
            assert!(!path_is_external(p) && !path_is_logitech(p), "{p}");
        }
    }
}
