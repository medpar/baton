//! Injection thread: applies input forwarded by the other computer.
//!
//! Network link readers send [`Input`] straight here, so injection never
//! waits for the engine loop. Consecutive moves are coalesced.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use baton_core::protocol::Input;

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
pub fn spawn(hardware: bool, speeds: Arc<Speeds>) -> Sender<Input> {
    let (tx, rx) = channel::<Input>();
    let _ = std::thread::Builder::new()
        .name("baton-inject".into())
        .spawn(move || run(rx, hardware, speeds));
    tx
}

fn run(rx: Receiver<Input>, hardware: bool, speeds: Arc<Speeds>) {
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
    let mut pending: Option<Input> = None;
    loop {
        let input = match pending.take() {
            Some(i) => i,
            None => match rx.recv() {
                Ok(i) => i,
                Err(_) => return,
            },
        };
        let Some(inj) = inj.as_mut() else { continue };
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
            Input::KeepAlive => {}
        }
    }
}
