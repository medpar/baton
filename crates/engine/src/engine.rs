//! The engine actor. One task owns all state; everything else (hooks, network
//! readers, blocking device I/O) talks to it through channels.

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use baton_core::config::{
    Config, HotkeyAction, ModifierKey, MonitorSwitchOn, MouseMode, PeerCfg, Trigger,
};
use baton_core::ddc::InputSource;
use baton_core::edge::EdgeParams;
use baton_core::geometry::{Display, Layout, Side};
use baton_core::keys::{Hotkey, Mods};
use baton_core::protocol::{
    self, ClipboardItem, Control, Entry, Hello, Input, MouseInfo, Os, PROTOCOL_VERSION, Status,
    SwitchReason,
};
use baton_net::{Discovery, DiscoveryEvent, Found, Identity, Link, LinkEvent, LinkHandle, Net};
use baton_sys::hid::LogiDevice;
use baton_sys::hook::{HookConfig, HookEvent, HookShared};
use baton_sys::platform;
use tokio::sync::{broadcast, mpsc, watch};

use crate::injector::{self, Speeds};
use crate::{
    Command, DiscoveredView, EngineOptions, MonitorView, MouseView, Notice, PairingView, PeerPatch,
    PeerView, PermissionsView, Snapshot, Target, ThisView,
};

const SWITCH_ACCEPT_TIMEOUT: Duration = Duration::from_millis(1500);
const MOUSE_ARRIVAL_TIMEOUT: Duration = Duration::from_secs(6);
const PAIRING_TIMEOUT: Duration = Duration::from_secs(120);
const PENDING_LINK_TIMEOUT: Duration = Duration::from_secs(60);
const ACTIVITY_INTERVAL: Duration = Duration::from_secs(20);

pub struct Channels {
    hook_rx: mpsc::UnboundedReceiver<HookEvent>,
    link_rx: mpsc::UnboundedReceiver<Link>,
    disc_rx: mpsc::UnboundedReceiver<DiscoveryEvent>,
    ev_rx: mpsc::UnboundedReceiver<(u64, LinkEvent)>,
    task_rx: mpsc::UnboundedReceiver<Task>,
}

