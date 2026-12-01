import type { HotkeyAction, ModifierKey, Os, PeerView, Side } from "./types";

export function osLabel(os: Os): string {
  switch (os) {
    case "macos":
      return "macOS";
    case "windows":
      return "Windows";
    case "linux":
      return "Linux";
    default:
      return "Computer";
  }
}

export function sideLabel(side: Side | null): string {
  switch (side) {
    case "left":
      return "Left";
    case "right":
      return "Right";
    case "top":
      return "Above";
    case "bottom":
      return "Below";
    default:
      return "Not placed";
  }
}

export function inputName(code: number | null | undefined, inputs: [number, string][]): string {
  if (code === null || code === undefined) return "Unknown";
  return inputs.find(([c]) => c === code)?.[1] ?? `Input 0x${code.toString(16).toUpperCase().padStart(2, "0")}`;
}

export function channelLabel(ch: number | null | undefined): string {
  return ch === null || ch === undefined ? "Not set" : `Channel ${ch + 1}`;
}

export function modifierLabel(m: ModifierKey, os: Os): string {
  const mac = os === "macos";
  switch (m) {
    case "ctrl":
      return mac ? "⌃ Control" : "Ctrl";
    case "alt":
      return mac ? "⌥ Option" : "Alt";
    case "shift":
      return mac ? "⇧ Shift" : "Shift";
    case "super":
      return mac ? "⌘ Command" : "Windows key";
  }
}

export function superLabel(os: Os): string {
  return os === "macos" ? "⌘" : "Win";
}

export function ms(v: number): string {
  if (v === 0) return "Instant";
  if (v >= 1000) return `${(v / 1000).toFixed(v % 1000 === 0 ? 0 : 2).replace(/0$/, "")} s`;
  return `${v} ms`;
}

export function rtt(v: number | null): string {
  if (v === null) return "—";
  return v < 1 ? "<1 ms" : `${v.toFixed(v < 10 ? 1 : 0)} ms`;
}

export function actionLabel(a: HotkeyAction, peers: PeerView[], thisName: string): { title: string; detail: string } {
  switch (a.kind) {
    case "switch_next":
      return { title: "Switch to the next computer", detail: "Moves mouse, keyboard and monitor" };
    case "switch_previous":
      return { title: "Switch to the previous computer", detail: "Same as next when you have two computers" };
    case "switch_to": {
      const self = a.peer === "self";
      const peer = peers.find((p) => p.id === a.peer);
      const name = self ? thisName : (peer?.name ?? "a removed computer");
      return { title: `Switch to ${name}`, detail: self ? "Bring everything back here" : "Jump straight to it" };
    }
    case "monitor_next":
      return { title: "Switch only the monitor", detail: "Cycles the monitor input, keyboard and mouse stay" };
    case "toggle_lock":
      return { title: "Lock pointer to this computer", detail: "Screen edges stop switching until you unlock" };
    case "toggle_pause":
      return { title: "Pause or resume Baton", detail: "Stops all switching and forwarding" };
    case "take_back":
      return { title: "Take control back", detail: "Emergency: stop forwarding and use the computer the keyboard is on" };
  }
}

export function sameAction(a: HotkeyAction, b: HotkeyAction): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "switch_to" && b.kind === "switch_to") return a.peer === b.peer;
  return true;
}
