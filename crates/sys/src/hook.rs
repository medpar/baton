//! Platform-independent part of the input hooks.
//!
//! Each OS backend owns a hook thread (a CoreGraphics event tap on macOS, low
//! level hooks on Windows) and feeds every event into a [`HookCore`]. The core
//! decides whether the event is swallowed and forwarded, matches global
//! shortcuts, and runs the edge detector. It never blocks: results go to the
//! engine through an unbounded channel.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use arc_swap::ArcSwap;
use baton_core::edge::{Crossing, EdgeDetector, EdgeParams, EdgeSample};
use baton_core::geometry::{Layout, Point, Side};
use baton_core::keys::{Hotkey, Key, ModState, Mods};
use baton_core::protocol::Input;

use crate::time::now_ms;

#[derive(Debug, Clone, PartialEq)]
pub enum HookEvent {
    /// The pointer crossed an armed edge of this (active) computer.
    Edge(Crossing),
    /// A global shortcut was pressed.
    Hotkey(Hotkey),
    /// Input captured for forwarding to the active computer.
    Input(Input),
    /// The hook stopped (permission revoked, tap disabled for good).
    Stopped(String),
}

pub type EventTx = tokio::sync::mpsc::UnboundedSender<HookEvent>;

/// Settings the engine publishes to the hook thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HookConfig {
    pub layout: Layout,
    /// Sides with a computer next to them.
    pub armed: Vec<Side>,
    pub params: EdgeParams,
    /// Edge switching only while these modifiers are held.
    pub require_modifier: Option<Mods>,
    pub hotkeys: Vec<Hotkey>,
}

/// State shared between the engine and the hook thread. Everything here is
/// lock-free so the hook callback never waits.
pub struct HookShared {
    forward_keyboard: AtomicBool,
    forward_mouse: AtomicBool,
    edges_enabled: AtomicBool,
    config: ArcSwap<HookConfig>,
    generation: AtomicU64,
    disarm: AtomicU64,
    last_local_input_ms: AtomicU64,
    /// Modifiers held on the other computer's keyboard while it types here.
    remote_mods: AtomicU8,
}

impl HookShared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            forward_keyboard: AtomicBool::new(false),
            forward_mouse: AtomicBool::new(false),
            edges_enabled: AtomicBool::new(false),
            config: ArcSwap::from_pointee(HookConfig::default()),
            generation: AtomicU64::new(1),
            disarm: AtomicU64::new(0),
            last_local_input_ms: AtomicU64::new(0),
            remote_mods: AtomicU8::new(0),
        })
    }

    pub fn set_remote_mods(&self, m: Mods) {
        self.remote_mods.store(m.0, Ordering::Release);
    }

    pub fn remote_mods(&self) -> Mods {
        Mods(self.remote_mods.load(Ordering::Acquire))
    }

    pub fn set_config(&self, cfg: HookConfig) {
        self.config.store(Arc::new(cfg));
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn config(&self) -> Arc<HookConfig> {
        self.config.load_full()
    }

    pub fn set_forwarding(&self, keyboard: bool, mouse: bool) {
        self.forward_keyboard.store(keyboard, Ordering::Release);
        self.forward_mouse.store(mouse, Ordering::Release);
    }

    pub fn forwarding(&self) -> (bool, bool) {
        (
            self.forward_keyboard.load(Ordering::Acquire),
            self.forward_mouse.load(Ordering::Acquire),
        )
    }

    pub fn set_edges_enabled(&self, on: bool) {
        self.edges_enabled.store(on, Ordering::Release);
    }

    /// Make the edge detector wait until the pointer leaves the edges.
    pub fn request_disarm(&self) {
        self.disarm.fetch_add(1, Ordering::Release);
    }

    pub fn note_local_input(&self) {
        self.last_local_input_ms.store(now_ms(), Ordering::Relaxed);
    }

    /// Monotonic ms of the last physical (not injected) input seen.
    pub fn last_local_input_ms(&self) -> u64 {
        self.last_local_input_ms.load(Ordering::Relaxed)
    }
}

/// Per-hook-thread state machine.
pub struct HookCore {
    shared: Arc<HookShared>,
    tx: EventTx,
    detector: Option<EdgeDetector>,
    generation: u64,
    disarm_seen: u64,
    hotkeys: Vec<Hotkey>,
    require_modifier: Option<Mods>,
    mods: ModState,
    local_down: HashSet<Key>,
    remote_down: HashSet<Key>,
    hotkey_down: HashSet<Key>,
    buttons: u8,
    buttons_local: u8,
    buttons_remote: u8,
}

