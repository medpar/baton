// In-memory stand-in for the Rust backend, used when the UI runs in a plain
// browser (vite dev without Tauri). It behaves like the engine closely enough
// to exercise every screen: switching, pairing, peers, monitor, updates.

import type {
  AppInfo,
  Command,
  Config,
  DiscoveredView,
  Notice,
  PairingView,
  PeerCfg,
  PeerView,
  Snapshot,
  Target,
  UpdateInfo,
} from "./types";

type Listener = (payload: unknown) => void;

const MAC_ID = "6f1c2a9e4b7d48a1b3c5e7f90a2d4c61";
const HP_ID = "c41d7a2e9b0f4e3a8d6c5b1a2f7e9d03";
const MINI_ID = "0b9e8d7c6a5f4e3d2c1b0a9f8e7d6c5b";

const INPUTS: [number, string][] = [
  [0x0f, "DisplayPort 1"],
  [0x10, "DisplayPort 2"],
  [0x11, "HDMI 1"],
  [0x12, "HDMI 2"],
  [0x1b, "USB-C"],
  [0x1c, "USB-C 2"],
  [0x03, "DVI 1"],
  [0x04, "DVI 2"],
  [0x01, "VGA 1"],
];

function defaultConfig(): Config {
  return {
    version: 1,
    general: { name: "MacBook Pro", launch_at_login: true, show_hud: true, keep_awake: true, paused: false },
    switching: {
      trigger: "edge",
      modifier: "ctrl",
      delay_ms: 0,
      flick: true,
      corner_dead_zone: 12,
      block_while_dragging: true,
      cooldown_ms: 350,
      locked: false,
    },
    hotkeys: [
      { action: { kind: "switch_next" }, shortcut: "Ctrl+Alt+Super+Right", enabled: true },
      { action: { kind: "switch_previous" }, shortcut: "Ctrl+Alt+Super+Left", enabled: true },
      { action: { kind: "monitor_next" }, shortcut: "Ctrl+Alt+Super+M", enabled: true },
      { action: { kind: "toggle_lock" }, shortcut: "Ctrl+Alt+Super+L", enabled: true },
      { action: { kind: "take_back" }, shortcut: "Ctrl+Alt+Super+Escape", enabled: true },
    ],
    mouse: {
      mode: "easy_switch",
      device: null,
      network_fallback: true,
      follow_manual_switch: true,
      pointer_speed: 1,
      scroll_speed: 1,
      this_channel: 0,
      forward_trackpad: false,
    },
    keyboard: { follow: true, builtin: false },
    monitor: { enabled: true, switch_on: "always", monitor: null, input: null, delay_ms: 0 },
    clipboard: { enabled: true, images: true, max_mb: 16 },
    network: { port: 47833, discovery: true, low_latency: true },
    updates: { auto_check: true, auto_install: true },
    shared_stamp: 0,
    peers: [
      {
        id: HP_ID,
        name: "HP EliteBook",
        os: "windows",
        fingerprint: "a3f09c1d77e051ab9e2c4d6f8a0b1c2d3e4f5a6b7c8d9e0f1a2b3c4d5e6f7a8b",
        addresses: ["192.168.1.48:47833"],
        side: "right",
        side_stamp: 0,
        mouse_channel: 1,
        monitor_input: 0x1b,
        key_remap: { preset: "swap_super_ctrl", custom: [] },
        enabled: true,
      },
    ],
  };
}

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

class MockBackend {
  private listeners = new Map<string, Set<Listener>>();
  private cfg: Config = defaultConfig();
  private active = MAC_ID;
  private connected = new Set<string>([HP_ID]);
  private rtt = new Map<string, number>([[HP_ID, 3.4]]);
  private currentInput = 0x11;
  private detected = 0x11;
  private battery = 70;
  private pairing: PairingView | null = null;
  private pairingPeer: { id: string; name: string; os: PeerCfg["os"]; address: string } | null = null;
  private lastError: string | null = null;
  private switching = false;
  private permissionsOk = true;
  private os: "macos" | "windows" = "macos";
  private updateChecks = 0;

