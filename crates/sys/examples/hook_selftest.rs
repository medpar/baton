//! macOS self-test of the real event tap: hotkey matching, edge detection
//! and keyboard forwarding, driven by synthetic events. Needs Accessibility
//! and Input Monitoring for the process running it.
//!
//!     cargo run -p baton-sys --example hook_selftest

#[cfg(target_os = "macos")]
fn main() {
    use std::time::Duration;

    use baton_core::edge::EdgeParams;
    use baton_core::geometry::{Layout, Side};
    use baton_core::keys::Hotkey;
    use baton_sys::hook::{HookConfig, HookEvent, HookShared};
    use baton_sys::platform;

    unsafe extern "C" {
        fn CGEventSourceCreate(state: i32) -> *mut std::ffi::c_void;
        fn CGEventCreateKeyboardEvent(
            src: *mut std::ffi::c_void,
            key: u16,
            down: bool,
        ) -> *mut std::ffi::c_void;
        fn CGEventCreateMouseEvent(
            src: *mut std::ffi::c_void,
            t: u32,
            p: Pt,
            b: u32,
        ) -> *mut std::ffi::c_void;
        fn CGEventSetType(e: *mut std::ffi::c_void, t: u32);
        fn CGEventSetFlags(e: *mut std::ffi::c_void, f: u64);
        fn CGEventSetIntegerValueField(e: *mut std::ffi::c_void, f: u32, v: i64);
        fn CGEventPost(tap: u32, e: *mut std::ffi::c_void);
        fn CFRelease(p: *const std::ffi::c_void);
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pt {
        x: f64,
        y: f64,
    }
    let src = unsafe { CGEventSourceCreate(1) };
    let key = |code: u16, down: bool, flags: u64, flags_changed: bool| unsafe {
        let e = CGEventCreateKeyboardEvent(src, code, down);
        if flags_changed {
            CGEventSetType(e, 12);
        }
        CGEventSetFlags(e, flags);
        CGEventPost(0, e);
        CFRelease(e);
        std::thread::sleep(Duration::from_millis(15));
    };
    let mv = |x: f64, y: f64, dx: i64| unsafe {
        let e = CGEventCreateMouseEvent(src, 5, Pt { x, y }, 0);
        CGEventSetIntegerValueField(e, 4, dx);
        CGEventPost(0, e);
        CFRelease(e);
        std::thread::sleep(Duration::from_millis(15));
    };

    let shared = HookShared::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut hook = platform::start_hook(shared.clone(), tx).expect("event tap (permissions?)");
    let displays = platform::displays();
    let layout = Layout::new(displays.clone());
    let hk: Hotkey = "Ctrl+Alt+Super+F19".parse().unwrap();
    shared.set_config(HookConfig {
        layout: layout.clone(),
        armed: vec![Side::Right],
        params: EdgeParams {
            cooldown_ms: 0,
            ..EdgeParams::default()
        },
        require_modifier: None,
        hotkeys: vec![hk],
    });
    let start = platform::cursor_pos().unwrap_or_default();
    let mut drain = || {
        let mut v = Vec::new();
        while let Ok(e) = rx.try_recv() {
            v.push(e);
        }
        v
    };
    std::thread::sleep(Duration::from_millis(100));

    // 1. Hotkey: ⌃⌥⌘ down (flags-changed), F19 (kVK 0x50), release.
    let (ctrl, alt, cmd) = (0x40001u64, 0x80020u64, 0x100008u64);
    key(0x3B, true, ctrl, true);
    key(0x3A, true, ctrl | alt, true);
    key(0x37, true, ctrl | alt | cmd, true);
    key(0x50, true, ctrl | alt | cmd, false);
    key(0x50, false, ctrl | alt | cmd, false);
    key(0x37, false, ctrl | alt, true);
    key(0x3A, false, ctrl, true);
    key(0x3B, false, 0, true);
    std::thread::sleep(Duration::from_millis(100));
    let ev = drain();
    let hotkey_ok = ev.iter().any(|e| *e == HookEvent::Hotkey(hk));
    println!("hotkey ⌃⌥⌘F19 detected: {hotkey_ok}");

    // 2a. Does the tap see synthetic moves? (forward the mouse briefly)
    shared.set_forwarding(false, true);
    mv(500.0, 500.0, 3);
    mv(510.0, 500.0, 10);
    std::thread::sleep(Duration::from_millis(80));
    shared.set_forwarding(false, false);
    let seen = drain()
        .iter()
        .filter(|e| matches!(e, HookEvent::Input(_)))
        .count();
    println!("synthetic moves seen by the tap: {seen}");

    // 2. Edge: approach the right edge of the right-most display.
    shared.set_edges_enabled(true);
    let b = layout.bounds();
    let y = b.y + b.h / 2.0;
    mv(b.right() - 80.0, y, 5);
    mv(b.right() - 40.0, y, 40);
    mv(b.right() - 1.0, y, 39);
    mv(b.right() - 1.0, y, 6);
    std::thread::sleep(Duration::from_millis(100));
    println!(
        "cursor after moves: {:?} (bounds {:?})",
        platform::cursor_pos(),
        b
    );
    let ev = drain();
    let edge = ev.iter().find_map(|e| {
        if let HookEvent::Edge(c) = e {
            Some(*c)
        } else {
            None
        }
    });
    println!(
        "edge crossing detected: {:?}",
        edge.map(|c| (c.side, (c.t * 100.0).round() / 100.0))
    );
    shared.set_edges_enabled(false);
    platform::warp_cursor(start);

    // 3. Forwarding: F18 (kVK 0x4F) must be swallowed and forwarded.
    shared.set_forwarding(true, false);
    key(0x4F, true, 0, false);
    key(0x4F, false, 0, false);
    std::thread::sleep(Duration::from_millis(100));
    shared.set_forwarding(false, false);
    let ev = drain();
    let fwd = ev
        .iter()
        .filter(|e| matches!(e, HookEvent::Input(_)))
        .count();
    println!("forwarded key events: {fwd} (expected 2)");

    hook.stop();
    let edge_ok = if displays.is_empty() {
        println!("edge test skipped: no active display (monitor asleep?)");
        true
    } else {
        edge.is_some_and(|c| c.side == Side::Right)
    };
    let ok = hotkey_ok && edge_ok && fwd == 2;
    println!(
        "{}",
        if ok {
            "SELFTEST PASSED"
        } else {
            "SELFTEST FAILED"
        }
    );
    std::process::exit(if ok { 0 } else { 1 });
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macOS only");
}
