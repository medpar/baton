//! Windows backend.
//!
//! Coordinates are physical pixels in the virtual-screen space: every call
//! that reads or writes positions runs with per-monitor-v2 DPI awareness on
//! the calling thread (see [`DpiScope`]), which also matches the coordinates
//! low-level mouse hooks report.

mod ddc;
pub mod helper;
mod inject;
mod llhook;

use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use baton_core::geometry::{Display, Point, Rect};
use parking_lot::Mutex;
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LPARAM, POINT, RECT,
};
use windows_sys::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows_sys::Win32::System::Power::{
    ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, PowerClearRequest, PowerCreateRequest,
    PowerRequestSystemRequired, PowerSetRequest, SetThreadExecutionState,
};
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
};
use windows_sys::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};
use windows_sys::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor,
    MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, MONITORINFOF_PRIMARY, SetCursorPos,
};
use windows_sys::core::BOOL;

use crate::{PermissionKind, Permissions};

pub use ddc::{ddc_get_input, ddc_monitors, ddc_set_input};
pub use inject::Injector;
pub use llhook::{HookHandle, recent_external_input, recent_logitech_pointer, start_hook};

/// Marks input Baton injects (`dwExtraInfo`) so its own hooks can recognise it.
pub(crate) const INJECT_MAGIC: usize = 0x4241_544F; // "BATO"

/// Switches the calling thread to per-monitor-v2 DPI awareness for its
/// lifetime and restores the previous context on drop.
pub(crate) struct DpiScope(DPI_AWARENESS_CONTEXT);

impl DpiScope {
    pub(crate) fn enter() -> Self {
        // SAFETY: changes only the calling thread's DPI context; restored in Drop.
        let old =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        Self(old)
    }
}

impl Drop for DpiScope {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: restores the context returned by SetThreadDpiAwarenessContext.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

/// NUL-terminated UTF-16 copy of `s`.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// String from a NUL-terminated UTF-16 buffer.
pub(crate) fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

unsafe extern "system" fn collect_monitor(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    if data != 0 {
        // SAFETY: `data` is the `&mut Vec<HMONITOR>` passed by `monitor_handles`,
        // alive for the whole EnumDisplayMonitors call.
        let v = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
        v.push(hmon);
    }
    1
}

/// Every monitor of the virtual desktop.
pub(crate) fn monitor_handles() -> Vec<HMONITOR> {
    let mut v: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only pushes into `v`, which outlives the call.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect_monitor),
            &mut v as *mut Vec<HMONITOR> as LPARAM,
        );
    }
    v
}

pub(crate) struct MonitorDesc {
    /// GDI device name, e.g. `\\.\DISPLAY1`.
    pub device: String,
    pub rect: RECT,
    pub primary: bool,
    pub dpi: u32,
}

pub(crate) fn monitor_info(h: HMONITOR) -> Option<MonitorDesc> {
    // SAFETY: MONITORINFOEXW is plain data; cbSize announces the extended layout.
    let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `info` is a valid MONITORINFOEXW whose first member is MONITORINFO.
    if unsafe { GetMonitorInfoW(h, (&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>()) } == 0
    {
        return None;
    }
    let (mut dx, mut dy) = (96u32, 96u32);
    // SAFETY: out-parameters are locals; failure leaves the 96 dpi defaults.
    if unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } != 0 || dx == 0 {
        dx = 96;
    }
    let _ = dy;
    Some(MonitorDesc {
        device: from_wide(&info.szDevice),
        rect: info.monitorInfo.rcMonitor,
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        dpi: dx,
    })
}

/// `DeviceString` of the monitor attached to a GDI device (often "Generic
/// PnP Monitor" when no monitor driver is installed).
fn device_string(device: &str) -> Option<String> {
    let name = wide(device);
    // SAFETY: DISPLAY_DEVICEW is plain data; `cb` announces its size.
    let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
    dd.cb = size_of::<DISPLAY_DEVICEW>() as u32;
    // SAFETY: `name` is NUL-terminated and `dd` is a valid out-buffer.
    if unsafe { EnumDisplayDevicesW(name.as_ptr(), 0, &mut dd, 0) } == 0 {
        return None;
    }
    let s = from_wide(&dd.DeviceString);
    if s.is_empty() { None } else { Some(s) }
}

/// Trailing number of `\\.\DISPLAY3`.
fn display_number(device: &str) -> Option<u32> {
    let digits: String = device
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse().ok()
}

pub fn displays() -> Vec<Display> {
    let _dpi = DpiScope::enter();
    let names: HashMap<String, (String, bool)> = ddc::friendly_names();
    monitor_handles()
        .into_iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let m = monitor_info(h)?;
            let (name, builtin) = names
                .get(&m.device)
                .cloned()
                .filter(|(n, _)| !n.is_empty())
                .unwrap_or_else(|| {
                    (
                        device_string(&m.device).unwrap_or_else(|| m.device.clone()),
                        false,
                    )
                });
            let r = m.rect;
            Some(Display {
                id: display_number(&m.device).unwrap_or(i as u32 + 1),
                rect: Rect::new(
                    r.left as f64,
                    r.top as f64,
                    (r.right - r.left) as f64,
                    (r.bottom - r.top) as f64,
                ),
                scale: m.dpi as f64 / 96.0,
                primary: m.primary,
                builtin,
                name,
            })
        })
        .collect()
}

pub fn cursor_pos() -> Option<Point> {
    let _dpi = DpiScope::enter();
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: plain query into a local.
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return None;
    }
    Some(Point::new(p.x as f64, p.y as f64))
}