  constructor() {
    setInterval(() => {
      for (const id of this.connected) {
        const base = this.rtt.get(id) ?? 3;
        this.rtt.set(id, Math.max(1.2, Math.min(9, base + (Math.random() - 0.5) * 1.2)));
      }
      this.emit();
    }, 2000);
  }

  // ------------------------------------------------------------ events

  on(event: string, cb: Listener): () => void {
    let set = this.listeners.get(event);
    if (!set) {
      set = new Set();
      this.listeners.set(event, set);
    }
    set.add(cb);
    return () => set?.delete(cb);
  }

  private fire(event: string, payload: unknown) {
    for (const cb of this.listeners.get(event) ?? []) cb(clone(payload));
  }

  private emit() {
    this.fire("snapshot", this.snapshot());
  }

  private notice(n: Notice) {
    this.fire("notice", n);
  }

  // ------------------------------------------------------------ snapshot

  private peerName(id: string): string {
    if (id === MAC_ID) return this.cfg.general.name;
    return this.cfg.peers.find((p) => p.id === id)?.name ?? "another computer";
  }

  snapshot(): Snapshot {
    const peers: PeerView[] = this.cfg.peers.map((p) => {
      const connected = this.connected.has(p.id) && p.enabled;
      return {
        id: p.id,
        name: p.name,
        os: p.os,
        version: connected ? "0.1.0" : "",
        enabled: p.enabled,
        connected,
        rtt_ms: connected ? Math.round((this.rtt.get(p.id) ?? 3) * 10) / 10 : null,
        address: p.addresses[0] ?? null,
        side: p.side,
        mouse_channel: p.mouse_channel,
        monitor_input: p.monitor_input,
        key_remap: p.key_remap,
        active: this.active === p.id,
        paused: false,
        screen_locked: false,
      };
    });
    const isActive = this.active === MAC_ID;
    const mouseHere = isActive || this.cfg.mouse.mode !== "easy_switch";
    const hints: string[] = [];
    if (!this.permissionsOk) {
      hints.push("Grant Accessibility and Input Monitoring so Baton can move your keyboard and mouse.");
    }
    if (this.cfg.peers.length === 0) {
      hints.push("Install Baton on your other computer and pair it from Computers → Add.");
    }
    if (this.cfg.mouse.mode === "easy_switch") {
      for (const p of this.cfg.peers) {
        if (p.mouse_channel === null) {
          hints.push(
            `Press your mouse's Easy-Switch button once to switch it to ${p.name} so Baton learns its channel (or set it in Devices).`,
          );
        }
      }
    }
    const myInput = this.cfg.monitor.input ?? this.detected;
    return {
      this: {
        id: MAC_ID,
        name: this.cfg.general.name,
        os: this.os,
        version: "0.1.0",
        fingerprint: "3f2a 9c1d 77e0 51ab",
        port: this.cfg.network.port,
        addresses: ["192.168.1.20"],
      },
      active: this.active,
      active_name: this.peerName(this.active),
      is_active: isActive,
      forwarding_to: isActive ? null : this.peerName(this.active),
      switching: this.switching,
      peers,
      discovered: (
        [
          { id: MINI_ID, name: "Studio Mini", os: "macos", address: "192.168.1.77:47833", paired: false },
          ...this.cfg.peers
            .filter((p) => this.connected.has(p.id))
            .map((p) => ({ id: p.id, name: p.name, os: p.os, address: p.addresses[0] ?? "", paired: true })),
        ] as DiscoveredView[]
      ).filter((d) => d.paired || !this.cfg.peers.some((p) => p.id === d.id)),
      mice: mouseHere
        ? [
            {
              unit_id: "A1B2C3D4",
              name: "MX Anywhere 3",
              channel: this.cfg.mouse.this_channel ?? 0,
              channels: 3,
              battery: this.battery,
              managed: true,
            },
          ]
        : [],
      monitor: {
        available: true,
        name: "DELL U2422H",
        current_input: this.currentInput,
        my_input: myInput,
        detected_input: this.detected,
        error: null,
        inputs: INPUTS,
      },
      permissions: {
        accessibility: this.permissionsOk,
        input_monitoring: this.permissionsOk,
        all_granted: this.permissionsOk,
      },
      hook_running: this.permissionsOk,
      secure_input: false,
      pairing: this.pairing,
      config: this.cfg,
      last_error: this.lastError,
      hints,
    };
  }

