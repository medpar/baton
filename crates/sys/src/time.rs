//! Monotonic milliseconds shared by the hook threads and the engine.

use std::sync::OnceLock;
use std::time::Instant;

fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Milliseconds since the process started using Baton's clock.
pub fn now_ms() -> u64 {
    start().elapsed().as_millis() as u64
}
