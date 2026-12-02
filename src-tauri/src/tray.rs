//! Menu-bar (macOS) / notification-area (Windows) icon and its menu.

use std::sync::Mutex;

use baton_core::ddc::InputSource;
use baton_engine::{Command, Snapshot, Target};
use tauri::image::Image;
use tauri::menu::{CheckMenuItemBuilder, Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

use crate::app::{AppState, open_settings};

const TRAY_ID: &str = "baton";

#[derive(Clone, Copy, PartialEq, Eq)]
enum IconState {
    Here,
    Away,
    Paused,
}

fn icon(state: IconState) -> Option<Image<'static>> {
    let bytes: &'static [u8] = if cfg!(target_os = "macos") {
        match state {
            IconState::Here => include_bytes!("../icons/tray/here-template.png"),
            IconState::Away => include_bytes!("../icons/tray/away-template.png"),
            IconState::Paused => include_bytes!("../icons/tray/paused-template.png"),
        }
    } else {
        match state {
            IconState::Here => include_bytes!("../icons/tray/here-color.png"),
            IconState::Away => include_bytes!("../icons/tray/away-color.png"),
            IconState::Paused => include_bytes!("../icons/tray/paused-color.png"),
        }
    };
    Image::from_bytes(bytes).ok()
}

fn icon_state(s: &Snapshot) -> IconState {
    if s.config.general.paused {
        IconState::Paused
    } else if s.is_active {
        IconState::Here
    } else {
        IconState::Away
    }
}

/// Everything the menu shows; the menu is rebuilt only when this changes.
fn menu_key(s: &Snapshot, update: &Option<String>) -> String {
    let peers: Vec<String> = s
        .peers
        .iter()
        .map(|p| {
            format!(
                "{}|{}|{}|{}|{:?}",
                p.id, p.name, p.connected, p.active, p.monitor_input
            )
        })
        .collect();
    format!(
        "{}|{}|{}|{}|{}|{:?}|{:?}|{}|{:?}",
        s.is_active,
        s.active_name,
        s.config.general.paused,
        s.config.switching.locked,
        s.this.name,
        s.monitor.my_input,
        s.forwarding_to,
        peers.join(";"),
        update
    )
}

fn status_line(s: &Snapshot) -> String {
    if s.config.general.paused {
        "Baton is paused".into()
    } else if s.is_active {
        if s.peers.iter().any(|p| p.connected) {
            format!("Using {} (this computer)", s.this.name)
        } else if s.peers.is_empty() {
            "No computers paired yet".into()
        } else {
            "Other computers are offline".into()
        }
    } else {
        format!("Using {} — keyboard forwarded", s.active_name)
    }
}

fn build_menu(app: &AppHandle, s: &Snapshot, update: &Option<String>) -> tauri::Result<Menu<Wry>> {
    let mut b = MenuBuilder::new(app)
        .item(
            &MenuItemBuilder::with_id("status", status_line(s))
                .enabled(false)
                .build(app)?,
        )
        .separator();
    let this_label = format!(
        "{}{} (this computer)",
        if s.is_active { "✓ " } else { "" },
        s.this.name
    );
    b = b.item(&MenuItemBuilder::with_id("switch:this", this_label).build(app)?);
    for p in &s.peers {
        let mark = if p.active { "✓ " } else { "" };
        let suffix = if p.connected { "" } else { " — offline" };
        let item = MenuItemBuilder::with_id(
            format!("switch:{}", p.id),
            format!("{mark}{}{suffix}", p.name),
        )
        .enabled(
            p.connected && s.permissions.all_granted || p.connected && !cfg!(target_os = "macos"),
        )
        .build(app)?;
        b = b.item(&item);
    }

    if s.config.monitor.enabled {
        let mut sub = SubmenuBuilder::new(app, "Monitor Input");
        let mut any = false;
        if let Some(i) = s.monitor.my_input {
            sub = sub.item(
                &MenuItemBuilder::with_id(
                    format!("monitor:{i}"),
                    format!("{} — {}", s.this.name, InputSource(i).name()),
                )
                .build(app)?,
            );
            any = true;
        }
        for p in &s.peers {
            if let Some(i) = p.monitor_input {
                sub = sub.item(
                    &MenuItemBuilder::with_id(
                        format!("monitor:{i}"),
                        format!("{} — {}", p.name, InputSource(i).name()),
                    )
                    .build(app)?,
                );
                any = true;
            }
        }
        if !any {
            sub = sub.item(
                &MenuItemBuilder::with_id("settings:monitor", "Set up monitor inputs…")
                    .build(app)?,
            );
        }
        b = b.item(&sub.build()?);
    }
    b = b
        .separator()
        .item(
            &CheckMenuItemBuilder::with_id("lock", "Lock Pointer to This Computer")
                .checked(s.config.switching.locked)
                .build(app)?,
        )
        .item(
            &CheckMenuItemBuilder::with_id("pause", "Pause Baton")
                .checked(s.config.general.paused)
                .build(app)?,
        );
    if !s.is_active {
        b = b.item(&MenuItemBuilder::with_id("takeback", "Take Control Back Here").build(app)?);
    }
    let update_label = match update {
        Some(v) => format!("Install Update {v}…"),
        None => "Check for Updates…".into(),
    };
    b.separator()
        .item(&MenuItemBuilder::with_id("settings", "Settings…").build(app)?)
        .item(&MenuItemBuilder::with_id("update", update_label).build(app)?)
        .separator()
        .item(&MenuItemBuilder::with_id("quit", "Quit Baton").build(app)?)
        .build()
}

