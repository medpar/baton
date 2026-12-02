//! Local control socket used by the CLI (and therefore Raycast): a Unix socket
//! in the data folder on macOS, a per-user named pipe on Windows. One JSON
//! request line in, one JSON reply line out.

use std::time::Duration;

use baton_engine::{Command, EngineHandle, Snapshot};
use interprocess::local_socket::tokio::{Stream, prelude::*};
#[cfg(unix)]
use interprocess::local_socket::{GenericFilePath, ToFsName};
#[cfg(windows)]
use interprocess::local_socket::{GenericNamespaced, ToNsName};
use interprocess::local_socket::{ListenerOptions, Name};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Command(Command),
    Status,
    Open(Option<String>),
    /// Check for an update; install it (and restart) when `install` is set.
    Update {
        install: bool,
    },
    /// Fetch another computer's recent log (troubleshooting).
    Logs {
        peer: String,
    },
    /// Quit the app.
    Quit,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Computer {
    pub name: String,
    pub active: bool,
    pub connected: bool,
    pub this: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    pub message: String,
    pub active: String,
    pub is_active: bool,
    pub paused: bool,
    pub locked: bool,
    pub computers: Vec<Computer>,
}

fn name() -> std::io::Result<Name<'static>> {
    // Windows: a per-user named pipe. Unix: a socket inside the user's own
    // data folder (not /tmp), so other local users cannot reach it.
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".into());
        let user: String = user.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        format!("baton-{user}.sock").to_ns_name::<GenericNamespaced>()
    }
    #[cfg(unix)]
    {
        let _ = std::fs::create_dir_all(crate::paths::data_dir());
        crate::paths::socket_path().to_fs_name::<GenericFilePath>()
    }
}

fn reply(s: &Snapshot, ok: bool, message: String) -> Reply {
    let mut computers = vec![Computer {
        name: s.this.name.clone(),
        active: s.is_active,
        connected: true,
        this: true,
    }];
    computers.extend(s.peers.iter().map(|p| Computer {
        name: p.name.clone(),
        active: p.active,
        connected: p.connected,
        this: false,
    }));
    Reply {
        ok,
        message,
        active: s.active_name.clone(),
        is_active: s.is_active,
        paused: s.config.general.paused,
        locked: s.config.switching.locked,
        computers,
    }
}

async fn handle(conn: Stream, engine: EngineHandle, app: AppHandle) {
    let mut lines = BufReader::new(&conn).lines();
    let Ok(Ok(Some(line))) = tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await
    else {
        return;
    };
    let out = match serde_json::from_str::<Request>(&line) {
        Ok(Request::Status) => {
            let s = engine.snapshot();
            let msg = if s.is_active {
                format!("Using {} (this computer)", s.active_name)
            } else {
                format!("Using {}", s.active_name)
            };
            reply(&s, true, msg)
        }
        Ok(Request::Open(section)) => {
            crate::app::open_settings(&app, section.as_deref());
            reply(&engine.snapshot(), true, "Opened Baton settings".into())
        }
        Ok(Request::Command(cmd)) => run_command(&engine, cmd).await,
        Ok(Request::Logs { peer }) => fetch_logs(&engine, &peer).await,
        Ok(Request::Quit) => {
            let (h, e) = (app.clone(), engine.clone());
            tauri::async_runtime::spawn(async move {
                // Let the reply go out first.
                tokio::time::sleep(Duration::from_millis(200)).await;
                e.send(Command::Shutdown);
                h.exit(0);
            });
            reply(&engine.snapshot(), true, "Quitting Baton".into())
        }
        Ok(Request::Update { install }) => {
            let s = engine.snapshot();
            match crate::update::check(&app).await {
                Ok(info) if info.available && install => {
                    let v = info.version.clone().unwrap_or_default();
                    let h = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = crate::update::install(&h).await {
                            tracing::warn!("update failed: {e}");
                        }
                    });
                    reply(
                        &s,
                        true,
                        format!("Installing Baton {v}; it restarts by itself"),
                    )
                }
                Ok(info) if info.available => reply(
                    &s,
                    true,
                    format!(
                        "Baton {} is available (you have {})",
                        info.version.unwrap_or_default(),
                        info.current
                    ),
                ),
                Ok(info) => reply(&s, true, format!("Baton {} is up to date", info.current)),
                Err(e) => reply(&s, false, format!("Update check failed: {e}")),
            }
        }
        Err(e) => Reply {
            ok: false,
            message: format!("bad request: {e}"),
            ..Default::default()
        },
    };
    let mut text = serde_json::to_string(&out).unwrap_or_else(|_| "{}".into());
    text.push('\n');
    let _ = (&conn).write_all(text.as_bytes()).await;
}

