//! Windows: start Baton again if it crashes.
//!
//! The app starts a second copy of itself as `baton --watchdog <pid>`, which
//! only waits for the app to exit. When the exit code says it crashed (a
//! Windows exception or a Rust panic) the watchdog starts it again. A quit,
//! an update, Task Manager or signing out end it with other codes and are
//! left alone. (Windows' own restart-after-crash does not work everywhere: it
//! needs error reporting, which companies often turn off.)

use std::os::windows::process::CommandExt;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// A crash this soon after start would happen again: don't loop.
const MIN_UPTIME: Duration = Duration::from_secs(20);

/// Start the watchdog for this process. Called once the app is the only
/// running instance.
pub fn spawn() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let r = std::process::Command::new(exe)
        .args(["--watchdog", &std::process::id().to_string()])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
    if let Err(e) = r {
        tracing::warn!("cannot start the crash watchdog: {e}");
    }
}

/// Exit codes that mean the app crashed. Only these: anything else (a quit,
/// Task Manager, the installer closing it through Restart Manager, signing
/// out) must not bring it back, or it could hold its file mid-update.
fn crashed(code: u32) -> bool {
    matches!(
        code,
        0xC000_0005 // access violation
            | 0xC000_0006 // in-page error
            | 0xC000_001D // illegal instruction
            | 0xC000_0094 // integer divide by zero
            | 0xC000_00FD // stack overflow
            | 0xC000_0374 // heap corruption
            | 0xC000_0409 // stack buffer overrun / fail-fast (Rust abort)
            | 0xC000_041D // fatal exception in a window callback
            | 0xC000_0602 // fail-fast exception
            | 0x8000_0003 // breakpoint
            | 0xE06D_7363 // unhandled C++ exception (WebView2 and other libraries)
            | 101 // Rust panic
    )
}

/// `baton --watchdog <pid>`: wait for the app and restart it after a crash.
pub fn run(pid: Option<&str>) -> i32 {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

    let Some(pid) = pid.and_then(|p| p.parse::<u32>().ok()) else {
        return 2;
    };
    let started = Instant::now();
    // SAFETY: opening a process by id; checked for null below.
    let h = unsafe {
        OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        )
    };
    if h.is_null() {
        return 0;
    }
    let mut code = 0u32;
    // SAFETY: `h` is a valid process handle until CloseHandle.
    let exited = unsafe {
        WaitForSingleObject(h, INFINITE) == WAIT_OBJECT_0 && GetExitCodeProcess(h, &mut code) != 0
    };
    // SAFETY: closing the handle opened above.
    unsafe { CloseHandle(h) };
    if !exited || !crashed(code) {
        return 0;
    }
    // SAFETY: plain metric query.
    if unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 {
        return 0;
    }
    if started.elapsed() < MIN_UPTIME {
        crate::crash::note(&format!(
            "Baton crashed (exit code 0x{code:08X}) {} s after starting; not starting it again",
            started.elapsed().as_secs()
        ));
        return 0;
    }
    crate::crash::note(&format!(
        "Baton crashed (exit code 0x{code:08X}); starting it again"
    ));
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe)
            .arg("--autostart")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    0
}

#[cfg(test)]
mod tests {
    use super::crashed;

    #[test]
    fn crash_codes() {
        assert!(crashed(0xC000_0005)); // access violation
        assert!(crashed(0xC000_0409)); // fail-fast / stack buffer overrun
        assert!(crashed(0xC000_041D)); // fatal exception in a callback
        assert!(crashed(0xC000_00FD)); // stack overflow
        assert!(crashed(101)); // Rust panic
        assert!(!crashed(0)); // quit, update
        assert!(!crashed(1)); // Task Manager, installer
        assert!(!crashed(0xFFFF_FFFF)); // Process.Kill
        assert!(!crashed(0xC000_013A)); // Ctrl+C
        assert!(!crashed(0x4001_0004)); // terminated by a debugger / tool
        assert!(!crashed(0xCFFF_FFFF)); // closed while not responding
    }
}
