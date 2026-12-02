//! The Baton engine: owns the configuration, the input hooks, the network
//! links and the devices, and decides which computer is in use.
//!
//! The app drives it through [`EngineHandle`]: commands in, snapshots and
//! notices out. The engine runs on its own Tokio runtime thread.

mod engine;
mod injector;

use std::path::PathBuf;
use std::sync::Arc;

use baton_core::config::Config;
use baton_core::geometry::Side;
use baton_core::keys::KeyRemap;
use baton_core::protocol::Os;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, watch};

/// Options fixed for the lifetime of the engine.
#[derive(Clone, Debug)]
pub struct EngineOptions {
    /// Where config.toml and the identity live.
    pub data_dir: PathBuf,
    /// Use real input hooks, HID and DDC (false in tests).
    pub hardware: bool,
    /// Override the configured port (tests).
    pub port_override: Option<u16>,
}

/// What to switch to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Next,
    Previous,
    /// This computer.
    This,
    /// A computer by device id or (case-insensitive) name.
    Peer(String),
}

/// `null` means "clear", a missing field means "unchanged".
fn double_option<'de, T, D>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(de).map(Some)
}

/// Partial update of one paired computer's settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeerPatch {
    pub name: Option<String>,
    #[serde(deserialize_with = "double_option")]
    pub side: Option<Option<Side>>,
    #[serde(deserialize_with = "double_option")]
    pub mouse_channel: Option<Option<u8>>,
    #[serde(deserialize_with = "double_option")]
    pub monitor_input: Option<Option<u16>>,
    pub key_remap: Option<KeyRemap>,
    pub enabled: Option<bool>,
    pub addresses: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    /// Move mouse, keyboard (and monitor, unless disabled) to `target`.
    Switch {
        target: Target,
    },
    /// Switch only the monitor input to `target`'s input.
    Monitor {
        target: Target,
    },
    /// Set the monitor to an input code directly.
    MonitorInput {
        input: u16,
    },
    SetLocked {
        locked: bool,
    },
    ToggleLock,
    SetPaused {
        paused: bool,
    },
    TogglePause,
    /// Emergency: stop forwarding and take control here.
    TakeBack,
    /// Replace the configuration (paired computers are edited with `SetPeer`).
    SetConfig {
        config: Box<Config>,
    },
    SetPeer {
        id: String,
        patch: PeerPatch,
    },
    /// Pair with a computer by address (`ip`, `ip:port`, host name) or by the
    /// device id of a discovered computer.
    Pair {
        address: String,
    },
    PairRespond {
        accept: bool,
    },
    PairCancel,
    Unpair {
        id: String,
    },
    DetectMonitorInput,
    RefreshDevices,
    RequestPermissions,
    OpenPermissionSettings {
        kind: String,
    },
    /// Ignore global shortcuts while the settings window records a new one
    /// (resumes by itself after a minute).
    SuspendHotkeys {
        suspend: bool,
    },
    /// Troubleshooting: copy another computer's recent log next to this
    /// computer's logs (see [`peer_log_path`]).
    FetchLogs {
        target: Target,
    },
    Shutdown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ThisView {
    pub id: String,
    pub name: String,
    pub os: Os,
    pub version: String,
    pub fingerprint: String,
    pub port: u16,
    pub addresses: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PeerView {
    pub id: String,
    pub name: String,
    pub os: Os,
    pub version: String,
    pub enabled: bool,
    pub connected: bool,
    pub rtt_ms: Option<f64>,
    pub address: Option<String>,
    pub side: Option<Side>,
    pub mouse_channel: Option<u8>,
    pub monitor_input: Option<u16>,
    pub key_remap: KeyRemap,
    pub active: bool,
    pub paused: bool,
    pub screen_locked: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DiscoveredView {
    pub id: String,
    pub name: String,
    pub os: Os,
    pub address: String,
    pub paired: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MouseView {
    pub unit_id: String,
    pub name: String,
    /// Zero-based channel this computer uses.
    pub channel: u8,
    pub channels: u8,
    pub battery: Option<u8>,
    /// The device Baton moves between computers.
    pub managed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MonitorView {
    pub available: bool,
    pub name: Option<String>,
    /// Input currently shown, when readable.
    pub current_input: Option<u16>,
    /// This computer's input (configured, else detected).
    pub my_input: Option<u16>,
    pub detected_input: Option<u16>,
    pub error: Option<String>,
    pub inputs: Vec<(u16, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PermissionsView {
    pub accessibility: bool,
    pub input_monitoring: bool,
    pub all_granted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PairingView {
    pub peer_name: String,
    pub peer_os: Os,
    pub code: String,
    /// The other computer asked to pair with this one.
    pub incoming: bool,
    pub local_confirmed: bool,
    pub remote_confirmed: bool,
    pub status: String,
}

/// Everything the UI shows, published on every change.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Snapshot {
    pub this: ThisView,
    /// Device id of the computer in use.
    pub active: String,
    pub active_name: String,
    pub is_active: bool,
    /// Name of the computer this one forwards its keyboard/mouse to.
    pub forwarding_to: Option<String>,
    pub switching: bool,
    pub peers: Vec<PeerView>,
    pub discovered: Vec<DiscoveredView>,
    pub mice: Vec<MouseView>,
    pub monitor: MonitorView,
    pub permissions: PermissionsView,
    pub hook_running: bool,
    pub secure_input: bool,
    pub pairing: Option<PairingView>,
    pub config: Config,
    pub last_error: Option<String>,
    pub hints: Vec<String>,
}

/// One-off events for the HUD, notifications and window management.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Notice {
    Switched { to: String, to_self: bool, os: Os },
    Error { message: String },
    Info { message: String },
    PairingRequest { name: String, code: String },
    Paired { name: String },
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("{0}")]
    Start(String),
}

/// Cheap, cloneable handle to the running engine.
#[derive(Clone)]
pub struct EngineHandle {
    cmd: mpsc::UnboundedSender<Command>,
    snap: watch::Receiver<Arc<Snapshot>>,
    notices: broadcast::Sender<Notice>,
}

impl EngineHandle {
    pub fn send(&self, cmd: Command) {
        let _ = self.cmd.send(cmd);
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snap.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.snap.clone()
    }

    pub fn notices(&self) -> broadcast::Receiver<Notice> {
        self.notices.subscribe()
    }

    pub fn is_running(&self) -> bool {
        !self.cmd.is_closed()
    }
}

/// Start the engine on a dedicated runtime thread.
pub fn start(opts: EngineOptions) -> Result<EngineHandle, EngineError> {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (snap_tx, snap_rx) = watch::channel(Arc::new(Snapshot::default()));
    let (notice_tx, _) = broadcast::channel(64);
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let notices = notice_tx.clone();
    std::thread::Builder::new()
        .name("baton-engine".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("baton-rt")
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
            };
            rt.block_on(async move {
                match engine::Engine::new(opts, snap_tx, notice_tx) {
                    Ok((engine, chans)) => {
                        let _ = ready_tx.send(Ok(()));
                        engine.run(cmd_rx, chans).await;
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            });
        })
        .map_err(|e| EngineError::Start(e.to_string()))?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(EngineHandle {
            cmd: cmd_tx,
            snap: snap_rx,
            notices,
        }),
        Ok(Err(e)) => Err(EngineError::Start(e)),
        Err(_) => Err(EngineError::Start("engine thread exited".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_json_shapes() {
        let c: Command = serde_json::from_str(r#"{"cmd":"switch","target":"next"}"#).unwrap();
        assert_eq!(
            c,
            Command::Switch {
                target: Target::Next
            }
        );
        let c: Command =
            serde_json::from_str(r#"{"cmd":"switch","target":{"peer":"HP"}}"#).unwrap();
        assert_eq!(
            c,
            Command::Switch {
                target: Target::Peer("HP".into())
            }
        );
        let c: Command = serde_json::from_str(
            r#"{"cmd":"set_peer","id":"x","patch":{"side":null,"mouse_channel":1}}"#,
        )
        .unwrap();
        let Command::SetPeer { patch, .. } = c else {
            panic!()
        };
        assert_eq!(patch.side, Some(None));
        assert_eq!(patch.mouse_channel, Some(Some(1)));
        assert_eq!(patch.monitor_input, None);
        let c: Command = serde_json::from_str(r#"{"cmd":"toggle_lock"}"#).unwrap();
        assert_eq!(c, Command::ToggleLock);
    }
}

/// Load the configuration stored in `data_dir` (defaults when missing).
/// Where the log fetched from another computer is saved.
pub fn peer_log_path(
    data_dir: &std::path::Path,
    peer_id: &str,
    peer_name: &str,
) -> std::path::PathBuf {
    let mut name: String = peer_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    if name.is_empty() {
        name = peer_id.chars().take(8).collect();
    }
    data_dir.join("logs").join(format!("from-{name}.log"))
}

pub fn load_config(data_dir: &std::path::Path) -> Config {
    engine::load_config(&data_dir.join("config.toml"))
}
