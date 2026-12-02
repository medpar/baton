//! A small native overlay naming the computer you just switched to (also
//! used for lock/pause feedback and errors from shortcuts). Native on both
//! platforms so it costs nothing while hidden.

use std::time::Duration;

use tauri::AppHandle;

const VISIBLE: Duration = Duration::from_millis(1100);

pub fn show(app: &AppHandle, text: String) {
    if crate::diag::off("hud") {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            let generation = mac::show(&text);
            std::thread::spawn(move || {
                std::thread::sleep(VISIBLE);
                let _ = h.run_on_main_thread(move || mac::hide(generation));
            });
        });
    }
    #[cfg(windows)]
    {
        let _ = app;
        win::show(text);
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (app, text);
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::{Cell, RefCell};

    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSBackingStoreType, NSColor, NSEvent, NSFont, NSFontWeightSemibold, NSPanel, NSScreen,
        NSStatusWindowLevel, NSTextAlignment, NSTextField, NSVisualEffectBlendingMode,
        NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
        NSWindowCollectionBehavior, NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    const HEIGHT: f64 = 54.0;

    struct Hud {
        panel: Retained<NSPanel>,
        effect: Retained<NSVisualEffectView>,
        label: Retained<NSTextField>,
    }

    thread_local! {
        static HUD: RefCell<Option<Hud>> = const { RefCell::new(None) };
        static GENERATION: Cell<u64> = const { Cell::new(0) };
    }

    fn create(mtm: MainThreadMarker) -> Hud {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(240.0, HEIGHT));
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect,
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setIgnoresMouseEvents(true);
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        // SAFETY: the panel is kept alive by our Retained handle.
        unsafe { panel.setReleasedWhenClosed(false) };

        let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), rect);
        effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
        effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        effect.setState(NSVisualEffectState::Active);
        effect.setWantsLayer(true);
        if let Some(layer) = effect.layer() {
            layer.setCornerRadius(16.0);
            layer.setMasksToBounds(true);
        }
        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        // SAFETY: reading an AppKit constant.
        let weight = unsafe { NSFontWeightSemibold };
        label.setFont(Some(&NSFont::systemFontOfSize_weight(17.0, weight)));
        label.setTextColor(Some(&NSColor::labelColor()));
        label.setAlignment(NSTextAlignment::Center);
        effect.addSubview(&label);
        panel.setContentView(Some(&effect));
        Hud {
            panel,
            effect,
            label,
        }
    }

    pub fn show(text: &str) -> u64 {
        let Some(mtm) = MainThreadMarker::new() else {
            return 0;
        };
        HUD.with(|cell| {
            let mut slot = cell.borrow_mut();
            let hud = slot.get_or_insert_with(|| create(mtm));
            hud.label.setStringValue(&NSString::from_str(text));
            let fit = hud.label.fittingSize();
            let w = (fit.width + 56.0).clamp(180.0, 640.0);
            let mouse = NSEvent::mouseLocation();
            let screen = NSScreen::screens(mtm)
                .iter()
                .find(|s| {
                    let f = s.frame();
                    mouse.x >= f.origin.x
                        && mouse.x < f.origin.x + f.size.width
                        && mouse.y >= f.origin.y
                        && mouse.y < f.origin.y + f.size.height
                })
                .or_else(|| NSScreen::mainScreen(mtm));
            let Some(screen) = screen else { return };
            let f = screen.visibleFrame();
            let frame = NSRect::new(
                NSPoint::new(
                    f.origin.x + (f.size.width - w) / 2.0,
                    f.origin.y + f.size.height * 0.16,
                ),
                NSSize::new(w, HEIGHT),
            );
            hud.panel.setFrame_display(frame, true);
            hud.effect
                .setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, HEIGHT)));
            hud.label.setFrame(NSRect::new(
                NSPoint::new(12.0, (HEIGHT - fit.height) / 2.0),
                NSSize::new(w - 24.0, fit.height),
            ));
            hud.panel.setAlphaValue(1.0);
            hud.panel.orderFrontRegardless();
        });
        GENERATION.with(|g| {
            let n = g.get() + 1;
            g.set(n);
            n
        })
    }

    pub fn hide(generation: u64) {
        if MainThreadMarker::new().is_none() || GENERATION.with(|g| g.get()) != generation {
            return;
        }
        HUD.with(|cell| {
            if let Some(h) = cell.borrow().as_ref() {
                h.panel.orderOut(None);
            }
        });
    }
}

#[cfg(windows)]
mod win {
    use std::ptr::{null, null_mut};
    use std::sync::{Mutex, OnceLock};

    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DT_CENTER, DT_SINGLELINE,
        DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, GetMonitorInfoW,
        GetTextExtentPoint32W, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MonitorFromPoint, PAINTSTRUCT, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
        SetWindowRgn, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, HWND_TOPMOST,
        KillTimer, LWA_ALPHA, MSG, PostThreadMessageW, RegisterClassW, SW_HIDE, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow,
        TranslateMessage, WM_APP, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    const WM_SHOW: u32 = WM_APP + 1;
    const HEIGHT: i32 = 56;

    struct Shared {
        text: Mutex<String>,
        thread: u32,
    }

