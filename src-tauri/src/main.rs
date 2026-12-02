//! Baton desktop app. Run without arguments it starts the menu-bar/tray app;
//! with a subcommand (`baton switch next`, `baton status`, ...) it talks to the
//! running instance and exits, which is what the Raycast commands use.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cli;
mod commands;
mod crash;
mod diag;
mod hud;
mod ipc;
mod logging;
mod paths;
mod raycast;
mod tray;
mod update;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if let Some(code) = windows_helper(&args) {
        std::process::exit(code);
    }
    if let Some(code) = cli::run(&args) {
        std::process::exit(code);
    }
    crash::install();
    app::run();
}

/// Have Windows start Baton again if it crashes or hangs. Windows does this
/// only once the app has run for a minute, so a crash at start cannot loop.
#[cfg(windows)]
fn restart_after_crash() {
    use windows_sys::Win32::System::Recovery::{
        RESTART_NO_PATCH, RESTART_NO_REBOOT, RegisterApplicationRestart,
    };
    let args: Vec<u16> = "--autostart".encode_utf16().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated string that Windows copies.
    let hr =
        unsafe { RegisterApplicationRestart(args.as_ptr(), RESTART_NO_PATCH | RESTART_NO_REBOOT) };
    if hr != 0 {
        tracing::warn!("cannot register for restart after a crash: 0x{hr:08X}");
    }
}

/// Entry points of the optional Windows helper (see baton_sys::windows::helper).
#[cfg(windows)]
fn windows_helper(args: &[String]) -> Option<i32> {
    use baton_sys::platform::helper;
    let code = |r: Result<(), String>| match r {
        Ok(()) => 0,
        Err(e) => {
            let _ = std::fs::write(std::env::temp_dir().join("baton-helper-error.txt"), e);
            1
        }
    };
    match args.first().map(String::as_str) {
        Some("--helper-service") => Some(code(helper::run_service())),
        Some("--helper-injector") => helper::run_injector(),
        Some("--install-helper") => {
            let app = args
                .get(1)
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::current_exe().ok())?;
            Some(code(helper::install(&app)))
        }
        Some("--uninstall-helper") => Some(code(helper::uninstall())),
        _ => None,
    }
}
