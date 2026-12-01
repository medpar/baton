// Shortcut strings use the Rust key names from crates/core/src/keys.rs, with
// modifiers ordered Ctrl+Alt+Shift+Super (e.g. "Ctrl+Alt+Super+Right").

import type { Os } from "./types";

const CODE_TO_KEY: Record<string, string> = {
  Space: "Space",
  Enter: "Enter",
  NumpadEnter: "Enter",
  Escape: "Escape",
  Tab: "Tab",
  Backspace: "Backspace",
  Delete: "Delete",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Insert: "Insert",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  ArrowUp: "Up",
  ArrowDown: "Down",
  Minus: "Minus",
  Equal: "Equal",
  BracketLeft: "LeftBracket",
  BracketRight: "RightBracket",
  Backslash: "Backslash",
  Semicolon: "Semicolon",
  Quote: "Quote",
  Backquote: "Grave",
  Comma: "Comma",
  Period: "Period",
  Slash: "Slash",
  IntlBackslash: "Section",
  PrintScreen: "PrintScreen",
  ScrollLock: "ScrollLock",
  Pause: "Pause",
};

const MODIFIER_CODES = new Set([
  "ShiftLeft",
  "ShiftRight",
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
  "OSLeft",
  "OSRight",
  "CapsLock",
  "Fn",
  "FnLock",
]);

/** Rust key name for a KeyboardEvent.code, or null when unsupported. */
export function codeToKey(code: string): string | null {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  return CODE_TO_KEY[code] ?? null;
}

export function isModifierCode(code: string): boolean {
  return MODIFIER_CODES.has(code);
}

export interface Chord {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  super: boolean;
  key: string | null;
}

export const emptyChord = (): Chord => ({ ctrl: false, alt: false, shift: false, super: false, key: null });

export function chordFromEvent(e: KeyboardEvent): Chord {
  return {
    ctrl: e.ctrlKey,
    alt: e.altKey,
    shift: e.shiftKey,
    super: e.metaKey,
    key: isModifierCode(e.code) ? null : codeToKey(e.code),
  };
}

export function parseShortcut(s: string): Chord {
  const c = emptyChord();
  for (const raw of s.split("+")) {
    const part = raw.trim();
    if (!part) continue;
    switch (part.toLowerCase()) {
      case "ctrl":
      case "control":
        c.ctrl = true;
        break;
      case "alt":
      case "option":
      case "opt":
        c.alt = true;
        break;
      case "shift":
        c.shift = true;
        break;
      case "super":
      case "cmd":
      case "command":
      case "win":
      case "meta":
        c.super = true;
        break;
      default:
        c.key = part;
    }
  }
  return c;
}

export function chordToShortcut(c: Chord): string {
  const parts: string[] = [];
  if (c.ctrl) parts.push("Ctrl");
  if (c.alt) parts.push("Alt");
  if (c.shift) parts.push("Shift");
  if (c.super) parts.push("Super");
  if (c.key) parts.push(c.key);
  return parts.join("+");
}

export function chordHasModifier(c: Chord): boolean {
  return c.ctrl || c.alt || c.shift || c.super;
}

/** F13–F24 work alone; everything else needs a modifier. */
export function chordIsValid(c: Chord): boolean {
  if (!c.key) return false;
  if (chordHasModifier(c)) return true;
  return /^F(1[3-9]|2[0-4])$/.test(c.key);
}

const MAC_GLYPHS: Record<string, string> = {
  Left: "←",
  Right: "→",
  Up: "↑",
  Down: "↓",
  Enter: "↩",
  Escape: "⎋",
  Tab: "⇥",
  Backspace: "⌫",
  Delete: "⌦",
  PageUp: "⇞",
  PageDown: "⇟",
  Home: "↖",
  End: "↘",
};

const WIN_LABELS: Record<string, string> = {
  Left: "←",
  Right: "→",
  Up: "↑",
  Down: "↓",
  Escape: "Esc",
  Delete: "Del",
  PageUp: "PgUp",
  PageDown: "PgDn",
  Insert: "Ins",
  PrintScreen: "PrtSc",
};

const PUNCT: Record<string, string> = {
  Minus: "-",
  Equal: "=",
  LeftBracket: "[",
  RightBracket: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Grave: "`",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Section: "§",
};

export function keyLabel(key: string, os: Os): string {
  if (PUNCT[key]) return PUNCT[key];
  if (os === "macos") return MAC_GLYPHS[key] ?? key;
  return WIN_LABELS[key] ?? key;
}

/** Display tokens for a shortcut, e.g. ["⌃","⌥","⌘","→"] or ["Ctrl","Alt","Win","→"]. */
export function chordParts(c: Chord, os: Os): string[] {
  const mac = os === "macos";
  const parts: string[] = [];
  if (c.ctrl) parts.push(mac ? "⌃" : "Ctrl");
  if (c.alt) parts.push(mac ? "⌥" : "Alt");
  if (c.shift) parts.push(mac ? "⇧" : "Shift");
  if (c.super) parts.push(mac ? "⌘" : "Win");
  if (c.key) parts.push(keyLabel(c.key, os));
  return parts;
}

export function shortcutParts(s: string, os: Os): string[] {
  return chordParts(parseShortcut(s), os);
}

/** Plain-text rendering, e.g. "⌃⌥⌘→" or "Ctrl+Alt+Win+→". */
export function shortcutText(s: string, os: Os): string {
  const parts = shortcutParts(s, os);
  return os === "macos" ? parts.join("") : parts.join("+");
}
