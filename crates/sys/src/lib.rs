//! Operating-system integration for Baton.
//!
//! Every backend exposes the same API through [`platform`]:
//!
//! - `start_hook(shared, tx) -> Result<HookHandle, SysError>`: capture input.
//! - `Injector`: synthesize input (`key`, `button`, `move_rel`, `wheel`,
//!   `release_all`, `warp`).
//! - `displays()`, `cursor_pos()`, `warp_cursor(p)`, `set_cursor_frozen(b)`.
//! - `ddc_monitors()`, `ddc_get_input(sel)`, `ddc_set_input(sel, input)`.
//! - `permissions()`, `request_permissions()`, `open_permission_settings(k)`.
//! - `set_keep_awake(b)`, `declare_user_activity()`, `screen_locked()`,
//!   `secure_input_active()`, `computer_name()`, `clipboard_change_count()`.

pub mod clipboard;
pub mod hid;
pub mod hook;
pub mod time;

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub use macos as platform;

#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub use windows as platform;

#[cfg(not(any(target_os = "macos", windows)))]
pub mod unsupported;
#[cfg(not(any(target_os = "macos", windows)))]
pub use unsupported as platform;

#[derive(Debug, thiserror::Error)]
pub enum SysError {
    #[error("permission required: {0}")]
    Permission(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("I/O: {0}")]
    Io(String),
    #[error("{0}")]
    Other(String),
}

/// A monitor reachable over DDC/CI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    pub name: String,
    /// Current input (normalized MCCS code), when readable.
    pub input: Option<u16>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    pub accessibility: bool,
    pub input_monitoring: bool,
    pub post_events: bool,
}

impl Permissions {
    pub fn all_granted(&self) -> bool {
        self.accessibility && self.input_monitoring
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionKind {
    Accessibility,
    InputMonitoring,
    LocalNetwork,
}