async fn fetch_logs(engine: &EngineHandle, peer: &str) -> Reply {
    let s = engine.snapshot();
    let want = peer.trim();
    let found = s.peers.iter().find(|p| {
        p.connected && (want.is_empty() || p.id == want || p.name.eq_ignore_ascii_case(want))
    });
    let Some(p) = found else {
        let msg = if want.is_empty() {
            "No other computer is connected".to_string()
        } else {
            format!("{want} is not connected")
        };
        return reply(&s, false, msg);
    };
    let path = baton_engine::peer_log_path(&crate::paths::data_dir(), &p.id, &p.name);
    let modified = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let before = modified(&path);
    engine.send(Command::FetchLogs {
        target: baton_engine::Target::Peer(p.id.clone()),
    });
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(150)).await;
        if modified(&path).is_some_and(|m| Some(m) != before) {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            return reply(&engine.snapshot(), true, text);
        }
    }
    reply(
        &engine.snapshot(),
        false,
        format!("{} did not send its log", p.name),
    )
}

async fn run_command(engine: &EngineHandle, cmd: Command) -> Reply {
    let before = engine.snapshot();
    let waits = matches!(cmd, Command::Switch { .. } | Command::TakeBack);
    let mut rx = engine.subscribe();
    rx.borrow_and_update();
    engine.send(cmd.clone());
    if waits {
        let deadline = tokio::time::Instant::now() + Duration::from_millis(2500);
        loop {
            let s = rx.borrow_and_update().clone();
            if s.active != before.active {
                return reply(&s, true, format!("Using {}", s.active_name));
            }
            if s.last_error != before.last_error {
                if let Some(e) = &s.last_error {
                    return reply(&s, false, e.clone());
                }
            }
            if tokio::time::timeout_at(deadline, rx.changed())
                .await
                .is_err()
            {
                return reply(&s, true, format!("Still using {}", s.active_name));
            }
        }
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    let s = engine.snapshot();
    let msg = match cmd {
        Command::ToggleLock | Command::SetLocked { .. } => {
            if s.config.switching.locked {
                "Pointer locked to this computer".into()
            } else {
                "Pointer unlocked".into()
            }
        }
        Command::TogglePause | Command::SetPaused { .. } => {
            if s.config.general.paused {
                "Baton paused".into()
            } else {
                "Baton resumed".into()
            }
        }
        Command::Monitor { .. } | Command::MonitorInput { .. } => "Switching monitor input".into(),
        _ => "Done".into(),
    };
    reply(&s, true, msg)
}

/// Only the current user (and SYSTEM on Windows) may open the control socket.
#[cfg(unix)]
fn restrict(opts: ListenerOptions<'_>) -> ListenerOptions<'_> {
    // interprocess cannot set the mode on macOS; the socket is chmod-ed
    // right after creation (its folder is private to the user anyway).
    opts
}

#[cfg(windows)]
fn restrict(opts: ListenerOptions<'_>) -> ListenerOptions<'_> {
    use interprocess::os::windows::local_socket::ListenerOptionsExt;
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    // Protected DACL: SYSTEM and the pipe's owner (this user) only — no
    // "Everyone: read" default, no other users.
    match widestring::U16CString::from_str("D:P(A;;GA;;;SY)(A;;GA;;;OW)")
        .ok()
        .and_then(|s| SecurityDescriptor::deserialize(&s).ok())
    {
        Some(sd) => opts.security_descriptor(sd),
        None => opts,
    }
}

/// Serve the control socket until the app exits.
pub async fn serve(engine: EngineHandle, app: AppHandle) {
    let Ok(name) = name() else { return };
    #[cfg(unix)]
    {
        let path = crate::paths::socket_path();
        if path.exists() && Stream::connect(name.clone()).await.is_err() {
            let _ = std::fs::remove_file(&path);
        }
    }
    let listener = match restrict(ListenerOptions::new().name(name)).create_tokio() {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("control socket unavailable: {e}");
            return;
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            crate::paths::socket_path(),
            std::fs::Permissions::from_mode(0o600),
        );
    }
    loop {
        match listener.accept().await {
            Ok(conn) => {
                let engine = engine.clone();
                let app = app.clone();
                tokio::spawn(handle(conn, engine, app));
            }
            Err(e) => {
                tracing::debug!("control socket accept: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

/// Send one request to the running app (CLI side).
pub fn request(req: &Request) -> Result<Reply, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let name = name().map_err(|e| e.to_string())?;
        let conn = Stream::connect(name)
            .await
            .map_err(|_| "Baton is not running. Open Baton first.".to_string())?;
        let mut line = serde_json::to_string(req).map_err(|e| e.to_string())?;
        line.push('\n');
        (&conn)
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        let mut lines = BufReader::new(&conn).lines();
        match tokio::time::timeout(Duration::from_secs(10), lines.next_line()).await {
            Ok(Ok(Some(l))) => serde_json::from_str::<Reply>(&l).map_err(|e| e.to_string()),
            _ => Err("Baton did not answer".into()),
        }
    })
}
