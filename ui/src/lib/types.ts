// TypeScript mirror of the serde JSON produced by the Rust engine.
// Source of truth: crates/engine/src/lib.rs, crates/core/src/{config,keys,protocol,geometry}.rs

export type Os = "macos" | "windows" | "linux" | "other";
export type Side = "left" | "right" | "top" | "bottom";

// ---------------------------------------------------------------- config

export type Trigger = "edge" | "modifier" | "off";
export type ModifierKey = "ctrl" | "alt" | "shift" | "super";
export type MouseMode = "easy_switch" | "network" | "off";
export type MonitorSwitchOn = "always" | "shortcuts_only";
export type RemapPreset = "none" | "swap_super_ctrl" | "custom";

export interface KeyRemap {
  preset: RemapPreset;
  /** (from, to) HID usages encoded as `page << 16 | usage`. */
  custom: [number, number][];
}

export type HotkeyAction =
  | { kind: "switch_next" }
  | { kind: "switch_previous" }
  | { kind: "switch_to"; peer: string }
  | { kind: "monitor_next" }
  | { kind: "toggle_lock" }
  | { kind: "toggle_pause" }
  | { kind: "take_back" };

export interface HotkeyBinding {
  action: HotkeyAction;
  /** e.g. "Ctrl+Alt+Super+Right" */
  shortcut: string;
  enabled: boolean;
}

export interface General {
  name: string;
  launch_at_login: boolean;
  show_hud: boolean;
  keep_awake: boolean;
  paused: boolean;
}

export interface Switching {
  trigger: Trigger;
  modifier: ModifierKey;
  delay_ms: number;
  flick: boolean;
  corner_dead_zone: number;
  block_while_dragging: boolean;
  cooldown_ms: number;
  locked: boolean;
}

export interface MouseCfg {
  mode: MouseMode;
  device: string | null;
  network_fallback: boolean;
  follow_manual_switch: boolean;
  pointer_speed: number;
  scroll_speed: number;
  this_channel: number | null;
  forward_trackpad: boolean;
}

export interface KeyboardCfg {
  follow: boolean;
  builtin: boolean;
}

export interface MonitorCfg {
  enabled: boolean;
  switch_on: MonitorSwitchOn;
  monitor: string | null;
  input: number | null;
  delay_ms: number;
}

export interface ClipboardCfg {
  enabled: boolean;
  images: boolean;
  max_mb: number;
}

export interface NetworkCfg {
  port: number;
  discovery: boolean;
  low_latency: boolean;
}

export interface UpdatesCfg {
  auto_check: boolean;
  auto_install: boolean;
}

export interface PeerCfg {
  id: string;
  name: string;
  os: Os;
  fingerprint: string;
  addresses: string[];
  side: Side | null;
  side_stamp: number;
  mouse_channel: number | null;
  monitor_input: number | null;
  key_remap: KeyRemap;
  enabled: boolean;
}

export interface Config {
  version: number;
  general: General;
  switching: Switching;
  hotkeys: HotkeyBinding[];
  mouse: MouseCfg;
  keyboard: KeyboardCfg;
  monitor: MonitorCfg;
  clipboard: ClipboardCfg;
  network: NetworkCfg;
  updates: UpdatesCfg;
  peers: PeerCfg[];
  shared_stamp: number;
}

// ---------------------------------------------------------------- snapshot

export interface ThisView {
  id: string;
  name: string;
  os: Os;
  version: string;
  fingerprint: string;
  port: number;
  addresses: string[];
}

export interface PeerView {
  id: string;
  name: string;
  os: Os;
  version: string;
  enabled: boolean;
  connected: boolean;
  rtt_ms: number | null;
  address: string | null;
  side: Side | null;
  /** Zero-based Easy-Switch channel the mouse uses on that computer. */
  mouse_channel: number | null;
  monitor_input: number | null;
  key_remap: KeyRemap;
  active: boolean;
  paused: boolean;
  screen_locked: boolean;
}

export interface DiscoveredView {
  id: string;
  name: string;
  os: Os;
  address: string;
  paired: boolean;
}

export interface MouseView {
  unit_id: string;
  name: string;
  /** Zero-based channel this computer uses. */
  channel: number;
  channels: number;
  battery: number | null;
  managed: boolean;
}

export interface MonitorView {
  available: boolean;
  name: string | null;
  current_input: number | null;
  my_input: number | null;
  detected_input: number | null;
  error: string | null;
  inputs: [number, string][];
}

export interface PermissionsView {
  accessibility: boolean;
  input_monitoring: boolean;
  all_granted: boolean;
}

export interface PairingView {
  peer_name: string;
  peer_os: Os;
  code: string;
  incoming: boolean;
  local_confirmed: boolean;
  remote_confirmed: boolean;
  status: string;
}

export interface Snapshot {
  this: ThisView;
  active: string;
  active_name: string;
  is_active: boolean;
  forwarding_to: string | null;
  switching: boolean;
  peers: PeerView[];
  discovered: DiscoveredView[];
  mice: MouseView[];
  monitor: MonitorView;
  permissions: PermissionsView;
  hook_running: boolean;
  secure_input: boolean;
  pairing: PairingView | null;
  config: Config;
  last_error: string | null;
  hints: string[];
}

export type Notice =
  | { kind: "switched"; to: string; to_self: boolean; os: Os }
  | { kind: "error"; message: string }
  | { kind: "info"; message: string }
  | { kind: "pairing_request"; name: string; code: string }
  | { kind: "paired"; name: string };

// ---------------------------------------------------------------- commands

export type Target = "next" | "previous" | "this" | { peer: string };

export interface PeerPatch {
  name?: string;
  /** `null` clears the value. */
  side?: Side | null;
  mouse_channel?: number | null;
  monitor_input?: number | null;
  key_remap?: KeyRemap;
  enabled?: boolean;
  addresses?: string[];
}

export type PermissionKind = "accessibility" | "input_monitoring" | "local_network";

export type Command =
  | { cmd: "switch"; target: Target }
  | { cmd: "monitor"; target: Target }
  | { cmd: "monitor_input"; input: number }
  | { cmd: "set_locked"; locked: boolean }
  | { cmd: "toggle_lock" }
  | { cmd: "set_paused"; paused: boolean }
  | { cmd: "toggle_pause" }
  | { cmd: "take_back" }
  | { cmd: "set_config"; config: Config }
  | { cmd: "set_peer"; id: string; patch: PeerPatch }
  | { cmd: "pair"; address: string }
  | { cmd: "pair_respond"; accept: boolean }
  | { cmd: "pair_cancel" }
  | { cmd: "unpair"; id: string }
  | { cmd: "detect_monitor_input" }
  | { cmd: "refresh_devices" }
  | { cmd: "request_permissions" }
  | { cmd: "open_permission_settings"; kind: PermissionKind }
  | { cmd: "suspend_hotkeys"; suspend: boolean }
  | { cmd: "fetch_logs"; target: Target }
  | { cmd: "shutdown" };

export interface HelperInfo {
  supported: boolean;
  installed: boolean;
  running: boolean;
}

// ---------------------------------------------------------------- app shell

export interface AppInfo {
  version: string;
  os: Os;
  arch: string;
  dataDir: string;
  logDir: string;
  configPath: string;
  cliPath: string;
  raycastDir: string;
}

export interface UpdateInfo {
  available: boolean;
  current: string;
  version?: string | null;
  notes?: string | null;
  date?: string | null;
}

export type SectionId =
  | "overview"
  | "computers"
  | "switching"
  | "shortcuts"
  | "devices"
  | "monitor"
  | "clipboard"
  | "general"
  | "updates";