  // ------------------------------------------------------------ commands

  private resolve(t: Target): string | null {
    const list = [MAC_ID, ...this.cfg.peers.filter((p) => p.enabled && this.connected.has(p.id)).map((p) => p.id)];
    if (t === "this") return MAC_ID;
    if (t === "next" || t === "previous") {
      if (list.length < 2) return null;
      const i = Math.max(0, list.indexOf(this.active));
      const j = t === "next" ? (i + 1) % list.length : (i - 1 + list.length) % list.length;
      return list[j];
    }
    const s = t.peer.toLowerCase();
    if (s === "self" || s === "this" || s === MAC_ID) return MAC_ID;
    return this.cfg.peers.find((p) => p.id === t.peer || p.name.toLowerCase() === s)?.id ?? null;
  }

  private error(message: string) {
    this.lastError = message;
    this.notice({ kind: "error", message });
  }

  private inputFor(id: string): number | null {
    if (id === MAC_ID) return this.cfg.monitor.input ?? this.detected;
    return this.cfg.peers.find((p) => p.id === id)?.monitor_input ?? null;
  }

  private doSwitch(dest: string) {
    if (this.cfg.general.paused) return this.error("Baton is paused");
    if (dest === this.active) return;
    if (dest !== MAC_ID && !this.connected.has(dest)) return this.error(`${this.peerName(dest)} is not connected`);
    this.switching = true;
    this.emit();
    setTimeout(() => {
      this.active = dest;
      this.switching = false;
      if (this.cfg.monitor.enabled) {
        const input = this.inputFor(dest);
        if (input !== null) this.currentInput = input;
      }
      this.notice({
        kind: "switched",
        to: this.peerName(dest),
        to_self: dest === MAC_ID,
        os: dest === MAC_ID ? this.os : (this.cfg.peers.find((p) => p.id === dest)?.os ?? "other"),
      });
      this.emit();
    }, 450);
  }