    static SHARED: OnceLock<Shared> = OnceLock::new();
    static TEXT_CACHE: Mutex<Vec<u16>> = Mutex::new(Vec::new());

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn font() -> windows_sys::Win32::Graphics::Gdi::HFONT {
        let face = wide("Segoe UI Variable Display Semib");
        let fallback = wide("Segoe UI");
        // SAFETY: plain GDI font creation; the face names are NUL-terminated.
        unsafe {
            let f = CreateFontW(-24, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
            if f.is_null() {
                CreateFontW(-24, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, fallback.as_ptr())
            } else {
                f
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_PAINT => {
                // SAFETY: standard paint cycle on our own window.
                unsafe {
                    let mut ps: PAINTSTRUCT = std::mem::zeroed();
                    let dc = BeginPaint(hwnd, &mut ps);
                    let mut rc: RECT = std::mem::zeroed();
                    windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                    let bg = CreateSolidBrush(0x0028_2420);
                    FillRect(dc, &rc, bg);
                    DeleteObject(bg);
                    let f = font();
                    let old = SelectObject(dc, f);
                    SetBkMode(dc, TRANSPARENT as i32);
                    SetTextColor(dc, 0x00FF_FFFF);
                    let mut text = TEXT_CACHE.lock().map(|t| t.clone()).unwrap_or_default();
                    if text.last() == Some(&0) {
                        text.pop();
                    }
                    DrawTextW(
                        dc,
                        text.as_ptr(),
                        text.len() as i32,
                        &mut rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    SelectObject(dc, old);
                    DeleteObject(f);
                    EndPaint(hwnd, &ps);
                }
                0
            }
            WM_TIMER => {
                // SAFETY: our timer on our window.
                unsafe {
                    KillTimer(hwnd, 1);
                    ShowWindow(hwnd, SW_HIDE);
                }
                0
            }
            // SAFETY: default handling for everything else.
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    fn present(hwnd: HWND) {
        let text = SHARED
            .get()
            .and_then(|s| s.text.lock().ok().map(|t| t.clone()))
            .unwrap_or_default();
        let w16 = wide(&text);
        if let Ok(mut c) = TEXT_CACHE.lock() {
            *c = w16.clone();
        }
        // SAFETY: plain Win32 calls on our own window and a screen DC.
        unsafe {
            let dc = GetDC(hwnd);
            let f = font();
            let old = SelectObject(dc, f);
            let mut size = SIZE { cx: 200, cy: 24 };
            GetTextExtentPoint32W(dc, w16.as_ptr(), (w16.len() as i32 - 1).max(0), &mut size);
            SelectObject(dc, old);
            DeleteObject(f);
            ReleaseDC(hwnd, dc);
            let w = (size.cx + 64).clamp(200, 720);
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            let work = mi.rcWork;
            let x = work.left + ((work.right - work.left) - w) / 2;
            let y = work.bottom - ((work.bottom - work.top) as f64 * 0.16) as i32 - HEIGHT;
            SetWindowRgn(hwnd, CreateRoundRectRgn(0, 0, w + 1, HEIGHT + 1, 18, 18), 1);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                HEIGHT,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(hwnd, null(), 1);
            SetTimer(hwnd, 1, super::VISIBLE.as_millis() as u32, None);
        }
    }

    fn start() -> Shared {
        let (tx, rx) = std::sync::mpsc::channel::<u32>();
        std::thread::Builder::new()
            .name("baton-hud".into())
            .spawn(move || {
                let class = wide("BatonHud");
                // SAFETY: window class and window owned by this thread; the
                // message loop below runs for the life of the process.
                unsafe {
                    let hinst = GetModuleHandleW(null());
                    let wc = WNDCLASSW {
                        style: 0,
                        lpfnWndProc: Some(wndproc),
                        cbClsExtra: 0,
                        cbWndExtra: 0,
                        hInstance: hinst,
                        hIcon: null_mut(),
                        hCursor: null_mut(),
                        hbrBackground: null_mut(),
                        lpszMenuName: null(),
                        lpszClassName: class.as_ptr(),
                    };
                    RegisterClassW(&wc);
                    let hwnd = CreateWindowExW(
                        WS_EX_LAYERED
                            | WS_EX_TRANSPARENT
                            | WS_EX_TOPMOST
                            | WS_EX_TOOLWINDOW
                            | WS_EX_NOACTIVATE,
                        class.as_ptr(),
                        class.as_ptr(),
                        WS_POPUP,
                        0,
                        0,
                        200,
                        HEIGHT,
                        null_mut(),
                        null_mut(),
                        hinst,
                        null(),
                    );
                    SetLayeredWindowAttributes(hwnd, 0, 235, LWA_ALPHA);
                    let _ = tx.send(GetCurrentThreadId());
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                        if msg.message == WM_SHOW && msg.hwnd.is_null() {
                            present(hwnd);
                            continue;
                        }
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .ok();
        let thread = rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap_or(0);
        Shared {
            text: Mutex::new(String::new()),
            thread,
        }
    }

    pub fn show(text: String) {
        let shared = SHARED.get_or_init(start);
        if shared.thread == 0 {
            return;
        }
        if let Ok(mut t) = shared.text.lock() {
            *t = text;
        }
        // SAFETY: posting to the HUD thread's queue.
        unsafe {
            PostThreadMessageW(shared.thread, WM_SHOW, 0, 0);
        }
    }
}