impl HookCore {
    pub fn new(shared: Arc<HookShared>, tx: EventTx) -> Self {
        Self {
            shared,
            tx,
            detector: None,
            generation: 0,
            disarm_seen: 0,
            hotkeys: Vec::new(),
            require_modifier: None,
            mods: ModState::default(),
            local_down: HashSet::new(),
            remote_down: HashSet::new(),
            hotkey_down: HashSet::new(),
            buttons: 0,
            buttons_local: 0,
            buttons_remote: 0,
        }
    }

    pub fn shared(&self) -> &Arc<HookShared> {
        &self.shared
    }

    fn send(&self, ev: HookEvent) {
        let _ = self.tx.send(ev);
    }

    fn refresh(&mut self, now: u64) {
        let g = self.shared.generation.load(Ordering::Acquire);
        if g != self.generation {
            self.generation = g;
            let cfg = self.shared.config.load();
            self.hotkeys = cfg.hotkeys.clone();
            self.require_modifier = cfg.require_modifier;
            self.detector = if cfg.armed.is_empty() || cfg.layout.is_empty() {
                None
            } else {
                Some(EdgeDetector::new(
                    &cfg.layout,
                    &cfg.armed,
                    cfg.params,
                    cfg.require_modifier.is_some(),
                ))
            };
        }
        let d = self.shared.disarm.load(Ordering::Acquire);
        if d != self.disarm_seen {
            self.disarm_seen = d;
            if let Some(det) = &mut self.detector {
                det.disarm_until_away(now);
            }
        }
    }

    pub fn mods(&self) -> Mods {
        self.mods.mods()
    }

    /// A key event. `injected` marks events Baton itself synthesized.
    /// Returns `true` when the event must be swallowed.
    pub fn on_key(&mut self, key: Key, down: bool, repeat: bool, injected: bool) -> bool {
        if injected {
            self.mods.update(key, down);
            return false;
        }
        self.refresh(now_ms());
        self.shared.note_local_input();
        let before = self.mods.mods();
        self.mods.update(key, down);
        let forward = self.shared.forward_keyboard.load(Ordering::Acquire);

        if down {
            if self.hotkey_down.contains(&key) {
                return true; // auto-repeat of a shortcut key
            }
            if !key.is_modifier() && !repeat {
                if let Some(h) = self
                    .hotkeys
                    .iter()
                    .find(|h| h.key == key && h.mods == before)
                    .copied()
                {
                    self.hotkey_down.insert(key);
                    self.send(HookEvent::Hotkey(h));
                    return true;
                }
            }
            if forward {
                self.remote_down.insert(key);
                self.send(HookEvent::Input(Input::Key { key, down: true }));
                return true;
            }
            self.local_down.insert(key);
            false
        } else {
            if self.hotkey_down.remove(&key) {
                return true;
            }
            let was_local = self.local_down.remove(&key);
            let was_remote = self.remote_down.remove(&key);
            if was_remote {
                self.send(HookEvent::Input(Input::Key { key, down: false }));
            }
            if was_local {
                return false;
            }
            if was_remote {
                return true;
            }
            if forward {
                self.send(HookEvent::Input(Input::Key { key, down: false }));
                return true;
            }
            false
        }
    }

    /// Pointer movement to `pos` (absolute) by `delta` (raw, may be clamped
    /// away in `pos`). Returns `true` when the event must be swallowed.
    pub fn on_mouse_move(&mut self, pos: Point, delta: (f64, f64), injected: bool) -> bool {
        let now = now_ms();
        self.refresh(now);
        if !injected {
            self.shared.note_local_input();
            if self.shared.forward_mouse.load(Ordering::Acquire) {
                if delta.0 != 0.0 || delta.1 != 0.0 {
                    self.send(HookEvent::Input(Input::Move {
                        dx: delta.0 as f32,
                        dy: delta.1 as f32,
                    }));
                }
                return true;
            }
        }
        if self.shared.edges_enabled.load(Ordering::Acquire) {
            let held = match self.require_modifier {
                Some(m) => self.mods.mods().contains(m) || self.shared.remote_mods().contains(m),
                None => true,
            };
            let buttons_down = self.buttons != 0;
            if let Some(det) = &mut self.detector {
                let sample = EdgeSample {
                    pos,
                    delta: Some(delta),
                    t_ms: now,
                    buttons_down,
                    modifier_held: held,
                };
                if let Some(c) = det.feed(sample) {
                    self.send(HookEvent::Edge(c));
                }
            }
        }
        false
    }

