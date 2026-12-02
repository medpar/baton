//! Crash evidence: panics (with backtraces) and, on Windows, unhandled
//! exceptions are appended to `logs/crash.log` synchronously, so they survive
//! the process dying.

use std::io::Write;
use std::path::PathBuf;

fn append(path: &PathBuf, text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(text.as_bytes());
    }
}

fn stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix {secs}")
}

/// Add a line to `logs/crash.log`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn note(text: &str) {
    let dir = crate::paths::log_dir();
    let _ = std::fs::create_dir_all(&dir);
    append(&dir.join("crash.log"), &format!("[{}] {text}\n\n", stamp()));
}

pub fn install() {
    let dir = crate::paths::log_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("crash.log");
    let panic_path = path.clone();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let bt = std::backtrace::Backtrace::force_capture();
        append(
            &panic_path,
            &format!(
                "[{}] Baton {} ({}) panicked in thread '{thread}': {info}\n{bt}\n\n",
                stamp(),
                baton_core::APP_VERSION,
                std::env::consts::OS
            ),
        );
        tracing::error!("panic in thread '{thread}': {info}");
        default(info);
    }));
    #[cfg(windows)]
    win::install(path);
}

#[cfg(windows)]
mod win {
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use windows_sys::Win32::System::Diagnostics::Debug::{
        EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

    static PATH: OnceLock<PathBuf> = OnceLock::new();

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        // SAFETY: Windows passes valid exception pointers to the filter.
        let (code, addr) = unsafe {
            let rec = (*info).ExceptionRecord;
            if rec.is_null() {
                (0, 0usize)
            } else {
                (
                    (*rec).ExceptionCode as u32,
                    (*rec).ExceptionAddress as usize,
                )
            }
        };
        // SAFETY: handle of the running executable.
        let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
        if let Some(p) = PATH.get() {
            super::append(
                p,
                &format!(
                    "[{}] Baton {} crashed: exception 0x{code:08X} at 0x{addr:X} (baton.exe+0x{:X})\n\n",
                    super::stamp(),
                    baton_core::APP_VERSION,
                    addr.wrapping_sub(base)
                ),
            );
        }
        0 // EXCEPTION_CONTINUE_SEARCH: let Windows report it as usual.
    }

    pub fn install(path: PathBuf) {
        let _ = PATH.set(path);
        // SAFETY: installs a process-wide filter function with 'static lifetime.
        unsafe {
            SetUnhandledExceptionFilter(Some(filter));
        }
    }
}