  engine(c: Command): void {
    switch (c.cmd) {
      case "switch": {
        const dest = this.resolve(c.target);
        if (!dest) this.error("No other computer is connected");
        else this.doSwitch(dest);
        break;
      }
      case "monitor": {
        const dest = this.resolve(c.target);
        const input = dest ? this.inputFor(dest) : null;
        if (input === null) this.error("Monitor input for that computer is unknown — set it in Settings → Monitor");
        else this.currentInput = input;
        break;
      }
      case "monitor_input":
        this.currentInput = c.input;
        break;
      case "set_locked":
        this.cfg.switching.locked = c.locked;
        this.notice({ kind: "info", message: c.locked ? "Pointer locked to this computer" : "Pointer unlocked" });
        break;
      case "toggle_lock":
        this.engine({ cmd: "set_locked", locked: !this.cfg.switching.locked });
        return;
      case "set_paused":
        this.cfg.general.paused = c.paused;
        if (c.paused) this.active = MAC_ID;
        this.notice({ kind: "info", message: c.paused ? "Baton paused" : "Baton resumed" });
        break;
      case "toggle_pause":
        this.engine({ cmd: "set_paused", paused: !this.cfg.general.paused });
        return;
      case "take_back":
        if (this.active !== MAC_ID) {
          this.active = MAC_ID;
          this.notice({ kind: "info", message: "Took control back" });
        }
        break;
      case "set_config": {
        const peers = this.cfg.peers;
        this.cfg = { ...clone(c.config), peers };
        break;
      }
      case "set_peer": {
        const p = this.cfg.peers.find((x) => x.id === c.id);
        if (!p) break;
        const patch = c.patch;
        if (patch.name !== undefined) p.name = patch.name;
        if (patch.mouse_channel !== undefined) p.mouse_channel = patch.mouse_channel;
        if (patch.monitor_input !== undefined) p.monitor_input = patch.monitor_input;
        if (patch.key_remap !== undefined) p.key_remap = patch.key_remap;
        if (patch.enabled !== undefined) p.enabled = patch.enabled;
        if (patch.addresses !== undefined) p.addresses = patch.addresses;
        if (patch.side !== undefined) {
          if (patch.side !== null) {
            for (const other of this.cfg.peers) if (other.id !== p.id && other.side === patch.side) other.side = null;
          }
          p.side = patch.side;
          p.side_stamp = Date.now();
        }
        break;
      }
      case "pair": {
        if (this.pairing) {
          this.error("A pairing is already in progress");
          break;
        }
        const isMini = c.address === MINI_ID || c.address.toLowerCase().includes("studio") || c.address.includes("192.168.1.77");
        this.pairingPeer = {
          id: isMini ? MINI_ID : "9a8b7c6d5e4f30211a2b3c4d5e6f7081",
          name: isMini ? "Studio Mini" : c.address,
          os: isMini ? "macos" : "windows",
          address: isMini ? "192.168.1.77:47833" : c.address.includes(":") ? c.address : `${c.address}:47833`,
        };
        this.pairing = {
          peer_name: this.pairingPeer.name,
          peer_os: this.pairingPeer.os,
          code: "482 913",
          incoming: false,
          local_confirmed: false,
          remote_confirmed: false,
          status: "Check that the other computer shows the same code",
        };
        setTimeout(() => {
          if (!this.pairing || this.pairing.incoming) return;
          this.pairing.remote_confirmed = true;
          this.pairing.status = "The other computer confirmed";
          this.finishPairing();
          this.emit();
        }, 2500);
        break;
      }
      case "pair_respond": {
        if (!this.pairing) break;
        if (!c.accept) {
          this.pairing = null;
          this.pairingPeer = null;
          break;
        }
        this.pairing.local_confirmed = true;
        this.pairing.status = "Waiting for the other computer to confirm";
        if (this.pairing.incoming) {
          setTimeout(() => {
            if (!this.pairing) return;
            this.pairing.remote_confirmed = true;
            this.finishPairing();
            this.emit();
          }, 900);
        }
        this.finishPairing();
        break;
      }
      case "pair_cancel":
        this.pairing = null;
        this.pairingPeer = null;
        this.notice({ kind: "info", message: "Pairing cancelled" });
        break;
      case "unpair":
        this.cfg.peers = this.cfg.peers.filter((p) => p.id !== c.id);
        this.connected.delete(c.id);
        if (this.active === c.id) this.active = MAC_ID;
        break;
      case "detect_monitor_input":
        this.cfg.monitor.input = this.currentInput;
        this.detected = this.currentInput;
        this.notice({
          kind: "info",
          message: `This computer uses ${INPUTS.find(([code]) => code === this.currentInput)?.[1] ?? "that input"}`,
        });
        break;
      case "refresh_devices":
        this.battery = Math.max(5, this.battery - 1);
        break;
      case "fetch_logs":
        this.notice({ kind: "info", message: "Saved HP EliteBook's log next to this computer's logs (mock)" });
        break;
      case "request_permissions":
        this.permissionsOk = true;
        this.notice({ kind: "info", message: "Permissions granted (mock)" });
        break;
      case "open_permission_settings":
        this.notice({ kind: "info", message: `Opening System Settings → ${c.kind.replace("_", " ")} (mock)` });
        break;
      case "shutdown":
        break;
    }
    this.emit();
  }

