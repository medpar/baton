// Reactive application state shared by every page.

import * as api from "./api";
import type {
  AppInfo,
  Command,
  Config,
  Notice,
  Os,
  PeerPatch,
  SectionId,
  Snapshot,
  Target,
  UpdateInfo,
} from "./types";

export type ToastKind = "error" | "info" | "success";

export interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

type PeerOverride = { patch: PeerPatch; until: number };

class AppState {
  snap = $state<Snapshot | null>(null);
  info = $state<AppInfo | null>(null);
  update = $state<UpdateInfo | null>(null);
  updateState = $state<"idle" | "checking" | "installing" | "done">("idle");
  updateCheckedAt = $state<number | null>(null);
  section = $state<SectionId>("overview");
  toasts = $state<Toast[]>([]);
  loadError = $state<string | null>(null);

  /** Optimistic config shown while a change travels to the engine. */
  private pending = $state<Config | null>(null);
  private pendingUntil = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private peerOverrides = new Map<string, PeerOverride>();
  private seq = 0;
  private lastErrorShown: string | null = null;
  private recentErrors = new Map<string, number>();

  config = $derived<Config | null>(this.pending ?? this.snap?.config ?? null);
  os = $derived<Os>(this.snap?.this.os ?? this.info?.os ?? "macos");

  async init() {
    api.onSnapshot((s) => this.applySnapshot(s));
    api.onNotice((n) => this.onNotice(n));
    api.onUpdate((u) => {
      this.update = u;
    });
    api.onNavigate((s) => {
      this.section = s;
    });
    try {
      const [snap, info] = await Promise.all([api.getSnapshot(), api.appInfo()]);
      this.info = info;
      this.lastErrorShown = snap.last_error;
      this.applySnapshot(snap);
    } catch (e) {
      this.loadError = String(e);
    }
  }

  private applySnapshot(s: Snapshot) {
    const now = Date.now();
    if (this.pending) {
      const backendCfg = { ...s.config, peers: [] };
      const mine = { ...$state.snapshot(this.pending), peers: [] };
      if (same(backendCfg, mine) || now > this.pendingUntil) this.pending = null;
    }
    for (const [id, o] of this.peerOverrides) {
      if (now > o.until) {
        this.peerOverrides.delete(id);
        continue;
      }
      const p = s.peers.find((x) => x.id === id);
      if (p) applyPatch(s, id, o.patch);
    }
    if (s.last_error && s.last_error !== this.lastErrorShown) {
      this.lastErrorShown = s.last_error;
      const seen = this.recentErrors.get(s.last_error);
      if (!seen || now - seen > 3000) this.toast("error", s.last_error, 6000);
    }
    this.snap = s;
  }

  private onNotice(n: Notice) {
    switch (n.kind) {
      case "error":
        this.recentErrors.set(n.message, Date.now());
        this.toast("error", n.message, 6000);
        break;
      case "info":
        this.toast("info", n.message);
        break;
      case "switched":
        this.toast("success", n.to_self ? `Back on ${n.to}` : `Switched to ${n.to}`, 2400);
        break;
      case "pairing_request":
        this.section = "computers";
        break;
      case "paired":
        this.toast("success", `Paired with ${n.name}`);
        break;
    }
  }

  toast(kind: ToastKind, message: string, ttl = 3800) {
    const id = ++this.seq;
    this.toasts = [...this.toasts.slice(-3), { id, kind, message }];
    setTimeout(() => this.dismiss(id), ttl);
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  async send(c: Command) {
    try {
      await api.engine(c);
    } catch (e) {
      this.toast("error", String(e), 6000);
    }
  }

  /** Change the configuration. Sliders pass a debounce so dragging stays smooth. */
  setConfig(mutate: (c: Config) => void, debounceMs = 0) {
    const cur = this.config;
    if (!cur) return;
    const next = $state.snapshot(cur) as Config;
    mutate(next);
    this.pending = next;
    this.pendingUntil = Date.now() + debounceMs + 2500;
    clearTimeout(this.timer);
    const send = () => this.send({ cmd: "set_config", config: next });
    if (debounceMs > 0) this.timer = setTimeout(send, debounceMs);
    else send();
  }

  patchPeer(id: string, patch: PeerPatch) {
    const prev = this.peerOverrides.get(id)?.patch ?? {};
    this.peerOverrides.set(id, { patch: { ...prev, ...patch }, until: Date.now() + 1500 });
    if (this.snap) applyPatch(this.snap, id, patch);
    this.send({ cmd: "set_peer", id, patch });
  }

  switchTo(target: Target) {
    this.send({ cmd: "switch", target });
  }

  async checkUpdate(silent = false) {
    this.updateState = "checking";
    try {
      this.update = await api.checkUpdate();
      this.updateCheckedAt = Date.now();
      if (!silent && !this.update.available) this.toast("info", "Baton is up to date");
    } catch (e) {
      if (!silent) this.toast("error", `Could not check for updates: ${e}`, 6000);
    } finally {
      this.updateState = "idle";
    }
  }

  async installUpdate() {
    this.updateState = "installing";
    try {
      await api.installUpdate();
      this.updateState = "done";
    } catch (e) {
      this.updateState = "idle";
      this.toast("error", `Update failed: ${e}`, 6000);
    }
  }
}

function applyPatch(s: Snapshot, id: string, patch: PeerPatch) {
  const p = s.peers.find((x) => x.id === id);
  if (!p) return;
  if (patch.side !== undefined) {
    if (patch.side !== null) {
      for (const other of s.peers) if (other.id !== id && other.side === patch.side) other.side = null;
    }
    p.side = patch.side;
  }
  if (patch.name !== undefined) p.name = patch.name;
  if (patch.mouse_channel !== undefined) p.mouse_channel = patch.mouse_channel;
  if (patch.monitor_input !== undefined) p.monitor_input = patch.monitor_input;
  if (patch.key_remap !== undefined) p.key_remap = patch.key_remap;
  if (patch.enabled !== undefined) p.enabled = patch.enabled;
}

export const app = new AppState();