static LAST: Mutex<Option<(String, bool)>> = Mutex::new(None);

pub fn init(app: &AppHandle, s: &Snapshot) -> tauri::Result<()> {
    let update = available_update(app);
    let menu = build_menu(app, s, &update)?;
    let mut b = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Baton")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()));
    if let Some(i) = icon(icon_state(s)) {
        b = b.icon_templated(i);
    }
    b.build(app)?;
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((menu_key(s, &update), s.is_active));
    Ok(())
}

fn available_update(app: &AppHandle) -> Option<String> {
    app.state::<AppState>()
        .update
        .lock()
        .ok()
        .and_then(|u| u.available_version())
}

pub fn refresh(app: &AppHandle, s: &Snapshot) {
    let update = available_update(app);
    let key = menu_key(s, &update);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        *last = Some((key, s.is_active));
    }
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    if !crate::diag::off("menu") {
        if let Ok(menu) = build_menu(app, s, &update) {
            let _ = tray.set_menu(Some(menu));
        }
    }
    if !crate::diag::off("icon") {
        if let Some(i) = icon(icon_state(s)) {
            let _ = tray.set_icon_templated(Some(i));
        }
    }
    if !crate::diag::off("tooltip") {
        let _ = tray.set_tooltip(Some(status_line(s)));
    }
}

/// Force a menu rebuild (e.g. when an update becomes available).
pub fn invalidate(app: &AppHandle) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let snap = app.state::<AppState>().engine.snapshot();
    refresh(app, &snap);
}

fn on_menu(app: &AppHandle, id: &str) {
    let state = app.state::<AppState>();
    let engine = state.engine.clone();
    match id {
        "switch:this" => engine.send(Command::Switch {
            target: Target::This,
        }),
        "lock" => engine.send(Command::ToggleLock),
        "pause" => engine.send(Command::TogglePause),
        "takeback" => engine.send(Command::TakeBack),
        "settings" => open_settings(app, None),
        "settings:monitor" => open_settings(app, Some("monitor")),
        "update" => {
            if available_update(app).is_some() {
                let h = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = crate::update::install(&h).await {
                        tracing::warn!("update failed: {e}");
                    }
                });
            } else {
                open_settings(app, Some("updates"));
            }
        }
        "quit" => {
            engine.send(Command::Shutdown);
            app.exit(0);
        }
        other => {
            if let Some(pid) = other.strip_prefix("switch:") {
                engine.send(Command::Switch {
                    target: Target::Peer(pid.to_string()),
                });
            } else if let Some(input) = other
                .strip_prefix("monitor:")
                .and_then(|i| i.parse::<u16>().ok())
            {
                engine.send(Command::MonitorInput { input });
            }
        }
    }
}
