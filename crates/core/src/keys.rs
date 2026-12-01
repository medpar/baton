//! Keys on the wire are USB HID usages (`page << 16 | usage`), which name
//! physical key positions independently of layout and OS. This module holds
//! the macOS and Windows translation tables, modifier tracking, hotkey parsing
//! and modifier remapping.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Key(pub u32);

pub const PAGE_KEYBOARD: u16 = 0x07;
pub const PAGE_CONSUMER: u16 = 0x0C;

impl Key {
    pub const fn kb(usage: u16) -> Key {
        Key(((PAGE_KEYBOARD as u32) << 16) | usage as u32)
    }
    pub const fn consumer(usage: u16) -> Key {
        Key(((PAGE_CONSUMER as u32) << 16) | usage as u32)
    }
    pub const fn page(self) -> u16 {
        (self.0 >> 16) as u16
    }
    pub const fn usage(self) -> u16 {
        (self.0 & 0xFFFF) as u16
    }
    pub fn is_modifier(self) -> bool {
        self.page() == PAGE_KEYBOARD && (0xE0..=0xE7).contains(&self.usage())
    }
    /// Bit 0..7 for LCtrl..RGUI.
    fn modifier_index(self) -> Option<u8> {
        if self.is_modifier() {
            Some((self.usage() - 0xE0) as u8)
        } else {
            None
        }
    }
}

/// Named keys used throughout the app.
pub mod k {
    use super::Key;
    pub const A: Key = Key::kb(0x04);
    pub const C: Key = Key::kb(0x06);
    pub const L: Key = Key::kb(0x0F);
    pub const M: Key = Key::kb(0x10);
    pub const V: Key = Key::kb(0x19);
    pub const ENTER: Key = Key::kb(0x28);
    pub const ESCAPE: Key = Key::kb(0x29);
    pub const BACKSPACE: Key = Key::kb(0x2A);
    pub const TAB: Key = Key::kb(0x2B);
    pub const SPACE: Key = Key::kb(0x2C);
    pub const CAPS_LOCK: Key = Key::kb(0x39);
    pub const F1: Key = Key::kb(0x3A);
    pub const PRINT_SCREEN: Key = Key::kb(0x46);
    pub const SCROLL_LOCK: Key = Key::kb(0x47);
    pub const PAUSE: Key = Key::kb(0x48);
    pub const INSERT: Key = Key::kb(0x49);
    pub const DELETE: Key = Key::kb(0x4C);
    pub const RIGHT: Key = Key::kb(0x4F);
    pub const LEFT: Key = Key::kb(0x50);
    pub const DOWN: Key = Key::kb(0x51);
    pub const UP: Key = Key::kb(0x52);
    pub const NUM_LOCK: Key = Key::kb(0x53);
    pub const APPLICATION: Key = Key::kb(0x65);
    pub const LCTRL: Key = Key::kb(0xE0);
    pub const LSHIFT: Key = Key::kb(0xE1);
    pub const LALT: Key = Key::kb(0xE2);
    pub const LGUI: Key = Key::kb(0xE3);
    pub const RCTRL: Key = Key::kb(0xE4);
    pub const RSHIFT: Key = Key::kb(0xE5);
    pub const RALT: Key = Key::kb(0xE6);
    pub const RGUI: Key = Key::kb(0xE7);
    pub const VOLUME_UP: Key = Key::consumer(0xE9);
    pub const VOLUME_DOWN: Key = Key::consumer(0xEA);
    pub const MUTE: Key = Key::consumer(0xE2);
    pub const PLAY_PAUSE: Key = Key::consumer(0xCD);
    pub const NEXT_TRACK: Key = Key::consumer(0xB5);
    pub const PREV_TRACK: Key = Key::consumer(0xB6);
    pub const STOP: Key = Key::consumer(0xB7);
    pub const BRIGHTNESS_UP: Key = Key::consumer(0x6F);
    pub const BRIGHTNESS_DOWN: Key = Key::consumer(0x70);
}

/// Side-agnostic modifier set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Mods(pub u8);

impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const CTRL: Mods = Mods(1);
    pub const SHIFT: Mods = Mods(2);
    pub const ALT: Mods = Mods(4);
    /// Command on macOS, Windows key on Windows.
    pub const SUPER: Mods = Mods(8);

    pub fn contains(self, o: Mods) -> bool {
        self.0 & o.0 == o.0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for Mods {
    type Output = Mods;
    fn bitor(self, o: Mods) -> Mods {
        Mods(self.0 | o.0)
    }
}

/// Tracks which modifier keys are physically down, left and right separately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModState(pub u8);

impl ModState {
    pub fn update(&mut self, key: Key, down: bool) {
        if let Some(i) = key.modifier_index() {
            if down {
                self.0 |= 1 << i;
            } else {
                self.0 &= !(1 << i);
            }
        }
    }
    pub fn mods(&self) -> Mods {
        let b = self.0;
        let mut m = 0u8;
        if b & 0b0001_0001 != 0 {
            m |= Mods::CTRL.0;
        }
        if b & 0b0010_0010 != 0 {
            m |= Mods::SHIFT.0;
        }
        if b & 0b0100_0100 != 0 {
            m |= Mods::ALT.0;
        }
        if b & 0b1000_1000 != 0 {
            m |= Mods::SUPER.0;
        }
        Mods(m)
    }
    /// Modifier keys currently held, as keys.
    pub fn held(&self) -> Vec<Key> {
        (0..8u16)
            .filter(|i| self.0 & (1 << i) != 0)
            .map(|i| Key::kb(0xE0 + i))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// macOS virtual key codes (kVK_*) <-> HID usage (keyboard page)
// ---------------------------------------------------------------------------

const MAC_TABLE: &[(u16, u16)] = &[
    (0x00, 0x04),
    (0x01, 0x16),
    (0x02, 0x07),
    (0x03, 0x09),
    (0x04, 0x0B),
    (0x05, 0x0A),
    (0x06, 0x1D),
    (0x07, 0x1B),
    (0x08, 0x06),
    (0x09, 0x19),
    (0x0A, 0x64),
    (0x0B, 0x05),
    (0x0C, 0x14),
    (0x0D, 0x1A),
    (0x0E, 0x08),
    (0x0F, 0x15),
    (0x10, 0x1C),
    (0x11, 0x17),
    (0x12, 0x1E),
    (0x13, 0x1F),
    (0x14, 0x20),
    (0x15, 0x21),
    (0x16, 0x23),
    (0x17, 0x22),
    (0x18, 0x2E),
    (0x19, 0x26),
    (0x1A, 0x24),
    (0x1B, 0x2D),
    (0x1C, 0x25),
    (0x1D, 0x27),
    (0x1E, 0x30),
    (0x1F, 0x12),
    (0x20, 0x18),
    (0x21, 0x2F),
    (0x22, 0x0C),
    (0x23, 0x13),
    (0x24, 0x28),
    (0x25, 0x0F),
    (0x26, 0x0D),
    (0x27, 0x34),
    (0x28, 0x0E),
    (0x29, 0x33),
    (0x2A, 0x31),
    (0x2B, 0x36),
    (0x2C, 0x38),
    (0x2D, 0x11),
    (0x2E, 0x10),
    (0x2F, 0x37),
    (0x30, 0x2B),
    (0x31, 0x2C),
    (0x32, 0x35),
    (0x33, 0x2A),
    (0x35, 0x29),
    (0x36, 0xE7),
    (0x37, 0xE3),
    (0x38, 0xE1),
    (0x39, 0x39),
    (0x3A, 0xE2),
    (0x3B, 0xE0),
    (0x3C, 0xE5),
    (0x3D, 0xE6),
    (0x3E, 0xE4),
    (0x40, 0x6C),
    (0x41, 0x63),
    (0x43, 0x55),
    (0x45, 0x57),
    (0x47, 0x53),
    (0x4B, 0x54),
    (0x4C, 0x58),
    (0x4E, 0x56),
    (0x4F, 0x6D),
    (0x50, 0x6E),
    (0x51, 0x67),
    (0x52, 0x62),
    (0x53, 0x59),
    (0x54, 0x5A),
    (0x55, 0x5B),
    (0x56, 0x5C),
    (0x57, 0x5D),
    (0x58, 0x5E),
    (0x59, 0x5F),
    (0x5A, 0x6F),
    (0x5B, 0x60),
    (0x5C, 0x61),
    (0x5D, 0x89),
    (0x5E, 0x87),
    (0x5F, 0x85),
    (0x60, 0x3E),
    (0x61, 0x3F),
    (0x62, 0x40),
    (0x63, 0x3C),
    (0x64, 0x41),
    (0x65, 0x42),
    (0x66, 0x91),
    (0x67, 0x44),
    (0x68, 0x90),
    (0x69, 0x68),
    (0x6A, 0x6B),
    (0x6B, 0x69),
    (0x6D, 0x43),
    (0x6E, 0x65),
    (0x6F, 0x45),
    (0x71, 0x6A),
    (0x72, 0x49),
    (0x73, 0x4A),
    (0x74, 0x4B),
    (0x75, 0x4C),
    (0x76, 0x3D),
    (0x77, 0x4D),
    (0x78, 0x3B),
    (0x79, 0x4E),
    (0x7A, 0x3A),
    (0x7B, 0x50),
    (0x7C, 0x4F),
    (0x7D, 0x51),
    (0x7E, 0x52),
];

/// Extra HID -> mac mappings for keys without a direct Mac equivalent.
const MAC_FALLBACK: &[(u16, u16)] = &[
    (0x46, 0x69), // Print Screen -> F13
    (0x47, 0x6B), // Scroll Lock -> F14
    (0x48, 0x71), // Pause -> F15
    (0x32, 0x2A), // Non-US # -> backslash position
];

/// Media keys reported by macOS as NX_SYSDEFINED (subtype 8) key codes.
const MAC_MEDIA: &[(u16, Key)] = &[
    (0, k::VOLUME_UP),
    (1, k::VOLUME_DOWN),
    (2, k::BRIGHTNESS_UP),
    (3, k::BRIGHTNESS_DOWN),
    (7, k::MUTE),
    (16, k::PLAY_PAUSE),
    (17, k::NEXT_TRACK),
    (18, k::PREV_TRACK),
    (19, k::NEXT_TRACK),
    (20, k::PREV_TRACK),
];

pub fn from_mac(code: u16) -> Option<Key> {
    match code {
        0x48 => return Some(k::VOLUME_UP),
        0x49 => return Some(k::VOLUME_DOWN),
        0x4A => return Some(k::MUTE),
        _ => {}
    }
    MAC_TABLE
        .iter()
        .find(|(m, _)| *m == code)
        .map(|(_, h)| Key::kb(*h))
}

pub fn to_mac(key: Key) -> Option<u16> {
    if key.page() != PAGE_KEYBOARD {
        return None;
    }
    let u = key.usage();
    MAC_TABLE
        .iter()
        .find(|(_, h)| *h == u)
        .map(|(m, _)| *m)
        .or_else(|| MAC_FALLBACK.iter().find(|(h, _)| *h == u).map(|(_, m)| *m))
}

/// macOS NX_SYSDEFINED media key code -> key.
pub fn from_mac_media(code: u16) -> Option<Key> {
    MAC_MEDIA.iter().find(|(c, _)| *c == code).map(|(_, k)| *k)
}

pub fn to_mac_media(key: Key) -> Option<u16> {
    MAC_MEDIA.iter().find(|(_, k2)| *k2 == key).map(|(c, _)| *c)
}

// ---------------------------------------------------------------------------
// Windows scan codes (set 1) <-> HID usage
// ---------------------------------------------------------------------------

/// (HID usage, scan code, extended)
const WIN_TABLE: &[(u16, u16, bool)] = &[
    (0x04, 0x1E, false),
    (0x05, 0x30, false),
    (0x06, 0x2E, false),
    (0x07, 0x20, false),
    (0x08, 0x12, false),
    (0x09, 0x21, false),
    (0x0A, 0x22, false),
    (0x0B, 0x23, false),
    (0x0C, 0x17, false),
    (0x0D, 0x24, false),
    (0x0E, 0x25, false),
    (0x0F, 0x26, false),
    (0x10, 0x32, false),
    (0x11, 0x31, false),
    (0x12, 0x18, false),
    (0x13, 0x19, false),
    (0x14, 0x10, false),
    (0x15, 0x13, false),
    (0x16, 0x1F, false),
    (0x17, 0x14, false),
    (0x18, 0x16, false),
    (0x19, 0x2F, false),
    (0x1A, 0x11, false),
    (0x1B, 0x2D, false),
    (0x1C, 0x15, false),
    (0x1D, 0x2C, false),
    (0x1E, 0x02, false),
    (0x1F, 0x03, false),
    (0x20, 0x04, false),
    (0x21, 0x05, false),
    (0x22, 0x06, false),
    (0x23, 0x07, false),
    (0x24, 0x08, false),
    (0x25, 0x09, false),
    (0x26, 0x0A, false),
    (0x27, 0x0B, false),
    (0x28, 0x1C, false),
    (0x29, 0x01, false),
    (0x2A, 0x0E, false),
    (0x2B, 0x0F, false),
    (0x2C, 0x39, false),
    (0x2D, 0x0C, false),
    (0x2E, 0x0D, false),
    (0x2F, 0x1A, false),
    (0x30, 0x1B, false),
    (0x31, 0x2B, false),
    (0x33, 0x27, false),
    (0x34, 0x28, false),
    (0x35, 0x29, false),
    (0x36, 0x33, false),
    (0x37, 0x34, false),
    (0x38, 0x35, false),
    (0x39, 0x3A, false),
    (0x3A, 0x3B, false),
    (0x3B, 0x3C, false),
    (0x3C, 0x3D, false),
    (0x3D, 0x3E, false),
    (0x3E, 0x3F, false),
    (0x3F, 0x40, false),
    (0x40, 0x41, false),
    (0x41, 0x42, false),
    (0x42, 0x43, false),
    (0x43, 0x44, false),
    (0x44, 0x57, false),
    (0x45, 0x58, false),
    (0x46, 0x37, true),
    (0x47, 0x46, false),
    (0x49, 0x52, true),
    (0x4A, 0x47, true),
    (0x4B, 0x49, true),
    (0x4C, 0x53, true),
    (0x4D, 0x4F, true),
    (0x4E, 0x51, true),
    (0x4F, 0x4D, true),
    (0x50, 0x4B, true),
    (0x51, 0x50, true),
    (0x52, 0x48, true),
    (0x54, 0x35, true),
    (0x55, 0x37, false),
    (0x56, 0x4A, false),
    (0x57, 0x4E, false),
    (0x58, 0x1C, true),
    (0x59, 0x4F, false),
    (0x5A, 0x50, false),
    (0x5B, 0x51, false),
    (0x5C, 0x4B, false),
    (0x5D, 0x4C, false),
    (0x5E, 0x4D, false),
    (0x5F, 0x47, false),
    (0x60, 0x48, false),
    (0x61, 0x49, false),
    (0x62, 0x52, false),
    (0x63, 0x53, false),
    (0x64, 0x56, false),
    (0x65, 0x5D, true),
    (0x67, 0x59, false),
    (0x68, 0x64, false),
    (0x69, 0x65, false),
    (0x6A, 0x66, false),
    (0x6B, 0x67, false),
    (0x6C, 0x68, false),
    (0x6D, 0x69, false),
    (0x6E, 0x6A, false),
    (0x6F, 0x6B, false),
    (0x70, 0x6C, false),
    (0x71, 0x6D, false),
    (0x72, 0x6E, false),
    (0x73, 0x76, false),
    (0x85, 0x7E, false),
    (0x87, 0x73, false),
    (0x88, 0x70, false),
    (0x89, 0x7D, false),
    (0x8A, 0x79, false),
    (0x8B, 0x7B, false),
    (0x90, 0x72, false),
    (0x91, 0x71, false),
    (0xE0, 0x1D, false),
    (0xE1, 0x2A, false),
    (0xE2, 0x38, false),
    (0xE3, 0x5B, true),
    (0xE4, 0x1D, true),
    (0xE5, 0x36, false),
    (0xE6, 0x38, true),
    (0xE7, 0x5C, true),
];

/// Keys that are injected and recognised by virtual-key code on Windows.
/// (key, VK)
const WIN_VK: &[(Key, u16)] = &[
    (k::PAUSE, 0x13),
    (k::NUM_LOCK, 0x90),
    (k::VOLUME_UP, 0xAF),
    (k::VOLUME_DOWN, 0xAE),
    (k::MUTE, 0xAD),
    (k::PLAY_PAUSE, 0xB3),
    (k::NEXT_TRACK, 0xB0),
    (k::PREV_TRACK, 0xB1),
    (k::STOP, 0xB2),
];

/// How to inject a key on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinKey {
    Scan { code: u16, extended: bool },
    Vk(u16),
}

pub fn to_win(key: Key) -> Option<WinKey> {
    if let Some((_, vk)) = WIN_VK.iter().find(|(k2, _)| *k2 == key) {
        return Some(WinKey::Vk(*vk));
    }
    if key.page() != PAGE_KEYBOARD {
        return None;
    }
    let u = if key.usage() == 0x32 {
        0x31
    } else {
        key.usage()
    };
    WIN_TABLE
        .iter()
        .find(|(h, _, _)| *h == u)
        .map(|(_, code, extended)| WinKey::Scan {
            code: *code,
            extended: *extended,
        })
}

/// Translate a Windows low-level keyboard event. `vk` resolves keys whose
/// scan codes are ambiguous (Pause/Num Lock, media keys).
pub fn from_win(scan: u16, extended: bool, vk: u16) -> Option<Key> {
    if let Some((k2, _)) = WIN_VK.iter().find(|(_, v)| *v == vk) {
        return Some(*k2);
    }
    WIN_TABLE
        .iter()
        .find(|(_, code, ext)| *code == scan && *ext == extended)
        .map(|(h, _, _)| Key::kb(*h))
}

// ---------------------------------------------------------------------------
// Key names (for hotkeys and UI)
// ---------------------------------------------------------------------------

fn named_keys() -> Vec<(&'static str, Key)> {
    let mut v: Vec<(&'static str, Key)> = vec![
        ("Enter", Key::kb(0x28)),
        ("Escape", Key::kb(0x29)),
        ("Backspace", Key::kb(0x2A)),
        ("Tab", Key::kb(0x2B)),
        ("Space", Key::kb(0x2C)),
        ("Minus", Key::kb(0x2D)),
        ("Equal", Key::kb(0x2E)),
        ("LeftBracket", Key::kb(0x2F)),
        ("RightBracket", Key::kb(0x30)),
        ("Backslash", Key::kb(0x31)),
        ("Semicolon", Key::kb(0x33)),
        ("Quote", Key::kb(0x34)),
        ("Grave", Key::kb(0x35)),
        ("Comma", Key::kb(0x36)),
        ("Period", Key::kb(0x37)),
        ("Slash", Key::kb(0x38)),
        ("CapsLock", Key::kb(0x39)),
        ("PrintScreen", Key::kb(0x46)),
        ("ScrollLock", Key::kb(0x47)),
        ("Pause", Key::kb(0x48)),
        ("Insert", Key::kb(0x49)),
        ("Home", Key::kb(0x4A)),
        ("PageUp", Key::kb(0x4B)),
        ("Delete", Key::kb(0x4C)),
        ("End", Key::kb(0x4D)),
        ("PageDown", Key::kb(0x4E)),
        ("Right", Key::kb(0x4F)),
        ("Left", Key::kb(0x50)),
        ("Down", Key::kb(0x51)),
        ("Up", Key::kb(0x52)),
        ("Section", Key::kb(0x64)),
    ];
    const LETTERS: [&str; 26] = [
        "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
        "S", "T", "U", "V", "W", "X", "Y", "Z",
    ];
    for (i, n) in LETTERS.iter().enumerate() {
        v.push((n, Key::kb(0x04 + i as u16)));
    }
    const DIGITS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
    for (i, n) in DIGITS.iter().enumerate() {
        v.push((n, Key::kb(0x1E + i as u16)));
    }
    const FKEYS: [&str; 24] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14",
        "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
    ];
    for (i, n) in FKEYS.iter().enumerate() {
        let u = if i < 12 {
            0x3A + i as u16
        } else {
            0x68 + (i as u16 - 12)
        };
        v.push((n, Key::kb(u)));
    }
    v
}

const KEY_ALIASES: &[(&str, &str)] = &[
    ("return", "Enter"),
    ("esc", "Escape"),
    ("del", "Delete"),
    ("pgup", "PageUp"),
    ("pgdn", "PageDown"),
    ("arrowleft", "Left"),
    ("arrowright", "Right"),
    ("arrowup", "Up"),
    ("arrowdown", "Down"),
    ("-", "Minus"),
    ("=", "Equal"),
    ("[", "LeftBracket"),
    ("]", "RightBracket"),
    ("\\", "Backslash"),
    (";", "Semicolon"),
    ("'", "Quote"),
    ("`", "Grave"),
    (",", "Comma"),
    (".", "Period"),
    ("/", "Slash"),
];

pub fn key_name(key: Key) -> String {
    named_keys()
        .into_iter()
        .find(|(_, k2)| *k2 == key)
        .map(|(n, _)| n.to_string())
        .unwrap_or_else(|| format!("0x{:X}", key.0))
}

pub fn key_from_name(name: &str) -> Option<Key> {
    let lower = name.trim().to_ascii_lowercase();
    let canonical = KEY_ALIASES
        .iter()
        .find(|(a, _)| *a == lower)
        .map(|(_, c)| c.to_ascii_lowercase())
        .unwrap_or(lower);
    if let Some(hex) = canonical.strip_prefix("0x") {
        return u32::from_str_radix(hex, 16).ok().map(Key);
    }
    named_keys()
        .into_iter()
        .find(|(n, _)| n.to_ascii_lowercase() == canonical)
        .map(|(_, k2)| k2)
}

// ---------------------------------------------------------------------------
// Hotkeys
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub mods: Mods,
    pub key: Key,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum HotkeyError {
    #[error("empty shortcut")]
    Empty,
    #[error("unknown key `{0}`")]
    UnknownKey(String),
    #[error("a shortcut needs exactly one non-modifier key")]
    NoKey,
}

impl FromStr for Hotkey {
    type Err = HotkeyError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let parts: Vec<&str> = s
            .split('+')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if parts.is_empty() {
            return Err(HotkeyError::Empty);
        }
        let mut mods = Mods::NONE;
        let mut key = None;
        for p in parts {
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "⌃" => mods = mods | Mods::CTRL,
                "shift" | "⇧" => mods = mods | Mods::SHIFT,
                "alt" | "option" | "opt" | "⌥" => mods = mods | Mods::ALT,
                "super" | "cmd" | "command" | "win" | "meta" | "⌘" => mods = mods | Mods::SUPER,
                other => {
                    if key.is_some() {
                        return Err(HotkeyError::NoKey);
                    }
                    key = Some(
                        key_from_name(other)
                            .ok_or_else(|| HotkeyError::UnknownKey(other.to_string()))?,
                    );
                }
            }
        }
        let key = key.ok_or(HotkeyError::NoKey)?;
        if key.is_modifier() {
            return Err(HotkeyError::NoKey);
        }
        Ok(Hotkey { mods, key })
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        if self.mods.contains(Mods::CTRL) {
            parts.push("Ctrl".to_string());
        }
        if self.mods.contains(Mods::ALT) {
            parts.push("Alt".to_string());
        }
        if self.mods.contains(Mods::SHIFT) {
            parts.push("Shift".to_string());
        }
        if self.mods.contains(Mods::SUPER) {
            parts.push("Super".to_string());
        }
        parts.push(key_name(self.key));
        write!(f, "{}", parts.join("+"))
    }
}

