//! Stub backend so the crate builds on platforms Baton does not support yet.
#![allow(dead_code, unused_variables)]

use std::sync::Arc;

use baton_core::geometry::{Display, Point};
use baton_core::keys::Key;

use crate::hook::{EventTx, HookShared};
use crate::{MonitorInfo, PermissionKind, Permissions, SysError};

pub struct HookHandle;
impl HookHandle {
    pub fn is_running(&self) -> bool {
        false
    }
    pub fn stop(&mut self) {}
}

pub fn start_hook(shared: Arc<HookShared>, tx: EventTx) -> Result<HookHandle, SysError> {
    Err(SysError::Other("unsupported platform".into()))
}

pub struct Injector;
impl Injector {
    pub fn new() -> Result<Self, SysError> {
        Err(SysError::Other("unsupported platform".into()))
    }
    pub fn key(&mut self, key: Key, down: bool) {}
    pub fn button(&mut self, button: u8, down: bool) {}
    pub fn move_rel(&mut self, dx: f64, dy: f64) {}
    pub fn wheel(&mut self, dx: f64, dy: f64) {}
    pub fn release_all(&mut self) {}
    pub fn warp(&mut self, p: Point) {}
}

pub fn displays() -> Vec<Display> {
    Vec::new()
}
pub fn cursor_pos() -> Option<Point> {
    None
}
pub fn warp_cursor(p: Point) {}
pub fn set_cursor_frozen(frozen: bool) {}
pub fn ddc_monitors() -> Vec<MonitorInfo> {
    Vec::new()
}
pub fn ddc_get_input(monitor: Option<&str>) -> Result<u16, SysError> {
    Err(SysError::Other("unsupported platform".into()))
}
pub fn ddc_set_input(monitor: Option<&str>, input: u16) -> Result<(), SysError> {
    Err(SysError::Other("unsupported platform".into()))
}
pub fn permissions() -> Permissions {
    Permissions::default()
}
pub fn request_permissions() {}
pub fn open_permission_settings(kind: PermissionKind) {}
pub fn set_keep_awake(on: bool) {}
pub fn declare_user_activity() {}
pub fn screen_locked() -> bool {
    false
}
pub fn secure_input_active() -> bool {
    false
}
pub fn computer_name() -> String {
    "Computer".into()
}
pub fn lid_closed() -> bool {
    false
}
pub fn idle_seconds() -> f64 {
    0.0
}
pub fn clipboard_change_count() -> u64 {
    0
}
