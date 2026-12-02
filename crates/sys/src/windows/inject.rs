//! Synthesizes keyboard and mouse input with SendInput.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use baton_core::geometry::{Layout, Point};
use baton_core::keys::{self, Key, ModState, WinKey, k};
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, MapVirtualKeyW, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, XBUTTON1, XBUTTON2,
};

use super::{DpiScope, INJECT_MAGIC};
use crate::SysError;

const VK_PAUSE: u16 = 0x13;
/// Unassigned virtual key tapped before releasing Win/Alt, so Windows does
/// not treat their release as a lone press (Start menu, menu bar).
const VK_MASK: u16 = 0xE8;

fn key_input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: INJECT_MAGIC,
            },
        },
    }
}

fn mouse_input(dx: i32, dy: i32, data: u32, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: INJECT_MAGIC,
            },
        },
    }
}

fn send(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    // SAFETY: `inputs` is a valid array of INPUT structures of the given size.
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
}

pub struct Injector {
    held: ModState,
    /// While a Windows key is held: where the pointer was when it went down,
    /// and whether another key was pressed since.
    win_hold: Option<(Point, bool)>,
    keys_down: HashSet<Key>,
    buttons: u8,
    layout: Layout,
    layout_at: Instant,
    /// Sub-pixel movement carried over between moves.
    frac: (f64, f64),
    wheel_acc: (f64, f64),
}

impl Injector {
    pub fn new() -> Result<Self, SysError> {
        Ok(Self {
            held: ModState::default(),
            win_hold: None,
            keys_down: HashSet::new(),
            buttons: 0,
            layout: Layout::new(super::displays()),
            layout_at: Instant::now(),
            frac: (0.0, 0.0),
            wheel_acc: (0.0, 0.0),
        })
    }

    fn layout(&mut self) -> &Layout {
        if self.layout_at.elapsed() > Duration::from_secs(2) || self.layout.is_empty() {
            self.layout = Layout::new(super::displays());
            self.layout_at = Instant::now();
        }
        &self.layout
    }

    pub fn key(&mut self, key: Key, down: bool) {
        let Some(wk) = keys::to_win(key) else { return };
        // Holding the Windows key while moving the mouse (e.g. Ctrl on a Mac
        // keyboard, sent as Win, held to switch at an edge) must not open the
        // Start menu on release: tap a no-op key first, as Windows itself
        // does for Win+drag.
        if matches!(key, k::LGUI | k::RGUI) {
            if down {
                if self.win_hold.is_none() {
                    let at = super::cursor_pos().unwrap_or(Point::new(0.0, 0.0));
                    self.win_hold = Some((at, false));
                }
            } else if let Some((at, other_key)) = self.win_hold.take() {
                let now = super::cursor_pos().unwrap_or(at);
                let moved = (now.x - at.x).abs() + (now.y - at.y).abs() > 24.0;
                if moved && !other_key {
                    send(&[
                        key_input(VK_MASK, 0, 0),
                        key_input(VK_MASK, 0, KEYEVENTF_KEYUP),
                    ]);
                }
            }
        } else if down && let Some((_, other)) = self.win_hold.as_mut() {
            *other = true;
        }
        self.held.update(key, down);
        if down {
            self.keys_down.insert(key);
        } else {
            self.keys_down.remove(&key);
        }
        let up = if down { 0 } else { KEYEVENTF_KEYUP };
        let input = match wk {
            WinKey::Scan { code, extended } => {
                let ext = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
                key_input(0, code, KEYEVENTF_SCANCODE | ext | up)
            }
            WinKey::Vk(vk) => {
                // SAFETY: pure table lookup in user32.
                let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
                let ext = if vk == VK_PAUSE {
                    0
                } else {
                    KEYEVENTF_EXTENDEDKEY
                };
                key_input(vk, scan, ext | up)
            }
        };
        send(&[input]);
    }