  private finishPairing() {
    const p = this.pairing;
    const peer = this.pairingPeer;
    if (!p || !peer || !p.local_confirmed || !p.remote_confirmed) return;
    const used = new Set(this.cfg.peers.map((x) => x.side));
    const side = (["right", "left", "top", "bottom"] as const).find((s) => !used.has(s)) ?? null;
    this.cfg.peers.push({
      id: peer.id,
      name: peer.name,
      os: peer.os,
      fingerprint: "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100",
      addresses: [peer.address],
      side: p.incoming ? null : side,
      side_stamp: p.incoming ? 0 : Date.now(),
      mouse_channel: null,
      monitor_input: null,
      key_remap: { preset: peer.os === "windows" ? "swap_super_ctrl" : "none", custom: [] },
      enabled: true,
    });
    this.connected.add(peer.id);
    this.rtt.set(peer.id, 4.2);
    this.pairing = null;
    this.pairingPeer = null;
    this.notice({ kind: "paired", name: peer.name });
  }

  // ------------------------------------------------------------ dev panel

  simulateIncomingPairing() {
    this.pairingPeer = { id: MINI_ID, name: "Studio Mini", os: "macos", address: "192.168.1.77:47833" };
    this.pairing = {
      peer_name: "Studio Mini",
      peer_os: "macos",
      code: "715 260",
      incoming: true,
      local_confirmed: false,
      remote_confirmed: false,
      status: "Confirm only if the other computer shows the same code",
    };
    this.notice({ kind: "pairing_request", name: "Studio Mini", code: "715 260" });
    this.emit();
  }

  toggleConnection() {
    if (this.connected.has(HP_ID)) {
      this.connected.delete(HP_ID);
      if (this.active === HP_ID) {
        this.active = MAC_ID;
        this.notice({ kind: "error", message: "Lost connection to HP EliteBook; control is back here" });
      }
    } else {
      this.connected.add(HP_ID);
    }
    this.emit();
  }

  togglePermissions() {
    this.permissionsOk = !this.permissionsOk;
    this.emit();
  }

  toggleOs() {
    this.os = this.os === "macos" ? "windows" : "macos";
    this.emit();
  }

  get currentOs() {
    return this.os;
  }

  simulateError() {
    this.error("HP EliteBook did not answer");
    this.emit();
  }

  // ------------------------------------------------------------ shell

  appInfo(): AppInfo {
    const mac = this.os === "macos";
    return {
      version: "0.1.0",
      os: this.os,
      arch: mac ? "aarch64" : "x86_64",
      dataDir: mac ? "~/Library/Application Support/io.github.medpar.baton" : "%APPDATA%\\io.github.medpar.baton",
      logDir: mac
        ? "~/Library/Application Support/io.github.medpar.baton/logs"
        : "%APPDATA%\\io.github.medpar.baton\\logs",
      configPath: mac
        ? "~/Library/Application Support/io.github.medpar.baton/config.toml"
        : "%APPDATA%\\io.github.medpar.baton\\config.toml",
      cliPath: mac ? "/Applications/Baton.app/Contents/MacOS/baton" : "%LOCALAPPDATA%\\Baton\\baton.exe",
      raycastDir: mac
        ? "~/Library/Application Support/io.github.medpar.baton/raycast"
        : "%APPDATA%\\io.github.medpar.baton\\raycast",
    };
  }

  checkUpdate(): UpdateInfo {
    this.updateChecks += 1;
    return this.updateChecks % 2 === 1
      ? {
          available: true,
          current: "0.1.0",
          version: "0.1.1",
          notes: "Faster Easy-Switch handoff and a quieter tray menu.",
          date: "2026-12-01",
        }
      : { available: false, current: "0.1.0" };
  }
}

export const mock = new MockBackend();