// ---------------------------------------------------------------------------
// Modifier remapping applied to keys forwarded to another computer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemapPreset {
    /// Send the physical keys unchanged.
    #[default]
    None,
    /// Swap Command/Windows with Control, so Cmd+C copies on Windows (and
    /// Ctrl+C copies on a Mac when the keyboard is on Windows).
    SwapSuperCtrl,
    /// Use the custom pairs.
    Custom,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyRemap {
    pub preset: RemapPreset,
    /// Custom (from, to) pairs, used when `preset` is `Custom`.
    pub custom: Vec<(Key, Key)>,
}

impl KeyRemap {
    pub fn swap_super_ctrl() -> Self {
        KeyRemap {
            preset: RemapPreset::SwapSuperCtrl,
            custom: vec![],
        }
    }

    pub fn apply(&self, key: Key) -> Key {
        match self.preset {
            RemapPreset::None => key,
            RemapPreset::SwapSuperCtrl => match key {
                k::LGUI => k::LCTRL,
                k::LCTRL => k::LGUI,
                k::RGUI => k::RCTRL,
                k::RCTRL => k::RGUI,
                other => other,
            },
            RemapPreset::Custom => self
                .custom
                .iter()
                .find(|(f, _)| *f == key)
                .map(|(_, t)| *t)
                .unwrap_or(key),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_roundtrip() {
        for (code, usage) in MAC_TABLE {
            let key = from_mac(*code).unwrap();
            assert_eq!(key, Key::kb(*usage));
            assert_eq!(to_mac(key), Some(*code), "usage {usage:#x}");
        }
        assert_eq!(to_mac(k::PRINT_SCREEN), Some(0x69));
    }

    #[test]
    fn win_roundtrip() {
        for (usage, code, ext) in WIN_TABLE {
            let key = Key::kb(*usage);
            assert_eq!(
                to_win(key),
                Some(WinKey::Scan {
                    code: *code,
                    extended: *ext
                })
            );
            // Numpad and nav keys share scan codes, distinguished by `extended`.
            assert_eq!(from_win(*code, *ext, 0), Some(key), "usage {usage:#x}");
        }
        assert_eq!(to_win(k::VOLUME_UP), Some(WinKey::Vk(0xAF)));
        assert_eq!(from_win(0x45, false, 0x13), Some(k::PAUSE));
    }

    #[test]
    fn mac_to_win_letters() {
        // 'A' on mac (0x00) is scan 0x1E on Windows.
        let k2 = from_mac(0x00).unwrap();
        assert_eq!(
            to_win(k2),
            Some(WinKey::Scan {
                code: 0x1E,
                extended: false
            })
        );
        // Left arrow
        let k2 = from_mac(0x7B).unwrap();
        assert_eq!(
            to_win(k2),
            Some(WinKey::Scan {
                code: 0x4B,
                extended: true
            })
        );
    }

    #[test]
    fn modstate() {
        let mut m = ModState::default();
        m.update(k::RCTRL, true);
        m.update(k::LGUI, true);
        assert_eq!(m.mods(), Mods::CTRL | Mods::SUPER);
        m.update(k::RCTRL, false);
        assert_eq!(m.mods(), Mods::SUPER);
        assert_eq!(m.held(), vec![k::LGUI]);
    }

    #[test]
    fn hotkey_parse_and_display() {
        let h: Hotkey = "Ctrl+Alt+Cmd+Right".parse().unwrap();
        assert_eq!(h.mods, Mods::CTRL | Mods::ALT | Mods::SUPER);
        assert_eq!(h.key, k::RIGHT);
        assert_eq!(h.to_string(), "Ctrl+Alt+Super+Right");
        let h2: Hotkey = h.to_string().parse().unwrap();
        assert_eq!(h, h2);
        assert_eq!(
            "ctrl+shift+f5".parse::<Hotkey>().unwrap().key,
            Key::kb(0x3E)
        );
        assert!("Ctrl+Alt".parse::<Hotkey>().is_err());
        assert!("Ctrl+Nope".parse::<Hotkey>().is_err());
        assert_eq!("Super+F13".parse::<Hotkey>().unwrap().key, Key::kb(0x68));
    }

    #[test]
    fn remap() {
        let r = KeyRemap::swap_super_ctrl();
        assert_eq!(r.apply(k::LGUI), k::LCTRL);
        assert_eq!(r.apply(k::LCTRL), k::LGUI);
        assert_eq!(r.apply(k::A), k::A);
        let c = KeyRemap {
            preset: RemapPreset::Custom,
            custom: vec![(k::CAPS_LOCK, k::ESCAPE)],
        };
        assert_eq!(c.apply(k::CAPS_LOCK), k::ESCAPE);
    }
}
