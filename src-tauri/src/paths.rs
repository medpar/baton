//! Where Baton keeps its files. Matches Tauri's app data directory.

use std::path::PathBuf;

pub const IDENTIFIER: &str = "io.github.medpar.baton";

pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(IDENTIFIER)
}

pub fn log_dir() -> PathBuf {
    data_dir().join("logs")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.toml")
}

pub fn raycast_dir() -> PathBuf {
    data_dir().join("Raycast")
}

#[cfg(unix)]
pub fn socket_path() -> PathBuf {
    data_dir().join("baton.sock")
}
