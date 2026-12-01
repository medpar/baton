//! Automatic updates from GitHub Releases (signed `latest.json`).
//!
//! Checks shortly after start and every six hours. With auto-install on, a
//! downloaded update is installed once the computer has been idle for a few
//! minutes, so a restart never interrupts work.

use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::app::AppState;

const FIRST_CHECK: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
const IDLE_BEFORE_INSTALL: f64 = 180.0;

#[derive(Clone, Debug, Default, Serialize)]
pub struct UpdateInfo {
    pub available: bool,
    pub current: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub date: Option<String>,
}

#[derive(Default)]
pub struct UpdateState {
    pub pending: Option<Update>,
}

impl UpdateState {
    pub fn available_version(&self) -> Option<String> {
        self.pending.as_ref().map(|u| u.version.clone())
    }
}

pub async fn check(app: &AppHandle) -> Result<UpdateInfo, String> {
    let current = app.package_info().version.to_string();
    let updater = app.updater().map_err(|e| e.to_string())?;
    let found = updater.check().await.map_err(|e| e.to_string())?;
    let info = match &found {
        Some(u) => UpdateInfo {
            available: true,
            current,
            version: Some(u.version.clone()),
            notes: u.body.clone(),
            date: u.date.map(|d| d.to_string()),
        },
        None => UpdateInfo {
            available: false,
            current,
            ..Default::default()
        },
    };
    if let Ok(mut st) = app.state::<AppState>().update.lock() {
        st.pending = found;
    }
    crate::tray::invalidate(app);
    if info.available {
        let _ = app.emit_to("settings", "update", &info);
    }
    Ok(info)
}

fn take_pending(app: &AppHandle) -> Option<Update> {
    app.state::<AppState>()
        .update
        .lock()
        .ok()
        .and_then(|mut s| s.pending.take())
}

/// Download, install and restart into the new version.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let update = match take_pending(app) {
        Some(u) => u,
        None => {
            check(app).await?;
            take_pending(app).ok_or("Baton is up to date")?
        }
    };
    tracing::info!("installing update {}", update.version);
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    restart(app);
    Ok(())
}

fn restart(app: &AppHandle) {
    app.state::<AppState>()
        .engine
        .send(baton_engine::Command::Shutdown);
    std::thread::sleep(Duration::from_millis(250));
    app.restart();
}

pub async fn background(app: AppHandle) {
    tokio::time::sleep(FIRST_CHECK).await;
    loop {
        let cfg = app
            .state::<AppState>()
            .engine
            .snapshot()
            .config
            .updates
            .clone();
        if cfg.auto_check {
            match check(&app).await {
                Ok(info) if info.available && cfg.auto_install => {
                    if let Some(update) = take_pending(&app) {
                        match update.download(|_, _| {}, || {}).await {
                            Ok(bytes) => {
                                // Wait until nobody is using this computer.
                                loop {
                                    if baton_sys::platform::idle_seconds() >= IDLE_BEFORE_INSTALL {
                                        tracing::info!(
                                            "installing update {} while idle",
                                            update.version
                                        );
                                        match update.install(bytes) {
                                            Ok(()) => restart(&app),
                                            Err(e) => tracing::warn!("update install failed: {e}"),
                                        }
                                        break;
                                    }
                                    tokio::time::sleep(Duration::from_secs(60)).await;
                                }
                            }
                            Err(e) => tracing::warn!("update download failed: {e}"),
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => tracing::info!("update check failed: {e}"),
            }
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}
