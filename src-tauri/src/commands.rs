//! Commands the settings window invokes.

use baton_engine::{Command, Snapshot};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::app::AppState;
use crate::update::{self, UpdateInfo};
use crate::{paths, raycast};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    os: String,
    arch: String,
    data_dir: String,
    log_dir: String,
    config_path: String,
    cli_path: String,
    raycast_dir: String,
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, AppState>) -> Snapshot {
    (*state.engine.snapshot()).clone()
}

#[tauri::command]
pub fn engine(state: State<'_, AppState>, command: Command) {
    if !matches!(command, Command::Shutdown) {
        state.engine.send(command);
    }
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: baton_core::APP_VERSION.into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        data_dir: paths::data_dir().display().to_string(),
        log_dir: paths::log_dir().display().to_string(),
        config_path: paths::config_path().display().to_string(),
        cli_path: std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        raycast_dir: paths::raycast_dir().display().to_string(),
    }
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<UpdateInfo, String> {
    update::check(&app).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    update::install(&app).await
}

#[tauri::command]
pub fn install_raycast_scripts(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let dir = raycast::install(&state.engine.snapshot())?;
    let _ = app.opener().reveal_item_in_dir(&dir);
    Ok(dir.display().to_string())
}

#[tauri::command]
pub fn open_folder(app: AppHandle, kind: String) -> Result<(), String> {
    let path = match kind.as_str() {
        "logs" => paths::log_dir(),
        _ => paths::data_dir(),
    };
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(path.display().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn quit(app: AppHandle, state: State<'_, AppState>) {
    state.engine.send(Command::Shutdown);
    app.exit(0);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HelperInfo {
    supported: bool,
    installed: bool,
    running: bool,
}

/// Status of the optional Windows helper service.
#[tauri::command]
pub fn helper_status() -> HelperInfo {
    #[cfg(windows)]
    {
        let s = baton_sys::platform::helper::status();
        HelperInfo {
            supported: true,
            installed: s.installed,
            running: s.running,
        }
    }
    #[cfg(not(windows))]
    {
        HelperInfo {
            supported: false,
            installed: false,
            running: false,
        }
    }
}

/// Install or remove the Windows helper (shows the UAC prompt).
#[tauri::command]
pub fn install_helper(uninstall: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let params = if uninstall {
            "--uninstall-helper".to_string()
        } else {
            format!("--install-helper \"{}\"", exe.display())
        };
        let w = |s: &str| {
            s.encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        };
        let (verb, file, params) = (w("runas"), w(&exe.display().to_string()), w(&params));
        // SAFETY: all strings are NUL-terminated and outlive the call.
        let r = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                SW_HIDE,
            )
        };
        if (r as isize) <= 32 {
            return Err(
                "Windows did not start the installer (the administrator prompt was cancelled?)"
                    .into(),
            );
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = uninstall;
        Err("The helper is only needed on Windows".into())
    }
}
