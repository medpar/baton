//! Injection thread: applies input forwarded by the other computer.
//!
//! Network link readers send [`Input`] straight here, so injection never
//! waits for the engine loop. Consecutive moves are coalesced.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use baton_core::protocol::Input;
use baton_sys::hook::HookShared;

/// Pointer/scroll speed multipliers shared with the engine.
#[derive(Default)]
pub struct Speeds {
    pointer: AtomicU64,
    scroll: AtomicU64,
}

impl Speeds {
    pub fn new(pointer: f64, scroll: f64) -> Arc<Self> {
        let s = Arc::new(Self::default());
        s.set(pointer, scroll);
        s
    }
    pub fn set(&self, pointer: f64, scroll: f64) {
        self.pointer.store(pointer.to_bits(), Ordering::Relaxed);
        self.scroll.store(scroll.to_bits(), Ordering::Relaxed);
    }
    fn pointer(&self) -> f64 {
        f64::from_bits(self.pointer.load(Ordering::Relaxed))
    }
    fn scroll(&self) -> f64 {
        f64::from_bits(self.scroll.load(Ordering::Relaxed))
    }
}

/// Start the injection thread. Without hardware the input is dropped.
pub fn spawn(hardware: bool, speeds: Arc<Speeds>, shared: Arc<HookShared>) -> Sender<Input> {
    let (tx, rx) = channel::<Input>();
    let _ = std::thread::Builder::new()
        .name("baton-inject".into())
        .spawn(move || run(rx, hardware, speeds, shared));
    tx
}

fn run(rx: Receiver<Input>, hardware: bool, speeds: Arc<Speeds>, shared: Arc<HookShared>) {
    let mut inj = if hardware {
        match baton_sys::platform::Injector::new() {
            Ok(i) => Some(i),
            Err(e) => {
                tracing::error!("input injection unavailable: {e}");
                None
            }
        }
    } else {
        None
    };
    #[cfg(windows)]
    let mut helper = baton_sys::platform::helper::HelperClient::default();
    // The helper only types on the sign-in/lock screen; everything else is
    // injected here. Checked at most every 100 ms.
    #[cfg(windows)]
    let mut signin = (std::time::Instant::now(), false);
    let mut pending: Option<Input> = None;
    loop {
        let input = match pending.take() {
            Some(i) => i,
            None => match rx.recv() {
                Ok(i) => i,
                Err(_) => return,
            },
        };
        // Physical modifiers on the other keyboard feed this computer's
        // "hold a key and move to the edge" check; they are not typed.
        match input {
            Input::HeldMods(m) => {
                shared.set_remote_mods(m);
                continue;
            }
            Input::ReleaseAll => shared.set_remote_mods(baton_core::keys::Mods::NONE),
            _ => {}
        }
        let Some(inj) = inj.as_mut() else { continue };
        // With the Windows helper installed, input typed while the sign-in or
        // lock screen is up goes through it (normal apps can't reach that
        // screen). The helper refuses UAC prompts and administrator apps.
        #[cfg(windows)]
        {
            let scaled = match input {
                Input::Move { mut dx, mut dy } => {
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Input::Move { dx: x, dy: y } => {
                                dx += x;
                                dy += y;
                            }
                            other => {
                                pending = Some(other);
                                break;
                            }
                        }
                    }
                    let s = speeds.pointer() as f32;
                    Input::Move {
                        dx: dx * s,
                        dy: dy * s,
                    }
                }
                Input::Wheel { dx, dy } => {
                    let s = speeds.scroll() as f32;
                    Input::Wheel {
                        dx: dx * s,
                        dy: dy * s,
                    }
                }
                other => other,
            };
            if signin.0.elapsed() > std::time::Duration::from_millis(100) {
                signin = (
                    std::time::Instant::now(),
                    baton_sys::platform::screen_locked(),
                );
            }
            if signin.1 && helper.send(&scaled) {
                continue;
            }
            if let Input::Move { dx, dy } = scaled {
                inj.move_rel(dx as f64, dy as f64);
                continue;
            }
            if let Input::Wheel { dx, dy } = scaled {
                inj.wheel(dx as f64, dy as f64);
                continue;
            }
        }
        match input {
            Input::Move { mut dx, mut dy } => {
                // Coalesce queued moves into one event.
                while let Ok(next) = rx.try_recv() {
                    match next {
                        Input::Move { dx: x, dy: y } => {
                            dx += x;
                            dy += y;
                        }
                        other => {
                            pending = Some(other);
                            break;
                        }
                    }
                }
                let s = speeds.pointer();
                inj.move_rel(dx as f64 * s, dy as f64 * s);
            }
            Input::Key { key, down } => inj.key(key, down),
            Input::Button { button, down } => inj.button(button, down),
            Input::Wheel { dx, dy } => {
                let s = speeds.scroll();
                inj.wheel(dx as f64 * s, dy as f64 * s);
            }
            Input::ReleaseAll => inj.release_all(),
            Input::KeepAlive | Input::HeldMods(_) => {}
        }
    }
}