    /// Mouse button `button` (0 left, 1 right, 2 middle, 3 back, 4 forward).
    pub fn on_button(&mut self, button: u8, down: bool, injected: bool) -> bool {
        let bit = 1u8 << button.min(7);
        if down {
            self.buttons |= bit;
        } else {
            self.buttons &= !bit;
        }
        if injected {
            return false;
        }
        self.shared.note_local_input();
        let forward = self.shared.forward_mouse.load(Ordering::Acquire);
        if down {
            if forward {
                self.buttons_remote |= bit;
                self.send(HookEvent::Input(Input::Button { button, down: true }));
                return true;
            }
            self.buttons_local |= bit;
            false
        } else {
            if self.buttons_local & bit != 0 {
                self.buttons_local &= !bit;
                return false;
            }
            if self.buttons_remote & bit != 0 || forward {
                self.buttons_remote &= !bit;
                self.send(HookEvent::Input(Input::Button {
                    button,
                    down: false,
                }));
                return true;
            }
            false
        }
    }

    /// Wheel movement in 1/120 notch units.
    pub fn on_wheel(&mut self, dx: f64, dy: f64, injected: bool) -> bool {
        if injected {
            return false;
        }
        self.shared.note_local_input();
        if self.shared.forward_mouse.load(Ordering::Acquire) {
            self.send(HookEvent::Input(Input::Wheel {
                dx: dx as f32,
                dy: dy as f32,
            }));
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use baton_core::geometry::{Display, Rect};
    use baton_core::keys::k;

    fn setup() -> (
        HookCore,
        tokio::sync::mpsc::UnboundedReceiver<HookEvent>,
        Arc<HookShared>,
    ) {
        let shared = HookShared::new();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (HookCore::new(shared.clone(), tx), rx, shared)
    }

    fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<HookEvent>) -> Vec<HookEvent> {
        let mut v = Vec::new();
        while let Ok(e) = rx.try_recv() {
            v.push(e);
        }
        v
    }

    #[test]
    fn keys_pass_through_when_local() {
        let (mut core, mut rx, _) = setup();
        assert!(!core.on_key(k::A, true, false, false));
        assert!(!core.on_key(k::A, false, false, false));
        assert!(drain(&mut rx).is_empty());
    }

    #[test]
    fn forwarding_swallows_and_releases_locally_pressed_keys_locally() {
        let (mut core, mut rx, shared) = setup();
        assert!(!core.on_key(k::LSHIFT, true, false, false)); // pressed while local
        shared.set_forwarding(true, false);
        assert!(core.on_key(k::A, true, false, false));
        assert!(core.on_key(k::A, false, false, false));
        // Shift was pressed locally: its release goes to the local system.
        assert!(!core.on_key(k::LSHIFT, false, false, false));
        let ev = drain(&mut rx);
        assert_eq!(
            ev,
            vec![
                HookEvent::Input(Input::Key {
                    key: k::A,
                    down: true
                }),
                HookEvent::Input(Input::Key {
                    key: k::A,
                    down: false
                })
            ]
        );
    }

    #[test]
    fn remote_pressed_key_released_after_switching_back() {
        let (mut core, mut rx, shared) = setup();
        shared.set_forwarding(true, false);
        assert!(core.on_key(k::A, true, false, false));
        shared.set_forwarding(false, false);
        // Up still goes to the remote, and is swallowed locally.
        assert!(core.on_key(k::A, false, false, false));
        assert_eq!(drain(&mut rx).len(), 2);
    }

    #[test]
    fn hotkeys_are_swallowed_including_repeat_and_release() {
        let (mut core, mut rx, shared) = setup();
        let hk: Hotkey = "Ctrl+Alt+Super+Right".parse().unwrap();
        shared.set_config(HookConfig {
            hotkeys: vec![hk],
            ..Default::default()
        });
        for m in [k::LCTRL, k::LALT, k::LGUI] {
            assert!(!core.on_key(m, true, false, false));
        }
        assert!(core.on_key(k::RIGHT, true, false, false));
        assert!(core.on_key(k::RIGHT, true, true, false));
        assert!(core.on_key(k::RIGHT, false, false, false));
        assert_eq!(drain(&mut rx), vec![HookEvent::Hotkey(hk)]);
        // Same key without the modifiers is a normal key.
        for m in [k::LCTRL, k::LALT, k::LGUI] {
            core.on_key(m, false, false, false);
        }
        assert!(!core.on_key(k::RIGHT, true, false, false));
    }

    #[test]
    fn edge_crossing_only_when_enabled_and_modifier_gate() {
        let (mut core, mut rx, shared) = setup();
        let layout = Layout::new(vec![Display {
            id: 1,
            rect: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
            primary: true,
            builtin: false,
            name: "x".into(),
        }]);
        shared.set_config(HookConfig {
            layout,
            armed: vec![Side::Right],
            params: EdgeParams {
                cooldown_ms: 0,
                ..EdgeParams::default()
            },
            require_modifier: Some(Mods::CTRL),
            hotkeys: vec![],
        });
        // Disabled: nothing.
        core.on_mouse_move(Point::new(1900.0, 500.0), (5.0, 0.0), false);
        core.on_mouse_move(Point::new(1919.0, 500.0), (5.0, 0.0), false);
        assert!(drain(&mut rx).is_empty());
        shared.set_edges_enabled(true);
        // Approach the edge without the modifier held.
        core.on_mouse_move(Point::new(1500.0, 500.0), (-5.0, 0.0), false);
        core.on_mouse_move(Point::new(1919.0, 500.0), (5.0, 0.0), false);
        assert!(drain(&mut rx).is_empty(), "no ctrl held");
        core.on_key(k::LCTRL, true, false, false);
        core.on_mouse_move(Point::new(1919.0, 500.0), (5.0, 0.0), false);
        let ev = drain(&mut rx);
        assert!(matches!(ev.as_slice(), [HookEvent::Edge(c)] if c.side == Side::Right));
    }

    #[test]
    fn modifier_gate_counts_the_other_keyboards_physical_modifier() {
        // The keyboard is on the Mac, which swaps Ctrl and ⌘ for Windows:
        // holding Ctrl arrives here as the Windows key. The physical Ctrl is
        // reported separately and opens the gate.
        let (mut core, mut rx, shared) = setup();
        let layout = Layout::new(vec![Display {
            id: 1,
            rect: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
            primary: true,
            builtin: true,
            name: "x".into(),
        }]);
        shared.set_config(HookConfig {
            layout,
            armed: vec![Side::Top],
            params: EdgeParams {
                cooldown_ms: 0,
                ..EdgeParams::default()
            },
            require_modifier: Some(Mods::CTRL),
            hotkeys: vec![],
        });
        shared.set_edges_enabled(true);
        core.on_key(k::LGUI, true, false, true); // injected Win
        core.on_mouse_move(Point::new(900.0, 400.0), (0.0, -5.0), false);
        core.on_mouse_move(Point::new(900.0, 0.0), (0.0, -5.0), false);
        assert!(drain(&mut rx).is_empty(), "Win is not the gate key");
        shared.set_remote_mods(Mods::CTRL);
        core.on_mouse_move(Point::new(900.0, 400.0), (0.0, -5.0), false);
        core.on_mouse_move(Point::new(900.0, 0.0), (0.0, -5.0), false);
        let ev = drain(&mut rx);
        assert!(
            matches!(ev.as_slice(), [HookEvent::Edge(c)] if c.side == Side::Top),
            "{ev:?}"
        );
    }

    #[test]
    fn mouse_forwarding() {
        let (mut core, mut rx, shared) = setup();
        shared.set_forwarding(true, true);
        assert!(core.on_mouse_move(Point::new(10.0, 10.0), (3.0, -2.0), false));
        assert!(core.on_button(0, true, false));
        assert!(core.on_wheel(0.0, 120.0, false));
        shared.set_forwarding(false, false);
        assert!(core.on_button(0, false, false), "release follows the press");
        assert!(!core.on_mouse_move(Point::new(10.0, 10.0), (1.0, 0.0), false));
        assert_eq!(drain(&mut rx).len(), 4);
    }
}
