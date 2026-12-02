//! User configuration, persisted as TOML. Every section has defaults so older
//! or partial files keep loading.

use serde::{Deserialize, Serialize};

use crate::geometry::Side;
use crate::keys::{Hotkey, KeyRemap};
use crate::protocol::Os;

pub const CONFIG_VERSION: u32 = 1;
pub const DEFAULT_PORT: u16 = 47833;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub general: General,
    pub switching: Switching,
    pub hotkeys: Vec<HotkeyBinding>,
    pub mouse: MouseCfg,
    pub keyboard: KeyboardCfg,
    pub monitor: MonitorCfg,
    pub clipboard: ClipboardCfg,
    pub network: NetworkCfg,
    pub updates: UpdatesCfg,
    pub peers: Vec<PeerCfg>,
    /// When the settings shared with paired computers (monitor and clipboard)
    /// last changed, in Unix milliseconds. The newest copy wins.
    pub shared_stamp: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            general: General::default(),
            switching: Switching::default(),
            hotkeys: default_hotkeys(),
            mouse: MouseCfg::default(),
            keyboard: KeyboardCfg::default(),
            monitor: MonitorCfg::default(),
            clipboard: ClipboardCfg::default(),
            network: NetworkCfg::default(),
            updates: UpdatesCfg::default(),
            peers: Vec::new(),
            shared_stamp: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// This computer's name as shown on the other computers.
    pub name: String,
    pub launch_at_login: bool,
    /// Show a small overlay naming the computer you switched to.
    pub show_hud: bool,
    /// While another computer is active and this one forwards the keyboard,
    /// keep this computer awake and unlocked (a locked Mac stops forwarding).
    pub keep_awake: bool,
    /// Baton paused: no switching, no forwarding.
    pub paused: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            name: String::new(),
            launch_at_login: true,
            show_hud: true,
            keep_awake: true,
            paused: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Switch when the pointer is pushed against the edge.
    #[default]
    Edge,
    /// Switch only while the modifier is held (e.g. Ctrl + move to the edge).
    Modifier,
    /// Never switch from edges; use shortcuts, the menu or Raycast.
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModifierKey {
    #[default]
    Ctrl,
    Alt,
    Shift,
    Super,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Switching {
    pub trigger: Trigger,
    pub modifier: ModifierKey,
    /// Hold the pointer against the edge this long before switching.
    pub delay_ms: u32,
    /// A fast flick into the edge switches even when a delay is set.
    pub flick: bool,
    pub corner_dead_zone: u32,
    pub block_while_dragging: bool,
    pub cooldown_ms: u32,
    /// Lock the pointer to the current computer (edges do nothing).
    pub locked: bool,
}

impl Default for Switching {
    fn default() -> Self {
        Self {
            trigger: Trigger::Edge,
            modifier: ModifierKey::Ctrl,
            delay_ms: 0,
            flick: true,
            corner_dead_zone: 12,
            block_while_dragging: true,
            cooldown_ms: 350,
            locked: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum HotkeyAction {
    /// Move mouse, keyboard and monitor to the next computer.
    SwitchNext,
    /// Move to the previous computer.
    SwitchPrevious,
    /// Move to a specific computer (`peer` is a device id, or "self").
    SwitchTo { peer: String },
    /// Switch only the monitor input to the next computer.
    MonitorNext,
    /// Toggle "lock pointer to this computer".
    ToggleLock,
    /// Pause or resume Baton.
    TogglePause,
    /// Emergency: stop forwarding and take control locally.
    TakeBack,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyBinding {
    pub action: HotkeyAction,
    pub shortcut: String,
    pub enabled: bool,
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        Self {
            action: HotkeyAction::SwitchNext,
            shortcut: String::new(),
            enabled: true,
        }
    }
}

impl HotkeyBinding {
    pub fn parsed(&self) -> Option<Hotkey> {
        if !self.enabled {
            return None;
        }
        self.shortcut.parse().ok()
    }
}

pub fn default_hotkeys() -> Vec<HotkeyBinding> {
    vec![
        HotkeyBinding {
            action: HotkeyAction::SwitchNext,
            shortcut: "Ctrl+Alt+Super+Right".into(),
            enabled: true,
        },
        HotkeyBinding {
            action: HotkeyAction::SwitchPrevious,
            shortcut: "Ctrl+Alt+Super+Left".into(),
            enabled: true,
        },
        HotkeyBinding {
            action: HotkeyAction::MonitorNext,
            shortcut: "Ctrl+Alt+Super+M".into(),
            enabled: true,
        },
        HotkeyBinding {
            action: HotkeyAction::ToggleLock,
            shortcut: "Ctrl+Alt+Super+L".into(),
            enabled: true,
        },
        HotkeyBinding {
            action: HotkeyAction::TakeBack,
            shortcut: "Ctrl+Alt+Super+Escape".into(),
            enabled: true,
        },
    ]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseMode {
    /// The Logitech mouse hops to the other computer's Easy-Switch channel
    /// (native input there, ~1–2 s Bluetooth reconnect).
    #[default]
    EasySwitch,
    /// The mouse stays here and its movement is forwarded over the network
    /// (instant).
    Network,
    /// The mouse never follows.
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseCfg {
    pub mode: MouseMode,
    /// Unit id of the Logitech mouse to move (None = first one found).
    pub device: Option<String>,
    /// Forward over the network when Easy-Switch is not possible (channel of
    /// the target computer unknown, device not reachable).
    pub network_fallback: bool,
    /// When the mouse is switched with its own button, make that computer
    /// active so the keyboard (and monitor) follow.
    pub follow_manual_switch: bool,
    /// Pointer speed multiplier for forwarded movement.
    pub pointer_speed: f64,
    /// Scroll speed multiplier for forwarded wheel events.
    pub scroll_speed: f64,
    /// Zero-based Easy-Switch channel this computer uses (learned).
    pub this_channel: Option<u8>,
    /// Also forward this computer's own trackpad (and other non-Logitech
    /// pointing devices) to the active computer.
    pub forward_trackpad: bool,
}

impl Default for MouseCfg {
    fn default() -> Self {
        Self {
            mode: MouseMode::EasySwitch,
            device: None,
            network_fallback: true,
            follow_manual_switch: true,
            pointer_speed: 1.0,
            scroll_speed: 1.0,
            this_channel: None,
            forward_trackpad: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyboardCfg {
    /// Forward keys typed on this computer to the active computer.
    pub follow: bool,
    /// Also forward this computer's own (built-in) keyboard. External USB and
    /// Bluetooth keyboards always follow when `follow` is on.
    pub builtin: bool,
}

impl Default for KeyboardCfg {
    fn default() -> Self {
        Self {
            follow: true,
            builtin: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorSwitchOn {
    /// Every switch (edge, shortcut, menu) also switches the monitor.
    #[default]
    Always,
    /// Only shortcuts, the menu and Raycast switch the monitor; edge
    /// crossings leave it alone.
    ShortcutsOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorCfg {
    pub enabled: bool,
    pub switch_on: MonitorSwitchOn,
    /// Name of the monitor to control (None = first external monitor that
    /// answers DDC/CI).
    pub monitor: Option<String>,
    /// This computer's input code on that monitor (None = detect).
    pub input: Option<u16>,
    /// Wait this long after a switch before changing the input.
    pub delay_ms: u32,
}

impl Default for MonitorCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            switch_on: MonitorSwitchOn::Always,
            monitor: None,
            input: None,
            delay_ms: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardCfg {
    /// Send the clipboard to the computer you switch to.
    pub enabled: bool,
    pub images: bool,
    pub max_mb: u32,
}

impl Default for ClipboardCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            images: true,
            max_mb: 16,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkCfg {
    pub port: u16,
    pub discovery: bool,
    /// Keep the Wi-Fi radio awake while another computer is controlled from
    /// here, avoiding power-save latency spikes.
    pub low_latency: bool,
}

impl Default for NetworkCfg {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            discovery: true,
            low_latency: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatesCfg {
    pub auto_check: bool,
    pub auto_install: bool,
}

impl Default for UpdatesCfg {
    fn default() -> Self {
        Self {
            auto_check: true,
            auto_install: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeerCfg {
    pub id: String,
    pub name: String,
    pub os: Os,
    /// SHA-256 of the peer's certificate (hex), pinned at pairing.
    pub fingerprint: String,
    /// Last known `ip:port` addresses.
    pub addresses: Vec<String>,
    /// Where the peer sits relative to this computer.
    pub side: Option<Side>,
    /// When `side` was last arranged by hand (unix ms, 0 = never). The newer
    /// arrangement wins when two computers disagree.
    pub side_stamp: u64,
    /// Zero-based Easy-Switch channel the mouse uses on the peer.
    pub mouse_channel: Option<u8>,
    /// Input code of the peer on the shared monitor.
    pub monitor_input: Option<u16>,
    /// Modifier remap applied to keys forwarded to the peer.
    pub key_remap: KeyRemap,
    pub enabled: bool,
}

impl Default for PeerCfg {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            os: Os::Other,
            fingerprint: String::new(),
            addresses: Vec::new(),
            side: None,
            side_stamp: 0,
            mouse_channel: None,
            monitor_input: None,
            key_remap: KeyRemap::default(),
            enabled: true,
        }
    }
}

/// Settings synchronized between paired computers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedSettings {
    pub stamp: u64,
    pub monitor_enabled: bool,
    pub monitor_switch_on: MonitorSwitchOn,
    pub clipboard_enabled: bool,
    pub clipboard_images: bool,
}

impl SharedSettings {
    pub fn same_values(&self, o: &SharedSettings) -> bool {
        self.monitor_enabled == o.monitor_enabled
            && self.monitor_switch_on == o.monitor_switch_on
            && self.clipboard_enabled == o.clipboard_enabled
            && self.clipboard_images == o.clipboard_images
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("invalid config: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("cannot serialize config: {0}")]
    Serialize(#[from] toml::ser::Error),
}

impl Config {
    pub fn from_toml(s: &str) -> Result<Self, ConfigError> {
        let mut c: Config = toml::from_str(s)?;
        c.sanitize();
        Ok(c)
    }

    pub fn to_toml(&self) -> Result<String, ConfigError> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Clamp values into sane ranges and drop duplicates.
    pub fn sanitize(&mut self) {
        self.version = CONFIG_VERSION;
        let s = &mut self.switching;
        s.delay_ms = s.delay_ms.min(2000);
        s.corner_dead_zone = s.corner_dead_zone.min(200);
        s.cooldown_ms = s.cooldown_ms.clamp(100, 5000);
        if self.network.port < 1024 {
            self.network.port = DEFAULT_PORT;
        }
        self.mouse.pointer_speed = self.mouse.pointer_speed.clamp(0.1, 5.0);
        self.mouse.scroll_speed = self.mouse.scroll_speed.clamp(0.1, 10.0);
        self.clipboard.max_mb = self.clipboard.max_mb.clamp(1, 128);
        self.monitor.delay_ms = self.monitor.delay_ms.min(5000);
        let mut seen = std::collections::HashSet::new();
        self.peers
            .retain(|p| !p.id.is_empty() && seen.insert(p.id.clone()));
        // Two peers cannot share a side.
        let mut sides = std::collections::HashSet::new();
        for p in &mut self.peers {
            if let Some(side) = p.side {
                if !sides.insert(side) {
                    p.side = None;
                }
            }
        }
    }

    /// Settings kept identical on every paired computer.
    pub fn shared(&self) -> SharedSettings {
        SharedSettings {
            stamp: self.shared_stamp,
            monitor_enabled: self.monitor.enabled,
            monitor_switch_on: self.monitor.switch_on,
            clipboard_enabled: self.clipboard.enabled,
            clipboard_images: self.clipboard.images,
        }
    }

    pub fn apply_shared(&mut self, s: &SharedSettings) {
        self.shared_stamp = s.stamp;
        self.monitor.enabled = s.monitor_enabled;
        self.monitor.switch_on = s.monitor_switch_on;
        self.clipboard.enabled = s.clipboard_enabled;
        self.clipboard.images = s.clipboard_images;
    }

    pub fn peer(&self, id: &str) -> Option<&PeerCfg> {
        self.peers.iter().find(|p| p.id == id)
    }

    pub fn peer_mut(&mut self, id: &str) -> Option<&mut PeerCfg> {
        self.peers.iter_mut().find(|p| p.id == id)
    }

    pub fn peer_on_side(&self, side: Side) -> Option<&PeerCfg> {
        self.peers
            .iter()
            .find(|p| p.enabled && p.side == Some(side))
    }

    /// Place `id` on `side`, moving whoever was there before off it.
    pub fn set_peer_side(&mut self, id: &str, side: Option<Side>) {
        if let Some(side) = side {
            for p in &mut self.peers {
                if p.id != id && p.side == Some(side) {
                    p.side = None;
                }
            }
        }
        if let Some(p) = self.peer_mut(id) {
            p.side = side;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_roundtrip() {
        let c = Config::default();
        let s = c.to_toml().unwrap();
        let back = Config::from_toml(&s).unwrap();
        assert_eq!(c, back);
        for h in &c.hotkeys {
            assert!(h.parsed().is_some(), "{}", h.shortcut);
        }
    }

    #[test]
    fn partial_file_loads_with_defaults() {
        let c = Config::from_toml("[switching]\ntrigger = \"modifier\"\n").unwrap();
        assert_eq!(c.switching.trigger, Trigger::Modifier);
        assert_eq!(c.network.port, DEFAULT_PORT);
        assert!(c.monitor.enabled);
    }

    #[test]
    fn sanitize_clamps_and_dedups() {
        let mut c = Config::default();
        c.switching.delay_ms = 99_999;
        c.network.port = 80;
        c.peers.push(PeerCfg {
            id: "a".into(),
            side: Some(Side::Right),
            ..Default::default()
        });
        c.peers.push(PeerCfg {
            id: "a".into(),
            ..Default::default()
        });
        c.peers.push(PeerCfg {
            id: "b".into(),
            side: Some(Side::Right),
            ..Default::default()
        });
        c.sanitize();
        assert_eq!(c.switching.delay_ms, 2000);
        assert_eq!(c.network.port, DEFAULT_PORT);
        assert_eq!(c.peers.len(), 2);
        assert_eq!(c.peers[1].side, None);
    }

    #[test]
    fn set_side_moves_previous_occupant() {
        let mut c = Config::default();
        c.peers.push(PeerCfg {
            id: "a".into(),
            side: Some(Side::Right),
            ..Default::default()
        });
        c.peers.push(PeerCfg {
            id: "b".into(),
            ..Default::default()
        });
        c.set_peer_side("b", Some(Side::Right));
        assert_eq!(c.peer("a").unwrap().side, None);
        assert_eq!(c.peer_on_side(Side::Right).unwrap().id, "b");
    }
}