enum Task {
    Dialed {
        peer: Option<String>,
        pairing: Option<String>,
        result: Result<Link, String>,
    },
    MiceScanned {
        paths: Vec<CString>,
        devices: Option<Vec<LogiDevice>>,
        external: Option<baton_sys::hid::ExternalInput>,
    },
    MouseSwitched {
        /// Unit id of the mouse that was sent away.
        result: Result<String, String>,
    },
    MonitorRead {
        explicit: bool,
        result: Result<(Option<String>, u16), String>,
    },
    MonitorSet {
        input: u16,
        result: Result<(), String>,
        ask_peers: bool,
    },
    ClipboardRead {
        target: String,
        count: u64,
        item: Option<ClipboardItem>,
    },
    ClipboardWritten {
        count: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Role {
    Pending,
    Pairing,
    Peer(String),
}

struct LinkState {
    handle: LinkHandle,
    role: Role,
    since: Instant,
}

#[derive(Default)]
struct PeerRuntime {
    hello: Option<Hello>,
    status: Status,
}

struct OutSwitch {
    id: u64,
    dest: String,
    sent_at: Instant,
    accepted: bool,
    mouse_plan: Option<(String, u8)>,
    monitor_plan: Option<u16>,
    reason: SwitchReason,
}

struct InSwitch {
    id: u64,
    from: String,
    deadline: Instant,
}

struct Pairing {
    link: u64,
    incoming: bool,
    peer_id: String,
    peer_name: String,
    peer_os: Os,
    fingerprint: String,
    remote: SocketAddr,
    code: String,
    local_ok: bool,
    remote_ok: bool,
    started: Instant,
    status: String,
}

#[derive(Default)]
struct MonitorState {
    name: Option<String>,
    available: bool,
    current: Option<u16>,
    detected: Option<u16>,
    error: Option<String>,
}

pub struct Engine {
    opts: EngineOptions,
    cfg: Config,
    cfg_path: PathBuf,
    id: Identity,
    net: Arc<Net>,
    discovery: Option<Discovery>,
    shared: Arc<HookShared>,
    hook: Option<platform::HookHandle>,
    hook_tx: mpsc::UnboundedSender<HookEvent>,
    hook_error: Option<String>,
    inject_tx: std::sync::mpsc::Sender<Input>,
    speeds: Arc<Speeds>,
    ev_tx: mpsc::UnboundedSender<(u64, LinkEvent)>,
    task_tx: mpsc::UnboundedSender<Task>,
    snap_tx: watch::Sender<Arc<Snapshot>>,
    notice_tx: broadcast::Sender<Notice>,

    links: HashMap<u64, LinkState>,
    peer_links: HashMap<String, u64>,
    runtime: HashMap<String, PeerRuntime>,
    discovered: HashMap<String, Found>,
    dialing: HashSet<String>,
    next_dial: HashMap<String, (Instant, u32)>,

    active: String,
    out_switch: Option<OutSwitch>,
    in_switch: Option<InSwitch>,
    next_switch_id: u64,
    /// Log requests sent to other computers, awaiting their reply.
    pending_logs: HashSet<u64>,
    /// Modifiers physically held on this keyboard while forwarding.
    forwarded_mods: baton_core::keys::ModState,
    /// An Easy-Switch mouse has answered over HID++ on this computer.
    hidpp_seen: bool,
    /// An external pointing device moved here in the last minute (Windows).
    pointer_moving: bool,

    mice: Vec<LogiDevice>,
    mouse_paths: Vec<CString>,
    scan_in_flight: bool,
    last_scan: Instant,
    last_full_scan: Instant,
    /// Windows: when the mouse was last asked whether it is still here.
    last_verify: Instant,
    /// Windows: no looking for the mouse before this (it was just sent
    /// away, or the last look found nothing).
    arrival_probe_at: Instant,

    monitor: MonitorState,
    displays: Vec<Display>,
    last_hook_cfg: Option<HookConfig>,
    last_status: HashMap<String, Status>,
    pairing: Option<Pairing>,

    clip_sent_count: u64,
    clip_digest: Option<[u8; 32]>,

    permissions: baton_sys::Permissions,
    secure_input: bool,
    screen_locked: bool,
    last_error: Option<String>,
    last_activity_sent: Instant,
    last_input_sent: Instant,
    last_slow_tick: Instant,
    /// Wall clock at the last slow tick (unix ms), to notice sleep.
    last_slow_wall_ms: u64,
    /// No network at the last slow tick.
    net_down: bool,
    hotkeys_suspended_until: Option<Instant>,
    addresses: Vec<String>,
    external_input: baton_sys::hid::ExternalInput,
    /// When an external keyboard / pointer was last seen.
    external_seen: (Option<Instant>, Option<Instant>),
    last_external_check: Instant,
    dirty: bool,
}

/// This computer's LAN address (no packet is sent).
fn local_addresses() -> Vec<String> {
    let probe = || -> Option<String> {
        let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect("192.0.2.1:9").ok()?;
        let ip = s.local_addr().ok()?.ip();
        (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
    };
    probe().into_iter().collect()
}

pub fn load_config(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(s) => Config::from_toml(&s).unwrap_or_else(|e| {
            tracing::error!("config.toml is invalid ({e}); using defaults");
            Config::default()
        }),
        Err(_) => Config::default(),
    }
}

fn mods_for(m: ModifierKey) -> Mods {
    match m {
        ModifierKey::Ctrl => Mods::CTRL,
        ModifierKey::Alt => Mods::ALT,
        ModifierKey::Shift => Mods::SHIFT,
        ModifierKey::Super => Mods::SUPER,
    }
}

fn side_rank(side: Option<Side>) -> i32 {
    match side {
        Some(Side::Left) => -2,
        Some(Side::Top) => -1,
        Some(Side::Bottom) => 1,
        Some(Side::Right) => 2,
        None => 3,
    }
}

impl Engine {
    pub fn new(
        opts: EngineOptions,
        snap_tx: watch::Sender<Arc<Snapshot>>,
        notice_tx: broadcast::Sender<Notice>,
    ) -> Result<(Engine, Channels), String> {
        std::fs::create_dir_all(&opts.data_dir)
            .map_err(|e| format!("cannot create {}: {e}", opts.data_dir.display()))?;
        let cfg_path = opts.data_dir.join("config.toml");
        let mut cfg = load_config(&cfg_path);
        if cfg.general.name.trim().is_empty() {
            cfg.general.name = if opts.hardware {
                platform::computer_name()
            } else {
                "Test".into()
            };
        }
        let id = Identity::load_or_create(&opts.data_dir).map_err(|e| e.to_string())?;
        let port = opts.port_override.unwrap_or(cfg.network.port);
        let (net, link_rx) = Net::bind(&id, port).map_err(|e| format!("network: {e}"))?;
        let (disc_tx, disc_rx) = mpsc::unbounded_channel();
        let discovery = if cfg.network.discovery {
            match Discovery::start(&id, &cfg.general.name, net.port(), disc_tx) {
                Ok(d) => Some(d),
                Err(e) => {
                    tracing::warn!("discovery unavailable: {e}");
                    None
                }
            }
        } else {
            None
        };
        let (hook_tx, hook_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let (task_tx, task_rx) = mpsc::unbounded_channel();
        let speeds = Speeds::new(cfg.mouse.pointer_speed, cfg.mouse.scroll_speed);
        let shared = HookShared::new();
        let inject_tx = injector::spawn(opts.hardware, speeds.clone(), shared.clone());
        let me = id.device_id.clone();
        let long_ago = Instant::now() - Duration::from_secs(3600);
        let engine = Engine {
            opts,
            cfg,
            cfg_path,
            id,
            net,
            discovery,
            shared,
            hook: None,
            hook_tx,
            hook_error: None,
            inject_tx,
            speeds,
            ev_tx,
            task_tx,
            snap_tx,
            notice_tx,
            links: HashMap::new(),
            peer_links: HashMap::new(),
            runtime: HashMap::new(),
            discovered: HashMap::new(),
            dialing: HashSet::new(),
            next_dial: HashMap::new(),
            active: me,
            out_switch: None,
            in_switch: None,
            next_switch_id: 1,
            pending_logs: HashSet::new(),
            forwarded_mods: Default::default(),
            hidpp_seen: false,
            pointer_moving: false,
            mice: Vec::new(),
            mouse_paths: Vec::new(),
            scan_in_flight: false,
            last_scan: long_ago,
            last_full_scan: long_ago,
            last_verify: long_ago,
            arrival_probe_at: long_ago,
            monitor: MonitorState::default(),
            displays: Vec::new(),
            last_hook_cfg: None,
            last_status: HashMap::new(),
            pairing: None,
            clip_sent_count: 0,
            clip_digest: None,
            permissions: baton_sys::Permissions::default(),
            secure_input: false,
            screen_locked: false,
            last_error: None,
            last_activity_sent: long_ago,
            last_input_sent: long_ago,
            last_slow_tick: long_ago,
            last_slow_wall_ms: 0,
            net_down: false,
            hotkeys_suspended_until: None,
            addresses: local_addresses(),
            external_input: baton_sys::hid::ExternalInput::default(),
            external_seen: (None, None),
            last_external_check: long_ago,
            dirty: true,
        };
        Ok((
            engine,
            Channels {
                hook_rx,
                link_rx,
                disc_rx,
                ev_rx,
                task_rx,
            },
        ))
    }

    fn me(&self) -> &str {
        &self.id.device_id
    }

    fn is_active(&self) -> bool {
        self.active == self.id.device_id
    }

    fn peer_link(&self, id: &str) -> Option<&LinkHandle> {
        let lid = self.peer_links.get(id)?;
        self.links
            .get(lid)
            .map(|l| &l.handle)
            .filter(|h| !h.is_closed())
    }

    fn is_connected(&self, id: &str) -> bool {
        self.peer_link(id).is_some()
    }

    fn peer_name(&self, id: &str) -> String {
        if id == self.me() {
            return self.cfg.general.name.clone();
        }
        self.cfg
            .peer(id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "another computer".into())
    }

    fn notice(&self, n: Notice) {
        let _ = self.notice_tx.send(n);
    }

    fn error(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        tracing::warn!("{msg}");
        self.last_error = Some(msg.clone());
        self.notice(Notice::Error { message: msg });
        self.dirty = true;
    }

    fn save_config(&mut self) {
        self.cfg.sanitize();
        match self.cfg.to_toml() {
            Ok(s) => {
                let tmp = self.cfg_path.with_extension("toml.tmp");
                if std::fs::write(&tmp, s)
                    .and_then(|_| std::fs::rename(&tmp, &self.cfg_path))
                    .is_err()
                {
                    tracing::error!("cannot write {}", self.cfg_path.display());
                }
            }
            Err(e) => tracing::error!("cannot serialize config: {e}"),
        }
        self.dirty = true;
    }

    // ------------------------------------------------------------------
    // Main loop
    // ------------------------------------------------------------------

    pub async fn run(mut self, mut cmd_rx: mpsc::UnboundedReceiver<Command>, mut ch: Channels) {
        self.refresh_displays();
        self.refresh_permissions();
        self.try_start_hook();
        self.apply_hook_config();
        if self.opts.hardware {
            self.spawn_mouse_scan(true, None);
            self.spawn_monitor_read(false);
        }
        self.dial_missing();
        self.publish();

        let mut tick = tokio::time::interval(Duration::from_millis(250));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut fast = tokio::time::interval(Duration::from_millis(40));
        fast.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                c = cmd_rx.recv() => match c {
                    Some(Command::Shutdown) | None => break,
                    Some(c) => self.on_command(c),
                },
                Some(e) = ch.hook_rx.recv() => self.on_hook(e),
                Some(l) = ch.link_rx.recv() => self.on_new_link(l, None),
                Some(d) = ch.disc_rx.recv() => self.on_discovery(d),
                Some((id, ev)) = ch.ev_rx.recv() => self.on_link_event(id, ev),
                Some(t) = ch.task_rx.recv() => self.on_task(t),
                _ = tick.tick() => self.on_tick(),
                _ = fast.tick() => self.on_fast_tick(),
            }
            self.send_status_if_changed();
            if self.dirty {
                self.publish();
            }
        }
        self.shutdown();
    }

    fn shutdown(&mut self) {
        tracing::info!("engine shutting down");
        if !self.is_active() {
            if let Some(l) = self.peer_link(&self.active.clone()) {
                l.send_input(Input::ReleaseAll);
            }
        }
        for l in self.links.values() {
            l.handle.send(Control::Bye);
        }
        self.shared.set_forwarding(false, false);
        self.shared.set_edges_enabled(false);
        if self.opts.hardware {
            platform::set_cursor_frozen(false);
            platform::set_keep_awake(false);
        }
        if let Some(mut h) = self.hook.take() {
            h.stop();
        }
        if let Some(d) = &self.discovery {
            d.shutdown();
        }
        self.net.close();
    }

    // ------------------------------------------------------------------
    // Hooks and local state
    // ------------------------------------------------------------------

    fn try_start_hook(&mut self) {
        if !self.opts.hardware || self.hook.as_ref().is_some_and(|h| h.is_running()) {
            return;
        }
        match platform::start_hook(self.shared.clone(), self.hook_tx.clone()) {
            Ok(h) => {
                tracing::info!("input hook running");
                self.hook = Some(h);
                self.hook_error = None;
            }
            Err(e) => {
                if self.hook_error.as_deref() != Some(&e.to_string()) {
                    tracing::warn!("input hook unavailable: {e}");
                }
                self.hook_error = Some(e.to_string());
            }
        }
        self.dirty = true;
    }

    fn refresh_displays(&mut self) {
        if !self.opts.hardware {
            if self.displays.is_empty() {
                self.displays = vec![Display {
                    id: 1,
                    rect: baton_core::geometry::Rect::new(0.0, 0.0, 1920.0, 1080.0),
                    scale: 1.0,
                    primary: true,
                    builtin: false,
                    name: "Test".into(),
                }];
            }
            return;
        }
        let d = platform::displays();
        if !d.is_empty() && d != self.displays {
            self.displays = d;
            self.apply_hook_config();
            self.dirty = true;
        }
    }

    fn refresh_permissions(&mut self) {
        if !self.opts.hardware {
            self.permissions = baton_sys::Permissions {
                accessibility: true,
                input_monitoring: true,
                post_events: true,
            };
            return;
        }
        let p = platform::permissions();
        if p != self.permissions {
            self.permissions = p;
            self.dirty = true;
        }
    }

    fn connected_peer_on(&self, side: Side) -> Option<String> {
        self.cfg
            .peer_on_side(side)
            .filter(|p| self.is_connected(&p.id))
            .map(|p| p.id.clone())
    }

    fn apply_hook_config(&mut self) {
        let paused = self.cfg.general.paused;
        let active_here = self.is_active();
        let s = &self.cfg.switching;
        let armed: Vec<Side> = if active_here && !paused && !s.locked && s.trigger != Trigger::Off {
            Side::ALL
                .into_iter()
                .filter(|side| self.connected_peer_on(*side).is_some())
                .collect()
        } else {
            Vec::new()
        };
        let params = EdgeParams {
            tolerance: 1.0,
            delay_ms: s.delay_ms as u64,
            flick_velocity: if s.flick && s.delay_ms > 0 {
                2500.0
            } else {
                0.0
            },
            corner_dead_zone: s.corner_dead_zone as f64,
            rearm_distance: 24.0,
            cooldown_ms: s.cooldown_ms as u64,
            block_while_dragging: s.block_while_dragging,
        };
        let require_modifier = (s.trigger == Trigger::Modifier).then(|| mods_for(s.modifier));
        let hotkeys: Vec<Hotkey> = if self.hotkeys_suspended_until.is_some() {
            Vec::new()
        } else {
            self.cfg.hotkeys.iter().filter_map(|h| h.parsed()).collect()
        };
        let edges = !armed.is_empty();
        let hc = HookConfig {
            layout: Layout::new(self.displays.clone()),
            armed,
            params,
            require_modifier,
            hotkeys,
        };
        if self.last_hook_cfg.as_ref() != Some(&hc) {
            self.shared.set_config(hc.clone());
            self.last_hook_cfg = Some(hc);
        }
        self.shared.set_edges_enabled(edges);

        let target_ok = !active_here && self.is_connected(&self.active);
        // Without hardware (tests) every device counts as external.
        let ext = if self.opts.hardware {
            self.external_input
        } else {
            baton_sys::hid::ExternalInput {
                keyboard: true,
                pointer: true,
            }
        };
        let kb = &self.cfg.keyboard;
        let fk = target_ok && !paused && kb.follow && (ext.keyboard || kb.builtin);
        let m = &self.cfg.mouse;
        // The Logitech mouse normally hops by itself; local pointer input is
        // forwarded only when it is still here (hop impossible), in network
        // mode with an external mouse, or when the trackpad is opted in.
        // Where HID++ has never worked (so Baton can't send the mouse away),
        // a mouse that is moving here is treated as this computer's.
        let mouse_here = self.managed_mouse().is_some()
            || !self.opts.hardware
            || (!self.hidpp_seen && self.pointer_moving);
        let fm = target_ok
            && !paused
            && (m.forward_trackpad
                || match m.mode {
                    MouseMode::Network => ext.pointer,
                    MouseMode::EasySwitch => m.network_fallback && mouse_here,
                    MouseMode::Off => false,
                });
        let (was_fk, was_fm) = self.shared.forwarding();
        if (was_fk, was_fm) != (fk, fm) {
            tracing::info!("forwarding to the computer in use: keys={fk} pointer={fm}");
        }
        self.shared.set_forwarding(fk, fm);
        if self.opts.hardware && was_fm != fm {
            platform::set_cursor_frozen(fm);
        }
        self.speeds
            .set(self.cfg.mouse.pointer_speed, self.cfg.mouse.scroll_speed);
        if self.opts.hardware {
            platform::set_keep_awake(!active_here && self.cfg.general.keep_awake && fk);
        }
    }

    fn set_active(&mut self, id: String) {
        if self.active == id {
            return;
        }
        let prev = std::mem::replace(&mut self.active, id);
        self.forwarded_mods = Default::default();
        self.shared.set_remote_mods(baton_core::keys::Mods::NONE);
        if prev != self.id.device_id {
            if let Some(l) = self.peer_link(&prev) {
                l.send_input(Input::ReleaseAll);
            }
        }
        if self.is_active() {
            self.shared.request_disarm();
        }
        self.apply_hook_config();
        self.dirty = true;
        tracing::info!("active computer: {}", self.peer_name(&self.active.clone()));
    }

    fn my_input(&self) -> Option<u16> {
        self.cfg.monitor.input.or(self.monitor.detected)
    }

    fn peer_input(&self, id: &str) -> Option<u16> {
        self.cfg
            .peer(id)
            .and_then(|p| p.monitor_input)
            .or_else(|| self.runtime.get(id).and_then(|r| r.status.monitor_input))
    }

    fn managed_mouse(&self) -> Option<&LogiDevice> {
        match &self.cfg.mouse.device {
            Some(u) => self.mice.iter().find(|d| &d.unit_id == u),
            None => self.mice.first(),
        }
    }

    fn my_status(&self) -> Status {
        Status {
            displays: self.displays.clone(),
            active: self.is_active(),
            mice: self
                .mice
                .iter()
                .map(|d| MouseInfo {
                    unit_id: d.unit_id.clone(),
                    name: d.name.clone(),
                    channel: d.host.current,
                    channels: d.host.host_count,
                    battery: d.battery,
                })
                .collect(),
            monitor_input: self.my_input(),
            paused: self.cfg.general.paused,
            screen_locked: self.screen_locked,
            input_age_ms: self.input_age_ms(),
        }
    }

    /// Time since someone last touched this computer's own keyboard/mouse.
    fn input_age_ms(&self) -> u64 {
        let last = self.shared.last_local_input_ms();
        let hook = if last == 0 {
            u64::MAX / 2
        } else {
            baton_sys::time::now_ms().saturating_sub(last)
        };
        if !self.opts.hardware {
            return hook;
        }
        // The OS idle timer works even before the input hook has permission.
        let os = (platform::idle_seconds() * 1000.0) as u64;
        hook.min(os)
    }

    fn send_status_if_changed(&mut self) {
        if self.peer_links.is_empty() {
            return;
        }
        let st = self.my_status();
        let key = Status {
            input_age_ms: 0,
            ..st.clone()
        };
        let ids: Vec<String> = self.peer_links.keys().cloned().collect();
        for pid in ids {
            if self.last_status.get(&pid) == Some(&key) {
                continue;
            }
            if let Some(l) = self.peer_link(&pid) {
                if l.send(Control::Status(st.clone())) {
                    self.last_status.insert(pid, key.clone());
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Commands
    // ------------------------------------------------------------------

    fn on_command(&mut self, c: Command) {
        match c {
            Command::Switch { target } => self.switch_target(target, SwitchReason::Menu),
            Command::Monitor { target } => self.monitor_target(target),
            Command::MonitorInput { input } => self.set_monitor(input, true),
            Command::SetLocked { locked } => self.set_locked(locked),
            Command::ToggleLock => self.set_locked(!self.cfg.switching.locked),
            Command::SetPaused { paused } => self.set_paused(paused),
            Command::TogglePause => self.set_paused(!self.cfg.general.paused),
            Command::TakeBack => self.take_back(),
            Command::SetConfig { config } => self.set_config(*config),
            Command::SetPeer { id, patch } => self.patch_peer(&id, patch),
            Command::Pair { address } => self.start_pairing(address),
            Command::PairRespond { accept } => self.pair_respond(accept),
            Command::PairCancel => self.cancel_pairing("Pairing cancelled"),
            Command::Unpair { id } => self.unpair(&id),
            Command::DetectMonitorInput => self.spawn_monitor_read(true),
            Command::RefreshDevices => {
                self.spawn_mouse_scan(true, None);
                self.spawn_monitor_read(false);
                self.refresh_displays();
            }
            Command::RequestPermissions => {
                if self.opts.hardware {
                    platform::request_permissions();
                }
            }
            Command::OpenPermissionSettings { kind } => {
                if self.opts.hardware {
                    let k = match kind.as_str() {
                        "input_monitoring" => baton_sys::PermissionKind::InputMonitoring,
                        "local_network" => baton_sys::PermissionKind::LocalNetwork,
                        _ => baton_sys::PermissionKind::Accessibility,
                    };
                    platform::open_permission_settings(k);
                }
            }
            Command::FetchLogs { target } => self.fetch_logs(target),
            Command::SuspendHotkeys { suspend } => {
                self.hotkeys_suspended_until =
                    suspend.then(|| Instant::now() + Duration::from_secs(60));
                self.apply_hook_config();
            }
            Command::Shutdown => {}
        }
        self.dirty = true;
    }

    fn set_locked(&mut self, locked: bool) {
        self.cfg.switching.locked = locked;
        self.save_config();
        self.apply_hook_config();
        self.notice(Notice::Info {
            message: if locked {
                "Pointer locked to this computer".into()
            } else {
                "Pointer unlocked".into()
            },
        });
    }

    fn set_paused(&mut self, paused: bool) {
        self.cfg.general.paused = paused;
        if paused && !self.is_active() {
            let me = self.id.device_id.clone();
            self.set_active(me);
        }
        self.save_config();
        self.apply_hook_config();
        self.notice(Notice::Info {
            message: if paused {
                "Baton paused".into()
            } else {
                "Baton resumed".into()
            },
        });
    }

    fn set_config(&mut self, mut new: Config) {
        new.peers = std::mem::take(&mut self.cfg.peers);
        let shared_changed = !new.shared().same_values(&self.cfg.shared());
        new.shared_stamp = if shared_changed {
            unix_ms()
        } else {
            self.cfg.shared_stamp
        };
        let name_changed = new.general.name != self.cfg.general.name;
        let port_changed = new.network.port != self.cfg.network.port;
        new.sanitize();
        self.cfg = new;
        self.save_config();
        if name_changed {
            if let Some(d) = &self.discovery {
                d.set_name(&self.cfg.general.name);
            }
            self.last_status.clear();
        }
        if port_changed {
            self.notice(Notice::Info {
                message: "The new port is used after Baton restarts".into(),
            });
        }
        if shared_changed {
            self.broadcast_shared();
        }
        self.apply_hook_config();
    }

    fn broadcast_shared(&self) {
        let shared = self.cfg.shared();
        for pid in self.peer_links.keys() {
            if let Some(l) = self.peer_link(pid) {
                l.send(Control::Shared(shared));
            }
        }
    }

    fn patch_peer(&mut self, id: &str, patch: PeerPatch) {
        let Some(p) = self.cfg.peer_mut(id) else {
            return;
        };
        if let Some(n) = patch.name {
            p.name = n;
        }
        if let Some(c) = patch.mouse_channel {
            p.mouse_channel = c;
        }
        if let Some(m) = patch.monitor_input {
            p.monitor_input = m;
        }
        if let Some(r) = patch.key_remap {
            p.key_remap = r;
        }
        if let Some(e) = patch.enabled {
            p.enabled = e;
        }
        if let Some(a) = patch.addresses {
            p.addresses = a;
        }
        if let Some(side) = patch.side {
            self.place_peer(id, side);
        }
        self.save_config();
        self.apply_hook_config();
    }

    fn fetch_logs(&mut self, target: Target) {
        let Some(pid) = self
            .resolve_target(&target)
            .filter(|p| *p != self.id.device_id)
        else {
            self.error("Choose another computer to get its log from");
            return;
        };
        let Some(l) = self.peer_link(&pid).cloned() else {
            let n = self.peer_name(&pid);
            self.error(format!("{n} is not connected"));
            return;
        };
        let id = self.next_switch_id;
        self.next_switch_id += 1;
        self.pending_logs.insert(id);
        l.send(Control::LogRequest { id });
    }

    /// State that explains most problems, for the top of a shared log.
    fn diagnostics(&self) -> String {
        use std::fmt::Write;
        let mut s = String::new();
        let _ = writeln!(
            s,
            "== {} — Baton {} ({:?}) ==",
            self.cfg.general.name,
            baton_core::APP_VERSION,
            Os::current()
        );
        let _ = writeln!(
            s,
            "in use: {} (this computer: {}), paused: {}, locked: {}",
            self.peer_name(&self.active.clone()),
            self.is_active(),
            self.cfg.general.paused,
            self.cfg.switching.locked
        );
        let mice: Vec<String> = self
            .mice
            .iter()
            .map(|m| {
                format!(
                    "{} channel {}/{}",
                    m.name,
                    m.host.current + 1,
                    m.host.host_count
                )
            })
            .collect();
        let _ = writeln!(
            s,
            "mouse: {:?}, network fallback: {}, Easy-Switch mice here: {mice:?}",
            self.cfg.mouse.mode, self.cfg.mouse.network_fallback
        );
        let (fk, fm) = self.shared.forwarding();
        let _ = writeln!(
            s,
            "external devices in use: {:?}, forwarding keys={fk} pointer={fm}, HID++ seen: {}, pointer moving: {}",
            self.external_input, self.hidpp_seen, self.pointer_moving
        );
        let _ = writeln!(
            s,
            "monitor: enabled {}, {:?}, this computer's input {:?}, error {:?}",
            self.cfg.monitor.enabled,
            self.cfg.monitor.switch_on,
            self.my_input(),
            self.monitor.error
        );
        let _ = writeln!(
            s,
            "trigger: {:?}, displays: {:?}",
            self.cfg.switching.trigger, self.displays
        );
        for p in &self.cfg.peers {
            let _ = writeln!(
                s,
                "peer {}: side {:?} (stamp {}), mouse channel {:?}, monitor input {:?}, connected {}",
                p.name,
                p.side,
                p.side_stamp,
                p.mouse_channel,
                p.monitor_input,
                self.is_connected(&p.id)
            );
        }
        s
    }

    fn send_logs(&mut self, pid: &str, id: u64) {
        let Some(link) = self.peer_link(pid).cloned() else {
            return;
        };
        tracing::info!("sending this computer's log to {}", self.peer_name(pid));
        let dir = self.opts.data_dir.join("logs");
        let header = self.diagnostics();
        tokio::task::spawn_blocking(move || {
            let text = collect_logs(&dir, &header);
            link.send(Control::LogReply { id, text });
        });
    }

    fn on_log_reply(&mut self, pid: &str, id: u64, text: String) {
        if !self.pending_logs.remove(&id) {
            return;
        }
        let name = self.peer_name(pid);
        let path = crate::peer_log_path(&self.opts.data_dir, pid, &name);
        // Written whole, then renamed: readers never see half a log.
        let part = path.with_extension("log.part");
        let r = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(&part, text))
            .and_then(|_| std::fs::rename(&part, &path));
        match r {
            Ok(()) => self.notice(Notice::Info {
                message: format!("Saved {name}'s log next to this computer's logs"),
            }),
            Err(e) => self.error(format!("Could not save {name}'s log: {e}")),
        }
    }

    /// The user put `id` on `side`: remember when, and tell every computer
    /// whose place changed (placing one can unplace another).
    fn place_peer(&mut self, id: &str, side: Option<Side>) {
        let before: Vec<(String, Option<Side>)> = self
            .cfg
            .peers
            .iter()
            .map(|p| (p.id.clone(), p.side))
            .collect();
        self.cfg.set_peer_side(id, side);
        let stamp = unix_ms();
        for (pid, old) in before {
            let now = match self.cfg.peer_mut(&pid) {
                Some(p) if p.side != old || pid == id => {
                    p.side_stamp = stamp;
                    p.side
                }
                _ => continue,
            };
            if let Some(l) = self.peer_link(&pid) {
                l.send(Control::Layout { side: now, stamp });
            }
        }
    }

    /// The other computer's view of where we sit relative to each other.
    fn on_layout(&mut self, pid: &str, side: Option<Side>, stamp: u64) {
        let Some(p) = self.cfg.peer(pid) else { return };
        let theirs = side.map(Side::opposite);
        let (mine, my_stamp) = (p.side, p.side_stamp);
        if theirs == mine {
            if stamp > my_stamp {
                if let Some(p) = self.cfg.peer_mut(pid) {
                    p.side_stamp = stamp;
                }
                self.save_config();
            }
            return;
        }
        // Newer wins. Same age (never arranged since syncing existed): a
        // placed computer beats an unplaced one, then the smaller id wins, so
        // both computers reach the same answer.
        let adopt = stamp > my_stamp
            || (stamp == my_stamp
                && match (theirs.is_some(), mine.is_some()) {
                    (true, false) => true,
                    (false, true) => false,
                    _ => self.id.device_id.as_str() > pid,
                });
        if adopt {
            self.cfg.set_peer_side(pid, theirs);
            if let Some(p) = self.cfg.peer_mut(pid) {
                p.side_stamp = stamp;
            }
            tracing::info!(
                "layout from {}: it sits {:?} of this computer",
                self.peer_name(pid),
                theirs
            );
            self.save_config();
            self.apply_hook_config();
            self.dirty = true;
        } else if let Some(l) = self.peer_link(pid) {
            l.send(Control::Layout {
                side: mine,
                stamp: my_stamp,
            });
        }
    }

    // ------------------------------------------------------------------
    // Switching
    // ------------------------------------------------------------------

    /// Computers in left-to-right order (this one included), connected only.
    fn computers(&self) -> Vec<String> {
        let mut v: Vec<(i32, String, String)> = vec![(0, String::new(), self.id.device_id.clone())];
        for p in &self.cfg.peers {
            if p.enabled && self.is_connected(&p.id) {
                v.push((side_rank(p.side), p.name.to_lowercase(), p.id.clone()));
            }
        }
        v.sort();
        v.into_iter().map(|(_, _, id)| id).collect()
    }

    fn resolve_target(&self, t: &Target) -> Option<String> {
        let list = self.computers();
        match t {
            Target::This => Some(self.id.device_id.clone()),
            Target::Next | Target::Previous => {
                if list.len() < 2 {
                    return None;
                }
                let i = list.iter().position(|id| *id == self.active).unwrap_or(0);
                let n = list.len();
                let j = if *t == Target::Next {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                };
                Some(list[j].clone())
            }
            Target::Peer(s) => {
                let s = s.trim();
                if s.eq_ignore_ascii_case("self")
                    || s.eq_ignore_ascii_case("this")
                    || s == self.me()
                {
                    return Some(self.id.device_id.clone());
                }
                self.cfg
                    .peers
                    .iter()
                    .find(|p| p.id == s || p.name.eq_ignore_ascii_case(s))
                    .or_else(|| {
                        self.cfg
                            .peers
                            .iter()
                            .find(|p| p.name.to_lowercase().contains(&s.to_lowercase()))
                    })
                    .map(|p| p.id.clone())
            }
        }
    }

    fn switch_target(&mut self, target: Target, reason: SwitchReason) {
        if self.cfg.general.paused {
            self.error("Baton is paused");
            return;
        }
        let Some(dest) = self.resolve_target(&target) else {
            self.error("No other computer is connected");
            return;
        };
        if dest == self.active {
            return;
        }
        if self.is_active() {
            self.start_switch(dest, Entry::Keep, reason);
            return;
        }
        let active = self.active.clone();
        match self.peer_link(&active) {
            Some(l) => {
                l.send(Control::ActivateRequest {
                    target: dest,
                    entry: Entry::Keep,
                    reason,
                });
            }
            None => {
                let me = self.id.device_id.clone();
                self.set_active(me);
                if dest != self.id.device_id {
                    self.start_switch(dest, Entry::Keep, reason);
                }
            }
        }
    }

    fn mouse_plan(&self, dest: &str) -> Option<(String, u8)> {
        if self.cfg.mouse.mode != MouseMode::EasySwitch {
            return None;
        }
        let m = self.managed_mouse()?;
        let ch = self.cfg.peer(dest)?.mouse_channel?;
        if ch == m.host.current || ch >= m.host.host_count {
            return None;
        }
        Some((m.unit_id.clone(), ch))
    }

    fn monitor_plan(&self, dest: &str, reason: SwitchReason) -> Option<u16> {
        let m = &self.cfg.monitor;
        if !m.enabled || (m.switch_on == MonitorSwitchOn::ShortcutsOnly && !reason.is_explicit()) {
            return None;
        }
        self.peer_input(dest)
    }

    fn start_switch(&mut self, dest: String, entry: Entry, reason: SwitchReason) {
        if dest == self.id.device_id || !self.is_active() {
            return;
        }
        if let Some(s) = &self.out_switch {
            if !s.accepted && s.sent_at.elapsed() < SWITCH_ACCEPT_TIMEOUT {
                return;
            }
        }
        let mouse_plan = self.mouse_plan(&dest);
        let monitor_plan = self.monitor_plan(&dest, reason);
        let Some(link) = self.peer_link(&dest).cloned() else {
            let n = self.peer_name(&dest);
            self.error(format!("{n} is not connected"));
            return;
        };
        let id = self.next_switch_id;
        self.next_switch_id += 1;
        link.send(Control::SwitchRequest {
            id,
            entry,
            reason,
            mouse_moving: mouse_plan.is_some(),
            monitor: monitor_plan.is_some(),
        });
        tracing::info!(
            "asking {} to take over ({reason:?}; mouse {}, monitor {:?})",
            self.peer_name(&dest),
            if mouse_plan.is_some() {
                "hops"
            } else {
                "stays"
            },
            monitor_plan
        );
        self.out_switch = Some(OutSwitch {
            id,
            dest,
            sent_at: Instant::now(),
            accepted: false,
            mouse_plan,
            monitor_plan,
            reason,
        });
        self.dirty = true;
    }

    fn on_switch_accepted(&mut self, from: &str, id: u64) {
        let Some(s) = self.out_switch.as_mut() else {
            return;
        };
        if s.id != id || s.dest != from || s.accepted {
            return;
        }
        s.accepted = true;
        s.sent_at = Instant::now();
        let dest = s.dest.clone();
        let mouse_plan = s.mouse_plan.clone();
        let monitor_plan = s.monitor_plan;
        let reason = s.reason;
        self.set_active(dest.clone());
        if let Some((unit, ch)) = mouse_plan {
            self.send_mouse(unit, ch);
        } else {
            self.out_switch = None;
        }
        if let Some(input) = monitor_plan {
            self.set_monitor(input, true);
        }
        self.push_clipboard(&dest);
        let os = self.cfg.peer(&dest).map(|p| p.os).unwrap_or_default();
        self.notice(Notice::Switched {
            to: self.peer_name(&dest),
            to_self: false,
            os,
        });
        tracing::info!("switched to {} ({reason:?})", self.peer_name(&dest));
    }

    fn on_switch_request(&mut self, from: &str, id: u64, entry: Entry, mouse_moving: bool) {
        let Some(link) = self.peer_link(from).cloned() else {
            return;
        };
        if self.cfg.general.paused {
            link.send(Control::SwitchReject {
                id,
                reason: "paused".into(),
            });
            return;
        }
        self.refresh_displays();
        let point = match entry {
            Entry::Edge { side, t } => Layout::new(self.displays.clone()).entry_point(side, t, 3.0),
            Entry::Center => Layout::new(self.displays.clone())
                .primary()
                .map(|d| d.rect.center()),
            Entry::Keep => None,
        };
        if let (true, Some(p)) = (self.opts.hardware, point) {
            platform::warp_cursor(p);
        }
        let me = self.id.device_id.clone();
        self.set_active(me);
        self.shared.request_disarm();
        link.send(Control::SwitchAccept { id });
        if mouse_moving {
            self.in_switch = Some(InSwitch {
                id,
                from: from.to_string(),
                deadline: Instant::now() + MOUSE_ARRIVAL_TIMEOUT,
            });
            self.last_scan = Instant::now() - Duration::from_secs(10);
        }
        self.notice(Notice::Switched {
            to: self.cfg.general.name.clone(),
            to_self: true,
            os: Os::current(),
        });
    }

    fn take_back(&mut self) {
        if self.is_active() {
            return;
        }
        let prev = self.active.clone();
        let ch = self.cfg.mouse.this_channel;
        if let Some(l) = self.peer_link(&prev) {
            l.send(Control::TakeOver { mouse_channel: ch });
        }
        let me = self.id.device_id.clone();
        self.set_active(me);
        self.out_switch = None;
        self.notice(Notice::Info {
            message: "Took control back".into(),
        });
    }

    // ------------------------------------------------------------------
    // Monitor
    // ------------------------------------------------------------------

    fn monitor_target(&mut self, target: Target) {
        let Some(dest) = self.resolve_target(&target) else {
            self.error("No other computer is connected");
            return;
        };
        let input = if dest == self.id.device_id {
            self.my_input()
        } else {
            self.peer_input(&dest)
        };
        match input {
            Some(i) => self.set_monitor(i, true),
            None => {
                let n = self.peer_name(&dest);
                self.error(format!(
                    "Monitor input for {n} is unknown — set it in Settings → Monitor"
                ));
            }
        }
    }

    fn set_monitor(&mut self, input: u16, ask_peers: bool) {
        if !self.opts.hardware {
            return;
        }
        let tx = self.task_tx.clone();
        let sel = self.cfg.monitor.monitor.clone();
        let delay = self.cfg.monitor.delay_ms;
        tokio::task::spawn_blocking(move || {
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay as u64));
            }
            // Re-selecting the current input makes some monitors blank or
            // re-sync, so only switch when it actually changes.
            if let Ok(cur) = platform::ddc_get_input(sel.as_deref()) {
                if cur == input {
                    tracing::info!("monitor already shows input 0x{input:02X}");
                    let _ = tx.send(Task::MonitorSet {
                        input,
                        result: Ok(()),
                        ask_peers: false,
                    });
                    return;
                }
            }
            tracing::info!("switching monitor to input 0x{input:02X}");
            let r = platform::ddc_set_input(sel.as_deref(), input).map_err(|e| e.to_string());
            let _ = tx.send(Task::MonitorSet {
                input,
                result: r,
                ask_peers,
            });
        });
    }

    fn spawn_monitor_read(&mut self, explicit: bool) {
        if !self.opts.hardware {
            return;
        }
        let tx = self.task_tx.clone();
        let sel = self.cfg.monitor.monitor.clone();
        tokio::task::spawn_blocking(move || {
            let r = platform::ddc_get_input(sel.as_deref())
                .map_err(|e| e.to_string())
                .map(|i| {
                    let name = platform::ddc_monitors().into_iter().next().map(|m| m.name);
                    (name, i)
                });
            let _ = tx.send(Task::MonitorRead {
                explicit,
                result: r,
            });
        });
    }

    // ------------------------------------------------------------------
    // Devices
    // ------------------------------------------------------------------

    /// Send the mouse to Easy-Switch `channel`; reports `Task::MouseSwitched`.
    fn send_mouse(&mut self, unit: String, channel: u8) {
        let known = self
            .mice
            .iter()
            .find(|d| d.unit_id == unit)
            .map(|d| d.candidate.clone());
        let tx = self.task_tx.clone();
        tokio::task::spawn_blocking(move || {
            // The mouse found by the last scan answers at once; probe every
            // device only if it does not.
            let quick =
                known.is_some_and(|c| baton_sys::hid::switch_device_at(&c, channel).is_ok());
            let r = if quick {
                Ok(unit)
            } else {
                baton_sys::hid::switch_device(Some(&unit), channel)
                    .map(|d| d.unit_id)
                    .map_err(|e| e.to_string())
            };
            let _ = tx.send(Task::MouseSwitched { result: r });
        });
    }

    /// Look for Logitech devices. `full` probes them all; `verify` asks only
    /// that one whether it is still connected, and probes all if not.
    fn spawn_mouse_scan(&mut self, full: bool, verify: Option<baton_sys::hid::Candidate>) {
        if !self.opts.hardware || self.scan_in_flight {
            return;
        }
        self.scan_in_flight = true;
        self.last_scan = Instant::now();
        let known = self.mouse_paths.clone();
        let tx = self.task_tx.clone();
        if full {
            self.last_full_scan = Instant::now();
        }
        // External keyboards/mice decide what this computer forwards; a
        // full HID enumeration is cheap but not free, so every few seconds.
        let check_external = !baton_sys::hid::EXTERNAL_INPUT_IS_CHEAP
            && self.last_external_check.elapsed() > Duration::from_secs(4);
        if check_external {
            self.last_external_check = Instant::now();
        }
        tokio::task::spawn_blocking(move || {
            // A HID backend panic must not leave `scan_in_flight` set forever.
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let paths: Vec<CString> = baton_sys::hid::scan()
                    .map(|c| c.into_iter().map(|c| c.path).collect())
                    .unwrap_or_default();
                let changed = paths != known;
                // `verify`: a mouse that stopped answering has left.
                let devices = (full
                    || changed
                    || verify.is_some_and(|c| baton_sys::hid::host_info_at(&c).is_none()))
                .then(baton_sys::hid::probe_all);
                let external = (check_external
                    || (!baton_sys::hid::EXTERNAL_INPUT_IS_CHEAP && (full || changed)))
                    .then(baton_sys::hid::external_input);
                (paths, devices, external)
            }));
            let (paths, devices, external) = res.unwrap_or_else(|_| {
                tracing::error!("device scan panicked");
                (known, None, None)
            });
            let _ = tx.send(Task::MiceScanned {
                paths,
                devices,
                external,
            });
        });
    }

    fn on_mice_scanned(&mut self, paths: Vec<CString>, devices: Option<Vec<LogiDevice>>) {
        self.scan_in_flight = false;
        self.mouse_paths = paths;
        let Some(mut devices) = devices else { return };
        // A mouse connected here reports this computer's channel. One that
        // reports another computer's channel is on its way there (Windows
        // can still reach it for a moment): not here.
        let mine = self.cfg.mouse.this_channel;
        let theirs: Vec<u8> = self
            .cfg
            .peers
            .iter()
            .filter_map(|p| p.mouse_channel)
            .collect();
        let managed = self.cfg.mouse.device.clone();
        devices.retain(|d| {
            // Channel numbers are the managed mouse's; other devices may be
            // paired on other channels.
            managed.as_ref().is_some_and(|u| *u != d.unit_id)
                || mine == Some(d.host.current)
                || !theirs.contains(&d.host.current)
        });
        let had = self.managed_mouse().map(|m| m.unit_id.clone());
        self.mice = devices;
        if !self.mice.is_empty() && !self.hidpp_seen {
            self.hidpp_seen = true;
            self.apply_hook_config();
        }
        let has = self
            .managed_mouse()
            .map(|m| (m.unit_id.clone(), m.host.current));
        self.dirty = true;
        if let Some((_, ch)) = &has {
            if self.cfg.mouse.this_channel != Some(*ch) {
                self.cfg.mouse.this_channel = Some(*ch);
                self.save_config();
            }
        }
        if has.is_some() != had.is_some() {
            // What this computer forwards depends on whether the mouse is
            // here: once it has hopped away, the laptop's own trackpad
            // stays local again.
            tracing::info!(
                "Easy-Switch mouse {}",
                if has.is_some() {
                    "connected here"
                } else {
                    "left this computer"
                }
            );
            self.apply_hook_config();
        }
        let arrived = has.is_some() && had.is_none();
        if !arrived {
            return;
        }
        if let Some(s) = self.in_switch.take() {
            if let Some(l) = self.peer_link(&s.from) {
                l.send(Control::SwitchArrived { id: s.id });
            }
            return;
        }
        if !self.is_active()
            && self.cfg.mouse.follow_manual_switch
            && self.cfg.mouse.mode != MouseMode::Off
        {
            let active = self.active.clone();
            let me = self.id.device_id.clone();
            if let Some(l) = self.peer_link(&active) {
                tracing::info!(
                    "mouse switched here manually; asking {} to hand over",
                    self.peer_name(&active)
                );
                l.send(Control::ActivateRequest {
                    target: me,
                    entry: Entry::Keep,
                    reason: SwitchReason::Device,
                });
            }
        }
    }

    // ------------------------------------------------------------------
    // Clipboard
    // ------------------------------------------------------------------

    fn push_clipboard(&mut self, target: &str) {
        if !self.opts.hardware || !self.cfg.clipboard.enabled {
            return;
        }
        let count = baton_sys::clipboard::change_count();
        if count == self.clip_sent_count {
            return;
        }
        let images = self.cfg.clipboard.images;
        let max = self.cfg.clipboard.max_mb as usize * 1024 * 1024;
        let tx = self.task_tx.clone();
        let target = target.to_string();
        tokio::task::spawn_blocking(move || {
            let item = baton_sys::clipboard::read(images, max)
                .ok()
                .filter(|i| !i.is_empty());
            let _ = tx.send(Task::ClipboardRead {
                target,
                count,
                item,
            });
        });
    }

    // ------------------------------------------------------------------
    // Hook events
    // ------------------------------------------------------------------

    fn on_hook(&mut self, e: HookEvent) {
        match e {
            HookEvent::Input(input) => {
                if self.is_active() {
                    return;
                }
                let active = self.active.clone();
                let remap = self
                    .cfg
                    .peer(&active)
                    .map(|p| p.key_remap.clone())
                    .unwrap_or_default();
                let mut held = None;
                let input = match input {
                    Input::Key { key, down } => {
                        let before = self.forwarded_mods.mods();
                        self.forwarded_mods.update(key, down);
                        let now = self.forwarded_mods.mods();
                        if now != before {
                            held = Some(now);
                        }
                        Input::Key {
                            key: remap.apply(key),
                            down,
                        }
                    }
                    other => other,
                };
                if let Some(l) = self.peer_link(&active) {
                    l.send_input(input);
                    if let Some(m) = held {
                        l.send_input(Input::HeldMods(m));
                    }
                    self.last_input_sent = Instant::now();
                }
            }
            HookEvent::Edge(c) => {
                if !self.is_active() || self.cfg.general.paused {
                    return;
                }
                if let Some(dest) = self.connected_peer_on(c.side) {
                    self.start_switch(
                        dest,
                        Entry::Edge {
                            side: c.side.opposite(),
                            t: c.t,
                        },
                        SwitchReason::Edge,
                    );
                }
            }
            HookEvent::Hotkey(h) => self.on_hotkey(h),
            HookEvent::Stopped(reason) => {
                tracing::warn!("input hook stopped: {reason}");
                self.hook = None;
                self.dirty = true;
            }
        }
    }

    fn on_hotkey(&mut self, h: Hotkey) {
        let Some(binding) = self
            .cfg
            .hotkeys
            .iter()
            .find(|b| b.parsed() == Some(h))
            .cloned()
        else {
            return;
        };
        if !self.is_active() {
            // The shortcut's modifiers already reached the other computer;
            // release them there before anything else happens.
            if let Some(l) = self.peer_link(&self.active.clone()) {
                l.send_input(Input::ReleaseAll);
            }
        }
        match binding.action {
            HotkeyAction::SwitchNext => self.switch_target(Target::Next, SwitchReason::Shortcut),
            HotkeyAction::SwitchPrevious => {
                self.switch_target(Target::Previous, SwitchReason::Shortcut)
            }
            HotkeyAction::SwitchTo { peer } => {
                let t = if peer == "self" {
                    Target::This
                } else {
                    Target::Peer(peer)
                };
                self.switch_target(t, SwitchReason::Shortcut)
            }
            HotkeyAction::MonitorNext => self.monitor_target(Target::Next),
            HotkeyAction::ToggleLock => self.set_locked(!self.cfg.switching.locked),
            HotkeyAction::TogglePause => self.set_paused(!self.cfg.general.paused),
            HotkeyAction::TakeBack => self.take_back(),
        }
        self.dirty = true;
    }

    // ------------------------------------------------------------------
    // Network
    // ------------------------------------------------------------------

    fn dial_missing(&mut self) {
        let now = Instant::now();
        let peers: Vec<PeerCfg> = self
            .cfg
            .peers
            .iter()
            .filter(|p| p.enabled)
            .cloned()
            .collect();
        for p in peers {
            if self.is_connected(&p.id) || self.dialing.contains(&p.id) {
                continue;
            }
            if let Some((at, _)) = self.next_dial.get(&p.id) {
                if now < *at {
                    continue;
                }
            }
            let mut addrs: Vec<SocketAddr> = self
                .discovered
                .get(&p.id)
                .map(|f| f.addrs.clone())
                .unwrap_or_default();
            for a in &p.addresses {
                if let Ok(sa) = a.parse::<SocketAddr>() {
                    if !addrs.contains(&sa) {
                        addrs.push(sa);
                    }
                }
            }
            if addrs.is_empty() {
                continue;
            }
            self.dialing.insert(p.id.clone());
            let net = self.net.clone();
            let tx = self.task_tx.clone();
            let pid = p.id.clone();
            tokio::spawn(async move {
                let mut last = String::from("unreachable");
                for a in addrs {
                    match net.connect(a).await {
                        Ok(link) => {
                            let _ = tx.send(Task::Dialed {
                                peer: Some(pid),
                                pairing: None,
                                result: Ok(link),
                            });
                            return;
                        }
                        Err(e) => last = e.to_string(),
                    }
                }
                let _ = tx.send(Task::Dialed {
                    peer: Some(pid),
                    pairing: None,
                    result: Err(last),
                });
            });
        }
    }

    fn on_discovery(&mut self, d: DiscoveryEvent) {
        match d {
            DiscoveryEvent::Found(f) => {
                let id = f.device_id.clone();
                let paired = self.cfg.peer(&id).is_some();
                self.discovered.insert(id.clone(), f);
                if paired && !self.is_connected(&id) {
                    self.next_dial.remove(&id);
                    self.dial_missing();
                }
            }
            DiscoveryEvent::Lost(id) => {
                self.discovered.remove(&id);
            }
        }
        self.dirty = true;
    }

    /// A new connection (inbound, or outbound from `dial_missing`/pairing).
    fn on_new_link(&mut self, link: Link, pairing_hint: Option<String>) {
        let peer = self
            .cfg
            .peers
            .iter()
            .find(|p| p.fingerprint == link.fingerprint)
            .map(|p| p.id.clone());
        let outbound = link.outbound;
        let remote = link.remote;
        let fp = link.fingerprint.clone();
        let handle = baton_net::spawn_link(link, self.ev_tx.clone(), Some(self.inject_tx.clone()));
        let lid = handle.id;
        match peer {
            Some(pid) => {
                // Keep a single connection per peer. When the same computer
                // dials again it has lost the old link (restart, network
                // change), so the new one wins. When both dialed at once, the
                // link dialed by the smaller device id wins on both sides.
                if let Some(&old) = self.peer_links.get(&pid) {
                    let old_alive = self.links.get(&old).is_some_and(|l| !l.handle.is_closed());
                    if old_alive {
                        let preferred_outbound = self.id.device_id.as_str() < pid.as_str();
                        let old_out = self
                            .links
                            .get(&old)
                            .map(|l| l.handle.outbound)
                            .unwrap_or(false);
                        let keep_new = outbound == old_out || outbound == preferred_outbound;
                        if !keep_new {
                            tracing::info!(
                                "keeping the existing link to {}; closing the duplicate",
                                self.peer_name(&pid)
                            );
                            handle.close("duplicate connection");
                            return;
                        }
                        tracing::info!(
                            "replacing the link to {} with a newer one",
                            self.peer_name(&pid)
                        );
                        if let Some(o) = self.links.remove(&old) {
                            o.handle.close("replaced");
                        }
                    }
                }
                self.links.insert(
                    lid,
                    LinkState {
                        handle: handle.clone(),
                        role: Role::Peer(pid.clone()),
                        since: Instant::now(),
                    },
                );
                self.peer_links.insert(pid.clone(), lid);
                self.last_status.remove(&pid);
                self.next_dial.remove(&pid);
                handle.send(Control::Hello(self.hello()));
                handle.send(Control::Shared(self.cfg.shared()));
                if let Some(p) = self.cfg.peer(&pid) {
                    handle.send(Control::Layout {
                        side: p.side,
                        stamp: p.side_stamp,
                    });
                }
                if let Some(p) = self.cfg.peer_mut(&pid) {
                    let a = remote.to_string();
                    if p.addresses.first() != Some(&a) {
                        p.addresses.retain(|x| *x != a);
                        p.addresses.insert(0, a);
                        p.addresses.truncate(3);
                        self.save_config();
                    }
                }
                self.apply_hook_config();
                tracing::info!(
                    "connected to {} ({}, {})",
                    self.peer_name(&pid),
                    remote,
                    if outbound {
                        "this computer dialed"
                    } else {
                        "it dialed"
                    }
                );
            }
            None => {
                if outbound && pairing_hint.is_some() {
                    self.links.insert(
                        lid,
                        LinkState {
                            handle: handle.clone(),
                            role: Role::Pairing,
                            since: Instant::now(),
                        },
                    );
                    let code = protocol::pairing_code(&self.id.fingerprint, &fp);
                    handle.send(Control::PairRequest {
                        device_id: self.id.device_id.clone(),
                        name: self.cfg.general.name.clone(),
                        os: Os::current(),
                    });
                    let hint = pairing_hint.unwrap_or_default();
                    let found = self
                        .discovered
                        .values()
                        .find(|f| f.device_id == hint || f.addrs.contains(&remote))
                        .cloned();
                    self.pairing = Some(Pairing {
                        link: lid,
                        incoming: false,
                        peer_id: found
                            .as_ref()
                            .map(|f| f.device_id.clone())
                            .unwrap_or_default(),
                        peer_name: found
                            .as_ref()
                            .map(|f| f.name.clone())
                            .unwrap_or_else(|| remote.ip().to_string()),
                        peer_os: found.map(|f| f.os).unwrap_or_default(),
                        fingerprint: fp,
                        remote,
                        code,
                        local_ok: false,
                        remote_ok: false,
                        started: Instant::now(),
                        status: "Check that the other computer shows the same code".into(),
                    });
                } else if outbound {
                    handle.close("unexpected certificate");
                    self.error("A paired computer presented a different identity; pair it again");
                } else {
                    self.links.insert(
                        lid,
                        LinkState {
                            handle,
                            role: Role::Pending,
                            since: Instant::now(),
                        },
                    );
                }
            }
        }
        self.dirty = true;
    }

    fn hello(&self) -> Hello {
        Hello {
            protocol: PROTOCOL_VERSION,
            device_id: self.id.device_id.clone(),
            name: self.cfg.general.name.clone(),
            os: Os::current(),
            app_version: baton_core::APP_VERSION.into(),
        }
    }

    fn on_link_event(&mut self, lid: u64, ev: LinkEvent) {
        let Some(role) = self.links.get(&lid).map(|l| l.role.clone()) else {
            return;
        };
        match ev {
            LinkEvent::Closed(reason) => self.on_link_closed(lid, role, reason),
            LinkEvent::Control(msg) => match role {
                Role::Pending => {
                    if let Control::PairRequest {
                        device_id,
                        name,
                        os,
                    } = msg
                    {
                        self.on_pair_request(lid, device_id, name, os);
                    }
                }
                Role::Pairing => {
                    if let Control::PairResponse {
                        accepted,
                        device_id,
                        name,
                        os,
                    } = msg
                    {
                        self.on_pair_response(lid, accepted, device_id, name, os);
                    }
                }
                Role::Peer(pid) => self.on_peer_control(&pid, msg),
            },
            LinkEvent::Clipboard(item) => {
                if matches!(role, Role::Peer(_)) && self.cfg.clipboard.enabled && self.opts.hardware
                {
                    self.clip_digest = Some(item.digest());
                    let tx = self.task_tx.clone();
                    tokio::task::spawn_blocking(move || {
                        if let Err(e) = baton_sys::clipboard::write(&item) {
                            tracing::warn!("clipboard write failed: {e}");
                        }
                        let _ = tx.send(Task::ClipboardWritten {
                            count: baton_sys::clipboard::change_count(),
                        });
                    });
                }
            }
            LinkEvent::Input(_) => {}
        }
        self.dirty = true;
    }

    fn on_link_closed(&mut self, lid: u64, role: Role, reason: String) {
        self.links.remove(&lid);
        if let Role::Peer(pid) = role {
            if self.peer_links.get(&pid) == Some(&lid) {
                self.peer_links.remove(&pid);
                self.last_status.remove(&pid);
                self.shared.set_remote_mods(baton_core::keys::Mods::NONE);
                tracing::info!("disconnected from {}: {reason}", self.peer_name(&pid));
                if self.active == pid {
                    let me = self.id.device_id.clone();
                    self.set_active(me);
                    let n = self.peer_name(&pid);
                    self.notice(Notice::Error {
                        message: format!("Lost connection to {n}; control is back here"),
                    });
                }
                if self.out_switch.as_ref().is_some_and(|s| s.dest == pid) {
                    self.out_switch = None;
                }
                if self.in_switch.as_ref().is_some_and(|s| s.from == pid) {
                    self.in_switch = None;
                }
                self.apply_hook_config();
            }
        }
        if self.pairing.as_ref().is_some_and(|p| p.link == lid) {
            self.pairing = None;
            self.error("Pairing connection closed");
        }
    }

    fn on_peer_control(&mut self, pid: &str, msg: Control) {
        match msg {
            Control::Hello(h) => {
                if h.protocol != PROTOCOL_VERSION {
                    self.error(format!(
                        "{} runs an incompatible Baton version ({})",
                        h.name, h.app_version
                    ));
                }
                if let Some(p) = self.cfg.peer_mut(pid) {
                    if p.name != h.name || p.os != h.os {
                        p.name = h.name.clone();
                        p.os = h.os;
                        self.save_config();
                    }
                }
                self.runtime.entry(pid.to_string()).or_default().hello = Some(h);
            }
            Control::Status(st) => self.on_peer_status(pid, st),
            Control::SwitchRequest {
                id,
                entry,
                reason: _,
                mouse_moving,
                monitor: _,
            } => self.on_switch_request(pid, id, entry, mouse_moving),
            Control::SwitchAccept { id } => self.on_switch_accepted(pid, id),
            Control::SwitchReject { id, reason } => {
                if self.out_switch.as_ref().is_some_and(|s| s.id == id) {
                    self.out_switch = None;
                    let n = self.peer_name(pid);
                    self.error(format!("{n} declined the switch: {reason}"));
                }
            }
            Control::SwitchArrived { id } => {
                if self.out_switch.as_ref().is_some_and(|s| s.id == id) {
                    self.out_switch = None;
                }
            }
            Control::ActivateRequest {
                target,
                entry,
                reason,
            } => {
                if self.is_active() && target != self.id.device_id {
                    self.start_switch(target, entry, reason);
                }
            }
            Control::MonitorSet { input } => self.set_monitor(input, false),
            // From Baton 0.1.1, sent only when arranged by hand: it's fresh.
            Control::SideSync { side } => self.on_layout(pid, side, unix_ms()),
            Control::Layout { side, stamp } => self.on_layout(pid, side, stamp),
            Control::Ping { nonce } => {
                if let Some(l) = self.peer_link(pid) {
                    l.send(Control::Pong { nonce });
                }
            }
            Control::LogRequest { id } => self.send_logs(pid, id),
            Control::LogReply { id, text } => self.on_log_reply(pid, id, text),
            Control::Activity => {
                if !self.is_active() && self.cfg.general.keep_awake && self.opts.hardware {
                    platform::declare_user_activity();
                }
            }
            Control::Shared(theirs) => {
                let mine = self.cfg.shared();
                if theirs.same_values(&mine) {
                    return;
                }
                let next = if theirs.stamp > mine.stamp {
                    theirs
                } else if theirs.stamp < mine.stamp {
                    if let Some(l) = self.peer_link(pid) {
                        l.send(Control::Shared(mine));
                    }
                    return;
                } else {
                    // Same age (e.g. both edited before syncing existed):
                    // merge towards "off", the same way on both computers.
                    baton_core::config::SharedSettings {
                        stamp: mine.stamp,
                        monitor_enabled: mine.monitor_enabled && theirs.monitor_enabled,
                        monitor_switch_on: if mine.monitor_switch_on
                            == MonitorSwitchOn::ShortcutsOnly
                            || theirs.monitor_switch_on == MonitorSwitchOn::ShortcutsOnly
                        {
                            MonitorSwitchOn::ShortcutsOnly
                        } else {
                            MonitorSwitchOn::Always
                        },
                        clipboard_enabled: mine.clipboard_enabled && theirs.clipboard_enabled,
                        clipboard_images: mine.clipboard_images && theirs.clipboard_images,
                    }
                };
                tracing::info!(
                    "monitor/clipboard settings synced with {}",
                    self.peer_name(pid)
                );
                self.cfg.apply_shared(&next);
                self.save_config();
                self.apply_hook_config();
            }
            Control::TakeOver { mouse_channel } => {
                let pid = pid.to_string();
                self.set_active(pid);
                if let (Some(ch), Some(m)) = (mouse_channel, self.managed_mouse()) {
                    if self.opts.hardware && ch != m.host.current {
                        let unit = m.unit_id.clone();
                        self.send_mouse(unit, ch);
                    }
                }
            }
            Control::Pong { .. }
            | Control::Bye
            | Control::PairRequest { .. }
            | Control::PairResponse { .. } => {}
        }
    }

    fn on_peer_status(&mut self, pid: &str, st: Status) {
        // Two computers cannot share a monitor input. An input this computer
        // only auto-detected (the monitor may have answered for the other
        // computer) yields to the peer's; Detect or the settings fix it.
        if self.cfg.monitor.input.is_none()
            && self.monitor.detected.is_some()
            && self.monitor.detected == st.monitor_input
        {
            tracing::info!(
                "auto-detected monitor input matches {}'s; discarding it",
                self.peer_name(pid)
            );
            self.monitor.detected = None;
            self.dirty = true;
        }
        let managed = self.cfg.mouse.device.clone();
        let channel = st
            .mice
            .iter()
            .find(|m| managed.as_ref().is_none_or(|u| &m.unit_id == u))
            .map(|m| m.channel);
        if let Some(ch) = channel {
            if let Some(p) = self.cfg.peer_mut(pid) {
                if p.mouse_channel != Some(ch) {
                    p.mouse_channel = Some(ch);
                    self.save_config();
                }
            }
        }
        let peer_active = st.active;
        let peer_has_mouse = !st.mice.is_empty();
        let peer_age = st.input_age_ms;
        self.runtime.entry(pid.to_string()).or_default().status = st;
        if peer_active && self.is_active() {
            // Both believe they are in use (fresh pairing, reconnect): the one
            // holding the Logitech mouse wins, then the one the user touched
            // last, then the smaller device id.
            let we_have_mouse = self.managed_mouse().is_some();
            let my_age = self.input_age_ms();
            let peer_wins = match (peer_has_mouse, we_have_mouse) {
                (true, false) => true,
                (false, true) => false,
                _ if peer_age + 2000 < my_age => true,
                _ if my_age + 2000 < peer_age => false,
                _ => pid < self.id.device_id.as_str(),
            };
            if peer_wins {
                self.set_active(pid.to_string());
            }
        } else if peer_active && !self.is_active() && self.active != pid {
            self.set_active(pid.to_string());
        } else if !peer_active && self.active == pid {
            let me = self.id.device_id.clone();
            self.set_active(me);
        }
        self.dirty = true;
    }

    // ------------------------------------------------------------------
    // Pairing
    // ------------------------------------------------------------------

    fn start_pairing(&mut self, address: String) {
        if self.pairing.is_some() {
            self.error("A pairing is already in progress");
            return;
        }
        let found = self
            .discovered
            .values()
            .find(|f| f.device_id == address || f.name.eq_ignore_ascii_case(&address))
            .cloned();
        if let Some(f) = &found {
            if self.cfg.peer(&f.device_id).is_some() {
                self.error(format!("{} is already paired", f.name));
                return;
            }
        }
        let net = self.net.clone();
        let tx = self.task_tx.clone();
        let port = self.cfg.network.port;
        let hint = found
            .as_ref()
            .map(|f| f.device_id.clone())
            .unwrap_or_else(|| address.clone());
        tokio::spawn(async move {
            let addrs = match found {
                Some(f) => f.addrs,
                None => baton_net::resolve(&address, port).await,
            };
            let mut last = format!("cannot resolve {address}");
            for a in addrs {
                match net.connect(a).await {
                    Ok(link) => {
                        let _ = tx.send(Task::Dialed {
                            peer: None,
                            pairing: Some(hint),
                            result: Ok(link),
                        });
                        return;
                    }
                    Err(e) => last = format!("{a}: {e}"),
                }
            }
            let _ = tx.send(Task::Dialed {
                peer: None,
                pairing: Some(hint),
                result: Err(last),
            });
        });
    }

    fn on_pair_request(&mut self, lid: u64, device_id: String, name: String, os: Os) {
        let Some(link) = self.links.get(&lid).map(|l| l.handle.clone()) else {
            return;
        };
        if self.pairing.is_some() || device_id.len() != 32 {
            link.send(Control::PairResponse {
                accepted: false,
                device_id: self.id.device_id.clone(),
                name: self.cfg.general.name.clone(),
                os: Os::current(),
            });
            link.close("busy");
            return;
        }
        if let Some(l) = self.links.get_mut(&lid) {
            l.role = Role::Pairing;
        }
        let code = protocol::pairing_code(&self.id.fingerprint, &link.fingerprint);
        self.notice(Notice::PairingRequest {
            name: name.clone(),
            code: code.clone(),
        });
        self.pairing = Some(Pairing {
            link: lid,
            incoming: true,
            peer_id: device_id,
            peer_name: name,
            peer_os: os,
            fingerprint: link.fingerprint.clone(),
            remote: link.remote,
            code,
            local_ok: false,
            remote_ok: false,
            started: Instant::now(),
            status: "Confirm only if the other computer shows the same code".into(),
        });
    }

    fn pair_respond(&mut self, accept: bool) {
        let Some(p) = self.pairing.as_mut() else {
            return;
        };
        let Some(link) = self.links.get(&p.link).map(|l| l.handle.clone()) else {
            self.pairing = None;
            return;
        };
        link.send(Control::PairResponse {
            accepted: accept,
            device_id: self.id.device_id.clone(),
            name: self.cfg.general.name.clone(),
            os: Os::current(),
        });
        if !accept {
            link.close("declined");
            self.pairing = None;
            return;
        }
        p.local_ok = true;
        p.status = "Waiting for the other computer to confirm".into();
        self.maybe_finish_pairing();
    }

    fn on_pair_response(
        &mut self,
        lid: u64,
        accepted: bool,
        device_id: String,
        name: String,
        os: Os,
    ) {
        let Some(p) = self.pairing.as_mut().filter(|p| p.link == lid) else {
            return;
        };
        if !accepted {
            let n = p.peer_name.clone();
            if let Some(l) = self.links.get(&lid) {
                l.handle.close("declined");
            }
            self.pairing = None;
            self.error(format!("{n} declined pairing"));
            return;
        }
        if !p.incoming {
            p.peer_id = device_id;
            p.peer_name = name;
            p.peer_os = os;
        }
        p.remote_ok = true;
        p.status = "The other computer confirmed".into();
        self.maybe_finish_pairing();
    }

    fn maybe_finish_pairing(&mut self) {
        let done = self
            .pairing
            .as_ref()
            .is_some_and(|p| p.local_ok && p.remote_ok && p.peer_id.len() == 32);
        if !done {
            self.dirty = true;
            return;
        }
        let Some(p) = self.pairing.take() else { return };
        self.cfg
            .peers
            .retain(|x| x.id != p.peer_id && x.fingerprint != p.fingerprint);
        let side = if p.incoming {
            None
        } else {
            [Side::Right, Side::Left, Side::Top, Side::Bottom]
                .into_iter()
                .find(|s| self.cfg.peer_on_side(*s).is_none())
        };
        self.cfg.peers.push(PeerCfg {
            id: p.peer_id.clone(),
            name: p.peer_name.clone(),
            os: p.peer_os,
            fingerprint: p.fingerprint.clone(),
            addresses: vec![p.remote.to_string()],
            side,
            side_stamp: if side.is_some() { unix_ms() } else { 0 },
            key_remap: if p.peer_os != Os::current() && Os::current() == Os::Macos {
                baton_core::keys::KeyRemap::swap_super_ctrl()
            } else {
                Default::default()
            },
            ..Default::default()
        });
        self.save_config();
        if let Some(l) = self.links.get_mut(&p.link) {
            l.role = Role::Peer(p.peer_id.clone());
            let h = l.handle.clone();
            self.peer_links.insert(p.peer_id.clone(), p.link);
            h.send(Control::Hello(self.hello()));
            h.send(Control::Shared(self.cfg.shared()));
            if side.is_some() {
                let stamp = self.cfg.peer(&p.peer_id).map(|x| x.side_stamp).unwrap_or(0);
                h.send(Control::Layout { side, stamp });
            }
        }
        self.apply_hook_config();
        self.notice(Notice::Paired {
            name: p.peer_name.clone(),
        });
        tracing::info!("paired with {}", p.peer_name);
        self.dirty = true;
    }

    fn cancel_pairing(&mut self, why: &str) {
        if let Some(p) = self.pairing.take() {
            if let Some(l) = self.links.remove(&p.link) {
                l.handle.close("cancelled");
            }
            self.notice(Notice::Info {
                message: why.into(),
            });
        }
    }

    fn unpair(&mut self, id: &str) {
        if let Some(lid) = self.peer_links.remove(id) {
            if let Some(l) = self.links.remove(&lid) {
                l.handle.send(Control::Bye);
                l.handle.close("unpaired");
            }
        }
        if self.active == id {
            let me = self.id.device_id.clone();
            self.set_active(me);
        }
        self.cfg.peers.retain(|p| p.id != id);
        self.runtime.remove(id);
        self.save_config();
        self.apply_hook_config();
    }

    // ------------------------------------------------------------------
    // Async task results
    // ------------------------------------------------------------------

    fn on_task(&mut self, t: Task) {
        match t {
            Task::Dialed {
                peer,
                pairing,
                result,
            } => {
                if let Some(pid) = &peer {
                    self.dialing.remove(pid);
                }
                match result {
                    Ok(link) => {
                        if let Some(pid) = &peer {
                            let expected = self.cfg.peer(pid).map(|p| p.fingerprint.clone());
                            if expected.as_deref() != Some(link.fingerprint.as_str()) {
                                link.conn.close(3u32.into(), b"identity mismatch");
                                let n = self.peer_name(pid);
                                self.error(format!(
                                    "{n} presented a different identity; pair it again"
                                ));
                                return;
                            }
                        }
                        self.on_new_link(link, pairing);
                    }
                    Err(e) => {
                        if let Some(pid) = peer {
                            let n = self.next_dial.get(&pid).map(|(_, n)| *n + 1).unwrap_or(1);
                            if n == 1 || n % 20 == 0 {
                                tracing::info!("cannot reach {}: {e}", self.peer_name(&pid));
                            }
                            let wait = Duration::from_secs((1u64 << n.min(4)).min(15));
                            self.next_dial.insert(pid, (Instant::now() + wait, n));
                        } else if pairing.is_some() {
                            self.error(format!("Cannot reach that computer ({e})"));
                        }
                    }
                }
            }
            Task::MiceScanned {
                paths,
                devices,
                external,
            } => {
                if let Some(ext) = external {
                    self.set_external_input(ext);
                }
                self.on_mice_scanned(paths, devices)
            }
            Task::MouseSwitched { result } => match result {
                Ok(unit) => {
                    let name = self
                        .mice
                        .iter()
                        .find(|d| d.unit_id == unit)
                        .map_or_else(|| "The mouse".to_string(), |d| d.name.clone());
                    tracing::info!("{name} sent to the other computer");
                    if baton_sys::hid::LISTS_ABSENT_DEVICES {
                        // Windows keeps listing it, so no scan would notice
                        // it leaving; and while it disconnects it can still
                        // send a little input, which must not read as it
                        // arriving.
                        self.mice.retain(|d| d.unit_id != unit);
                        self.arrival_probe_at = Instant::now() + Duration::from_secs(4);
                        self.dirty = true;
                        self.apply_hook_config();
                    }
                }
                Err(e) => {
                    self.out_switch = None;
                    self.error(format!("Could not move the mouse: {e}"));
                }
            },
            Task::MonitorRead { explicit, result } => match result {
                Ok((name, input)) => {
                    self.monitor.available = true;
                    self.monitor.name = name;
                    self.monitor.current = Some(input);
                    self.monitor.error = None;
                    if self.is_active() || explicit {
                        self.monitor.detected = Some(input);
                    }
                    if explicit {
                        self.cfg.monitor.input = Some(input);
                        self.save_config();
                        self.notice(Notice::Info {
                            message: format!("This computer uses {}", InputSource(input).name()),
                        });
                    }
                }
                Err(e) => {
                    self.monitor.error = Some(e.clone());
                    if explicit {
                        self.error(format!("Could not read the monitor: {e}"));
                    }
                }
            },
            Task::MonitorSet {
                input,
                result,
                ask_peers,
            } => match result {
                Ok(()) => {
                    self.monitor.current = Some(input);
                    self.monitor.available = true;
                }
                Err(e) => {
                    if ask_peers && !self.peer_links.is_empty() {
                        for pid in self.peer_links.keys().cloned().collect::<Vec<_>>() {
                            if let Some(l) = self.peer_link(&pid) {
                                l.send(Control::MonitorSet { input });
                            }
                        }
                    } else {
                        self.error(format!("Could not switch the monitor: {e}"));
                    }
                }
            },
            Task::ClipboardRead {
                target,
                count,
                item,
            } => {
                self.clip_sent_count = count;
                if let Some(item) = item {
                    if Some(item.digest()) != self.clip_digest {
                        if let Some(l) = self.peer_link(&target).cloned() {
                            self.clip_digest = Some(item.digest());
                            l.send_clipboard(item);
                        }
                    }
                }
            }
            Task::ClipboardWritten { count } => self.clip_sent_count = count,
        }
        self.dirty = true;
    }

    // ------------------------------------------------------------------
    // Timers
    // ------------------------------------------------------------------

    fn on_fast_tick(&mut self) {
        if self.is_active() || !self.cfg.network.low_latency {
            return;
        }
        let (fk, fm) = self.shared.forwarding();
        if !(fk || fm) || self.last_input_sent.elapsed() < Duration::from_millis(35) {
            return;
        }
        if let Some(l) = self.peer_link(&self.active.clone()) {
            l.send_input(Input::KeepAlive);
            self.last_input_sent = Instant::now();
        }
    }

    fn set_external_input(&mut self, seen: baton_sys::hid::ExternalInput) {
        // A Bluetooth keyboard that dozes off disconnects until its next key
        // press; keep counting it for a while so the keys that wake it up
        // still go to the computer in use.
        const GRACE: Duration = Duration::from_secs(30 * 60);
        let now = Instant::now();
        if seen.keyboard {
            self.external_seen.0 = Some(now);
        }
        if seen.pointer {
            self.external_seen.1 = Some(now);
        }
        let recent = |t: Option<Instant>| t.is_some_and(|t| now.duration_since(t) < GRACE);
        let ext = baton_sys::hid::ExternalInput {
            keyboard: recent(self.external_seen.0),
            pointer: recent(self.external_seen.1),
        };
        if ext != self.external_input {
            tracing::info!(
                "external input devices in use: keyboard={} pointer={}",
                ext.keyboard,
                ext.pointer
            );
            self.external_input = ext;
            self.apply_hook_config();
        }
    }

    fn on_tick(&mut self) {
        let now = Instant::now();
        if baton_sys::hid::EXTERNAL_INPUT_IS_CHEAP && self.opts.hardware {
            self.set_external_input(baton_sys::hid::external_input());
            let moving = baton_sys::hid::external_pointer_active_within(60_000);
            if moving != self.pointer_moving {
                self.pointer_moving = moving;
                self.apply_hook_config();
            }
        }
        // Switch timeouts.
        if let Some(s) = &self.out_switch {
            if !s.accepted && s.sent_at.elapsed() > SWITCH_ACCEPT_TIMEOUT {
                let n = self.peer_name(&s.dest.clone());
                self.out_switch = None;
                self.error(format!("{n} did not answer"));
            } else if s.accepted && s.sent_at.elapsed() > MOUSE_ARRIVAL_TIMEOUT {
                self.out_switch = None;
            }
        }
        if self.in_switch.as_ref().is_some_and(|s| now > s.deadline) {
            self.in_switch = None;
            let ch = self
                .cfg
                .mouse
                .this_channel
                .map(|c| (c + 1).to_string())
                .unwrap_or_else(|| "?".into());
            self.error(format!(
                "The mouse did not arrive. Is it paired with this computer on channel {ch}?"
            ));
        }
        // Pairing / pending links.
        if self
            .pairing
            .as_ref()
            .is_some_and(|p| p.started.elapsed() > PAIRING_TIMEOUT)
        {
            self.cancel_pairing("Pairing timed out");
        }
        let stale: Vec<u64> = self
            .links
            .iter()
            .filter(|(_, l)| l.role == Role::Pending && l.since.elapsed() > PENDING_LINK_TIMEOUT)
            .map(|(id, _)| *id)
            .collect();
        for id in stale {
            if let Some(l) = self.links.remove(&id) {
                l.handle.close("not paired");
            }
        }
        // Device scans: fast while waiting for the mouse, every second otherwise.
        let scan_every = if self.in_switch.is_some() {
            Duration::from_millis(150)
        } else {
            Duration::from_secs(1)
        };
        if self.last_scan.elapsed() >= scan_every && !self.scan_in_flight && self.opts.hardware {
            let mut full = self.last_full_scan.elapsed() > Duration::from_secs(300);
            let mut verify = None;
            if baton_sys::hid::LISTS_ABSENT_DEVICES {
                match self.managed_mouse().map(|m| m.candidate.clone()) {
                    // Waiting for the mouse, or a Logitech mouse moved
                    // here: look for it.
                    None => {
                        if self.in_switch.is_some() {
                            full = true;
                        } else if now >= self.arrival_probe_at
                            && baton_sys::hid::logitech_pointer_active_within(2_000)
                        {
                            full = true;
                            self.arrival_probe_at = now + Duration::from_secs(3);
                        }
                    }
                    // Here: ask it every few seconds whether it still is.
                    Some(c) => {
                        if self.last_verify.elapsed() >= Duration::from_secs(4) {
                            self.last_verify = now;
                            verify = Some(c);
                        }
                    }
                }
            }
            self.spawn_mouse_scan(full, verify);
        }
        // Activity heartbeat so the computer forwarding its keyboard stays unlocked.
        if self.is_active()
            && !self.peer_links.is_empty()
            && self.last_activity_sent.elapsed() > ACTIVITY_INTERVAL
            && baton_sys::time::now_ms().saturating_sub(self.shared.last_local_input_ms())
                < ACTIVITY_INTERVAL.as_millis() as u64 + 5000
        {
            self.last_activity_sent = now;
            for pid in self.peer_links.keys().cloned().collect::<Vec<_>>() {
                if let Some(l) = self.peer_link(&pid) {
                    l.send(Control::Activity);
                }
            }
        }
        if self.hotkeys_suspended_until.is_some_and(|t| now > t) {
            self.hotkeys_suspended_until = None;
            self.apply_hook_config();
        }
        // Slow housekeeping.
        if self.last_slow_tick.elapsed() >= Duration::from_secs(2) {
            self.last_slow_tick = now;
            // A long gap between ticks means this computer slept.
            let wall = baton_sys::time::now_ms();
            let woke =
                self.last_slow_wall_ms != 0 && wall.saturating_sub(self.last_slow_wall_ms) > 20_000;
            self.last_slow_wall_ms = wall;
            let addrs = local_addresses();
            if addrs.is_empty() {
                self.net_down = true;
            } else if woke || self.net_down || addrs != self.addresses {
                if woke {
                    tracing::info!("woke from sleep; reconnecting");
                } else {
                    tracing::info!("network: {}", addrs.join(", "));
                }
                self.addresses = addrs;
                self.net_down = false;
                // Back on a network: try every computer now instead of
                // waiting out the retry delay.
                self.next_dial.clear();
            }
            self.refresh_displays();
            self.refresh_permissions();
            if self.hook.is_none() && self.permissions.all_granted() {
                self.try_start_hook();
                self.apply_hook_config();
            }
            if self.opts.hardware {
                let locked = platform::screen_locked();
                let secure = !self.is_active() && platform::secure_input_active();
                if secure && !self.secure_input && self.shared.forwarding().0 {
                    self.notice(Notice::Error {
                        message: "Secure Keyboard Entry is on here — keys stay on this Mac".into(),
                    });
                }
                if locked != self.screen_locked || secure != self.secure_input {
                    self.screen_locked = locked;
                    self.secure_input = secure;
                    self.dirty = true;
                }
            }
            self.dial_missing();
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------------
    // Snapshot
    // ------------------------------------------------------------------

    fn publish(&mut self) {
        self.dirty = false;
        let snap = Arc::new(self.build_snapshot());
        self.snap_tx.send_if_modified(|cur| {
            if **cur == *snap {
                false
            } else {
                *cur = snap;
                true
            }
        });
    }

    fn build_snapshot(&self) -> Snapshot {
        let peers: Vec<PeerView> = self
            .cfg
            .peers
            .iter()
            .map(|p| {
                let link = self.peer_link(&p.id);
                let rt = self.runtime.get(&p.id);
                PeerView {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    os: p.os,
                    version: rt
                        .and_then(|r| r.hello.as_ref())
                        .map(|h| h.app_version.clone())
                        .unwrap_or_default(),
                    enabled: p.enabled,
                    connected: link.is_some(),
                    rtt_ms: link.map(|l| (l.rtt().as_secs_f64() * 10_000.0).round() / 10.0),
                    address: link
                        .map(|l| l.remote.to_string())
                        .or_else(|| p.addresses.first().cloned()),
                    side: p.side,
                    mouse_channel: p.mouse_channel,
                    monitor_input: self.peer_input(&p.id),
                    key_remap: p.key_remap.clone(),
                    active: self.active == p.id,
                    paused: rt.is_some_and(|r| r.status.paused),
                    screen_locked: rt.is_some_and(|r| r.status.screen_locked),
                }
            })
            .collect();
        let mut discovered: Vec<DiscoveredView> = self
            .discovered
            .values()
            .map(|f| DiscoveredView {
                id: f.device_id.clone(),
                name: f.name.clone(),
                os: f.os,
                address: f.addrs.first().map(|a| a.to_string()).unwrap_or_default(),
                paired: self.cfg.peer(&f.device_id).is_some(),
            })
            .collect();
        discovered.sort_by(|a, b| a.name.cmp(&b.name));
        let managed = self.managed_mouse().map(|m| m.unit_id.clone());
        let mice = self
            .mice
            .iter()
            .map(|d| MouseView {
                unit_id: d.unit_id.clone(),
                name: d.name.clone(),
                channel: d.host.current,
                channels: d.host.host_count,
                battery: d.battery,
                managed: managed.as_ref() == Some(&d.unit_id),
            })
            .collect();
        let forwarding_to = (!self.is_active() && self.is_connected(&self.active))
            .then(|| self.peer_name(&self.active));
        let mut hints = Vec::new();
        if self.opts.hardware && !self.permissions.all_granted() {
            hints.push("Grant Accessibility and Input Monitoring so Baton can move your keyboard and mouse.".into());
        }
        if self.cfg.peers.is_empty() {
            hints.push(
                "Install Baton on your other computer and pair it from Computers → Add.".into(),
            );
        }
        if self.cfg.mouse.mode == MouseMode::EasySwitch {
            for p in &self.cfg.peers {
                if p.mouse_channel.is_none() {
                    hints.push(format!(
                        "Press your mouse's Easy-Switch button once to switch it to {} so Baton learns its channel (or set it in Devices).",
                        p.name
                    ));
                }
            }
        }
        if self.cfg.monitor.enabled && self.my_input().is_none() {
            hints.push(
                "Open Monitor settings and press Detect while the monitor shows this computer."
                    .into(),
            );
        }
        if self.secure_input {
            hints.push("Secure Keyboard Entry is on in another app, so keys cannot be forwarded. Close the password field or turn it off.".into());
        }
        let pairing = self.pairing.as_ref().map(|p| PairingView {
            peer_name: p.peer_name.clone(),
            peer_os: p.peer_os,
            code: p.code.clone(),
            incoming: p.incoming,
            local_confirmed: p.local_ok,
            remote_confirmed: p.remote_ok,
            status: p.status.clone(),
        });
        Snapshot {
            this: ThisView {
                id: self.id.device_id.clone(),
                name: self.cfg.general.name.clone(),
                os: Os::current(),
                version: baton_core::APP_VERSION.into(),
                fingerprint: baton_net_short(&self.id.fingerprint),
                port: self.net.port(),
                addresses: self.addresses.clone(),
            },
            active: self.active.clone(),
            active_name: self.peer_name(&self.active),
            is_active: self.is_active(),
            forwarding_to,
            switching: self.out_switch.is_some() || self.in_switch.is_some(),
            peers,
            discovered,
            mice,
            monitor: MonitorView {
                available: self.monitor.available,
                name: self.monitor.name.clone(),
                current_input: self.monitor.current,
                my_input: self.my_input(),
                detected_input: self.monitor.detected,
                error: self.monitor.error.clone(),
                inputs: InputSource::known()
                    .iter()
                    .map(|(c, n)| (*c, n.to_string()))
                    .collect(),
            },
            permissions: PermissionsView {
                accessibility: self.permissions.accessibility,
                input_monitoring: self.permissions.input_monitoring,
                all_granted: self.permissions.all_granted(),
            },
            hook_running: self.hook.as_ref().is_some_and(|h| h.is_running()),
            secure_input: self.secure_input,
            pairing,
            config: self.cfg.clone(),
            last_error: self.last_error.clone(),
            hints,
        }
    }
}

fn baton_net_short(fp: &str) -> String {
    fp.chars()
        .take(16)
        .collect::<Vec<_>>()
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The last `max` bytes of a file, from the first whole line.
fn tail(path: &Path, max: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return String::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    let _ = f.take(max).read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf).into_owned();
    match (start > 0, text.find('\n')) {
        (true, Some(i)) => text[i + 1..].to_string(),
        _ => text,
    }
}

/// The diagnostics header plus the end of the newest app logs and the
/// crash log, for another computer to troubleshoot with.
fn collect_logs(dir: &Path, header: &str) -> String {
    let mut logs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_str()?;
            if !(name.starts_with("baton") && name.ends_with(".log")) {
                return None;
            }
            Some((e.metadata().ok()?.modified().ok()?, path))
        })
        .collect();
    logs.sort();
    let mut out = String::from(header);
    let mut budget: u64 = 192 * 1024;
    let mut parts = Vec::new();
    for (_, path) in logs.iter().rev().take(2) {
        let text = tail(path, budget);
        budget = budget.saturating_sub(text.len() as u64);
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("log");
        parts.push(format!("\n== {name} ==\n{text}"));
    }
    for p in parts.into_iter().rev() {
        out.push_str(&p);
    }
    let crash = tail(&dir.join("crash.log"), 32 * 1024);
    if !crash.is_empty() {
        out.push_str("\n== crash.log ==\n");
        out.push_str(&crash);
    }
    out
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
