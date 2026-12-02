//! Tauri application: tray/menu-bar icon, settings window, event plumbing.

use std::sync::Arc;
use std::sync::Mutex;

use baton_engine::{Command, EngineHandle, EngineOptions, Notice, Snapshot};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

use crate::update::UpdateState;
use crate::{commands, ipc, logging, paths, tray, update};

pub struct AppState {
    pub engine: EngineHandle,
    pub update: Mutex<UpdateState>,
    pub autostart: Mutex<Option<bool>>,
}

pub fn run() {
    let _log = logging::init(&paths::log_dir());
    tracing::info!(
        "Baton {} starting ({})",
        baton_core::APP_VERSION,
        std::env::consts::OS
    );

    let launched_at_login = std::env::args().any(|a| a == "--autostart");

    let app = tauri::Builder::default()
        // Baton's input hook registers raw mouse input itself (Windows allows
        // one registration per process); keep the window toolkit out of it.
        .device_event_filter(tauri::DeviceEventFilter::Never)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            open_settings(app, None)
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::engine,
            commands::app_info,
            commands::check_update,
            commands::install_update,
            commands::install_raycast_scripts,
            commands::open_folder,
            commands::quit,
            commands::helper_status,
            commands::install_helper,
        ])
        .setup(move |app| {
            // Start the engine only here: the single-instance plugin has run
            // by now, so a second launch exits before it can open the network
            // port or connect to the other computer.
            let engine = match baton_engine::start(EngineOptions {
                data_dir: paths::data_dir(),
                hardware: true,
                port_override: None,
            }) {
                Ok(e) => e,
                Err(e) => {
                    tracing::error!("cannot start: {e}");
                    return Err(e.to_string().into());
                }
            };
            app.manage(AppState {
                engine: engine.clone(),
                update: Mutex::new(UpdateState::default()),
                autostart: Mutex::new(None),
            });
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            tray::init(&handle, &engine.snapshot())?;
            spawn_watchers(&handle, &engine);
            #[cfg(windows)]
            crate::watchdog::spawn();
            tauri::async_runtime::spawn(ipc::serve(engine.clone(), handle.clone()));
            tauri::async_runtime::spawn(update::background(handle.clone()));
            let snap = engine.snapshot();
            if !launched_at_login && (snap.config.peers.is_empty() || !snap.permissions.all_granted)
            {
                open_settings(&handle, Some("overview"));
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the Baton app");

    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, code, .. } => {
            // Closing the settings window must not quit the tray app.
            if code.is_none() {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            if let Some(state) = app.try_state::<AppState>() {
                state.engine.send(Command::Shutdown);
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        _ => {}
    });
}

fn spawn_watchers(app: &AppHandle, engine: &EngineHandle) {
    let h = app.clone();
    let mut rx = engine.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let snap = rx.borrow_and_update().clone();
            on_snapshot(&h, &snap);
            if rx.changed().await.is_err() {
                break;
            }
        }
    });
    let h = app.clone();
    let mut notices = engine.notices();
    tauri::async_runtime::spawn(async move {
        loop {
            match notices.recv().await {
                Ok(n) => on_notice(&h, n),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
}

fn on_snapshot(app: &AppHandle, snap: &Arc<Snapshot>) {
    let _ = app.emit_to("settings", "snapshot", &**snap);
    tray::refresh(app, snap);
    sync_autostart(app, snap.config.general.launch_at_login);
}

fn on_notice(app: &AppHandle, n: Notice) {
    let _ = app.emit_to("settings", "notice", &n);
    let show_hud = app
        .state::<AppState>()
        .engine
        .snapshot()
        .config
        .general
        .show_hud;
    match &n {
        Notice::PairingRequest { .. } => open_settings(app, Some("computers")),
        Notice::Switched { to, .. } if show_hud => crate::hud::show(app, format!("→  {to}")),
        Notice::Info { message } if show_hud => crate::hud::show(app, message.clone()),
        Notice::Error { message } if show_hud => crate::hud::show(app, format!("⚠︎  {message}")),
        _ => {}
    }
}

fn sync_autostart(app: &AppHandle, wanted: bool) {
    let state = app.state::<AppState>();
    let mut cur = state.autostart.lock().unwrap_or_else(|e| e.into_inner());
    if *cur == Some(wanted) {
        return;
    }
    let al = app.autolaunch();
    let enabled = al.is_enabled().unwrap_or(false);
    if enabled != wanted {
        let r = if wanted { al.enable() } else { al.disable() };
        if let Err(e) = r {
            tracing::warn!("cannot change launch at login: {e}");
        }
    }
    *cur = Some(wanted);
}

/// Show the settings window (creating it on demand), optionally at a section.
pub fn open_settings(app: &AppHandle, section: Option<&str>) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        if let Some(s) = section {
            let _ = w.emit("navigate", s);
        }
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    let hash = section.map(|s| format!("#{s}")).unwrap_or_default();
    // Tell the UI the title bar is transparent (traffic lights over content).
    let query = if cfg!(target_os = "macos") {
        "?titlebar=overlay"
    } else {
        ""
    };
    let url = WebviewUrl::App(format!("index.html{query}{hash}").into());
    let builder = WebviewWindowBuilder::new(app, "settings", url)
        .title("Baton")
        .inner_size(880.0, 620.0)
        .min_inner_size(720.0, 520.0)
        .center()
        .focused(true);
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    match builder.build() {
        Ok(w) => {
            let h = app.clone();
            w.on_window_event(move |e| {
                if let WindowEvent::Destroyed = e {
                    #[cfg(target_os = "macos")]
                    let _ = h.set_activation_policy(tauri::ActivationPolicy::Accessory);
                    #[cfg(not(target_os = "macos"))]
                    let _ = &h;
                }
            });
            let _ = w.set_focus();
        }
        Err(e) => tracing::error!("cannot open settings: {e}"),
    }
}
