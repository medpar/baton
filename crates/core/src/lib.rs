//! Platform-independent core of Baton.

pub mod config;
pub mod ddc;
pub mod edge;
pub mod geometry;
pub mod hidpp;
pub mod keys;
pub mod protocol;

pub use config::Config;
pub use geometry::{Display, Layout, Point, Rect, Side};
pub use keys::{Hotkey, Key, Mods};
pub use protocol::Os;

pub const APP_NAME: &str = "Baton";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