    pub fn move_rel(&mut self, dx: f64, dy: f64) {
        let _dpi = DpiScope::enter();
        self.frac.0 += dx;
        self.frac.1 += dy;
        let ix = self.frac.0.trunc();
        let iy = self.frac.1.trunc();
        self.frac.0 -= ix;
        self.frac.1 -= iy;
        if ix == 0.0 && iy == 0.0 {
            return;
        }
        let mut cur = POINT { x: 0, y: 0 };
        // SAFETY: plain query into a local.
        if unsafe { GetCursorPos(&mut cur) } == 0 {
            return;
        }
        let target = self
            .layout()
            .clamp(Point::new(cur.x as f64 + ix, cur.y as f64 + iy));
        move_abs(target);
    }

    pub fn button(&mut self, button: u8, down: bool) {
        let (flags, data) = match (button, down) {
            (0, true) => (MOUSEEVENTF_LEFTDOWN, 0),
            (0, false) => (MOUSEEVENTF_LEFTUP, 0),
            (1, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            (1, false) => (MOUSEEVENTF_RIGHTUP, 0),
            (2, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (2, false) => (MOUSEEVENTF_MIDDLEUP, 0),
            (3, d) => (
                if d {
                    MOUSEEVENTF_XDOWN
                } else {
                    MOUSEEVENTF_XUP
                },
                XBUTTON1 as u32,
            ),
            (4, d) => (
                if d {
                    MOUSEEVENTF_XDOWN
                } else {
                    MOUSEEVENTF_XUP
                },
                XBUTTON2 as u32,
            ),
            _ => return,
        };
        let bit = 1u8 << button;
        if down {
            self.buttons |= bit;
        } else {
            self.buttons &= !bit;
        }
        send(&[mouse_input(0, 0, data, flags)]);
    }

    /// Wheel movement in 1/120 notch units; positive `dy` scrolls up,
    /// positive `dx` scrolls right.
    pub fn wheel(&mut self, dx: f64, dy: f64) {
        self.wheel_acc.0 += dx;
        self.wheel_acc.1 += dy;
        let wx = self.wheel_acc.0.trunc();
        let wy = self.wheel_acc.1.trunc();
        self.wheel_acc.0 -= wx;
        self.wheel_acc.1 -= wy;
        let mut v = Vec::with_capacity(2);
        if wy != 0.0 {
            v.push(mouse_input(0, 0, wy as i32 as u32, MOUSEEVENTF_WHEEL));
        }
        if wx != 0.0 {
            v.push(mouse_input(0, 0, wx as i32 as u32, MOUSEEVENTF_HWHEEL));
        }
        send(&v);
    }

    pub fn release_all(&mut self) {
        let lone_menu_key = self
            .held
            .held()
            .iter()
            .any(|key| matches!(*key, k::LGUI | k::RGUI | k::LALT | k::RALT));
        if lone_menu_key {
            send(&[
                key_input(VK_MASK, 0, 0),
                key_input(VK_MASK, 0, KEYEVENTF_KEYUP),
            ]);
        }
        let keys: Vec<Key> = self.keys_down.iter().copied().collect();
        for key in keys {
            self.key(key, false);
        }
        for b in 0..5u8 {
            if self.buttons & (1 << b) != 0 {
                self.button(b, false);
            }
        }
        self.held = ModState::default();
        self.win_hold = None;
        self.buttons = 0;
    }

    pub fn warp(&mut self, p: Point) {
        super::warp_cursor(p);
        self.frac = (0.0, 0.0);
    }
}

/// Absolute move over the whole virtual desktop (call inside a DpiScope).
fn move_abs(p: Point) {
    // SAFETY: plain metric queries.
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if vw <= 1 || vh <= 1 {
        return;
    }
    let nx = (((p.x - vx as f64) * 65535.0) / (vw - 1) as f64)
        .round()
        .clamp(0.0, 65535.0) as i32;
    let ny = (((p.y - vy as f64) * 65535.0) / (vh - 1) as f64)
        .round()
        .clamp(0.0, 65535.0) as i32;
    send(&[mouse_input(
        nx,
        ny,
        0,
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
    )]);
}