pub fn warp_cursor(p: Point) {
    let _dpi = DpiScope::enter();
    // SAFETY: plain user32 call.
    unsafe {
        SetCursorPos(p.x.round() as i32, p.y.round() as i32);
    }
}

/// No-op on Windows: while mouse input is forwarded the low-level hook
/// swallows every physical move, so the cursor already stays put.
pub fn set_cursor_frozen(_frozen: bool) {}

// ---------------------------------------------------------------------------
// Permissions (Windows needs none for hooks or SendInput)
// ---------------------------------------------------------------------------

pub fn permissions() -> Permissions {
    Permissions {
        accessibility: true,
        input_monitoring: true,
        post_events: true,
    }
}

pub fn request_permissions() {}

pub fn open_permission_settings(kind: PermissionKind) {
    if kind == PermissionKind::LocalNetwork {
        let _ = std::process::Command::new("explorer.exe")
            .arg("ms-settings:network-status")
            .spawn();
    }
}

// ---------------------------------------------------------------------------
// Power and session
// ---------------------------------------------------------------------------

/// Power request handle (as usize so the static is Send).
static AWAKE: Mutex<Option<usize>> = Mutex::new(None);

fn reason_string() -> *mut u16 {
    // The reason string must stay valid while the request exists: keep one
    // leaked copy for the process lifetime.
    static REASON: OnceLock<usize> = OnceLock::new();
    *REASON.get_or_init(|| {
        let buf: &'static mut [u16] =
            Box::leak(wide("Baton: another computer is in use").into_boxed_slice());
        buf.as_mut_ptr() as usize
    }) as *mut u16
}

/// Keep the system from idle-sleeping (the display may still turn off).
pub fn set_keep_awake(on: bool) {
    let mut g = AWAKE.lock();
    match (on, *g) {
        (true, None) => {
            let ctx = REASON_CONTEXT {
                Version: 0, // POWER_REQUEST_CONTEXT_VERSION
                Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
                Reason: REASON_CONTEXT_0 {
                    SimpleReasonString: reason_string(),
                },
            };
            // SAFETY: `ctx` and its string are valid for the call.
            let h: HANDLE = unsafe { PowerCreateRequest(&ctx) };
            if h.is_null() || h == INVALID_HANDLE_VALUE {
                return;
            }
            // SAFETY: `h` is the request just created.
            if unsafe { PowerSetRequest(h, PowerRequestSystemRequired) } != 0 {
                *g = Some(h as usize);
            } else {
                // SAFETY: closing the handle we own.
                unsafe { CloseHandle(h) };
            }
        }
        (false, Some(h)) => {
            let h = h as HANDLE;
            // SAFETY: `h` is the request created above; cleared then closed once.
            unsafe {
                PowerClearRequest(h, PowerRequestSystemRequired);
                CloseHandle(h);
            }
            *g = None;
        }
        _ => {}
    }
}

/// Reset the system and display idle timers once.
pub fn declare_user_activity() {
    // SAFETY: plain kernel32 call without ES_CONTINUOUS (one-shot reset).
    unsafe {
        SetThreadExecutionState(ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
    }
}

/// The workstation is locked (or the secure desktop is up) when the input
/// desktop is not "Default"; failing to open it counts as locked.
pub fn screen_locked() -> bool {
    // SAFETY: opens the input desktop read-only; closed below.
    let h = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
    if h.is_null() {
        return true;
    }
    let mut buf = [0u16; 64];
    let mut needed = 0u32;
    // SAFETY: `buf` is a writable buffer of the announced size.
    let ok = unsafe {
        GetUserObjectInformationW(
            h as HANDLE,
            UOI_NAME,
            buf.as_mut_ptr().cast(),
            (buf.len() * 2) as u32,
            &mut needed,
        )
    };
    // SAFETY: closing the desktop handle opened above.
    unsafe { CloseDesktop(h) };
    if ok == 0 {
        return false;
    }
    !from_wide(&buf).eq_ignore_ascii_case("Default")
}

/// macOS-only concept (Secure Keyboard Entry); never active on Windows.
pub fn secure_input_active() -> bool {
    false
}

pub fn computer_name() -> String {
    let mut size = 0u32;
    // SAFETY: first call only reports the required size (incl. NUL).
    unsafe { GetComputerNameExW(ComputerNameDnsHostname, null_mut(), &mut size) };
    if size == 0 {
        return "Windows PC".into();
    }
    let mut buf = vec![0u16; size as usize + 1];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` UTF-16 units.
    if unsafe { GetComputerNameExW(ComputerNameDnsHostname, buf.as_mut_ptr(), &mut len) } == 0 {
        return "Windows PC".into();
    }
    let name = from_wide(&buf);
    if name.is_empty() {
        "Windows PC".into()
    } else {
        name
    }
}

/// Seconds since the last keyboard or mouse input in this session.
/// Not detected on Windows (laptops there are usually used open).
pub fn lid_closed() -> bool {
    false
}

pub fn idle_seconds() -> f64 {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: plain queries into a correctly sized local struct.
    unsafe {
        if GetLastInputInfo(&mut info) == 0 {
            return 0.0;
        }
        GetTickCount().wrapping_sub(info.dwTime) as f64 / 1000.0
    }
}

pub fn clipboard_change_count() -> u64 {
    // SAFETY: plain user32 query.
    unsafe { GetClipboardSequenceNumber() as u64 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_roundtrip() {
        let w = wide("DISPLAY1");
        assert_eq!(*w.last().unwrap(), 0);
        assert_eq!(from_wide(&w), "DISPLAY1");
        assert_eq!(display_number(r"\\.\DISPLAY12"), Some(12));
        assert_eq!(display_number("none"), None);
    }
}
