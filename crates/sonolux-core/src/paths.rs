//! XDG locations used by Sonolux.
//!
//! Environment overrides (useful for tests and packaging):
//! `SONOLUX_CONFIG` (config file), `SONOLUX_SOCKET` (IPC socket path).

use std::path::PathBuf;

const APP: &str = "sonolux";

fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", APP)
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}

/// `$XDG_CONFIG_HOME/sonolux`.
pub fn config_dir() -> PathBuf {
    project_dirs().map_or_else(|| home().join(".config").join(APP), |d| d.config_dir().to_owned())
}

/// The config file (`SONOLUX_CONFIG` or `$XDG_CONFIG_HOME/sonolux/config.toml`).
pub fn config_file() -> PathBuf {
    std::env::var_os("SONOLUX_CONFIG").map_or_else(|| config_dir().join("config.toml"), PathBuf::from)
}

/// `$XDG_DATA_HOME/sonolux`.
pub fn data_dir() -> PathBuf {
    project_dirs().map_or_else(|| home().join(".local/share").join(APP), |d| d.data_dir().to_owned())
}

/// Directory for user presets: `$XDG_DATA_HOME/sonolux/presets`.
pub fn user_presets_dir() -> PathBuf {
    data_dir().join("presets")
}

/// `$XDG_CACHE_HOME/sonolux` (thumbnails, compiled-shader cache).
pub fn cache_dir() -> PathBuf {
    project_dirs().map_or_else(|| home().join(".cache").join(APP), |d| d.cache_dir().to_owned())
}

/// The effective user id of this process.
pub fn current_uid() -> u32 {
    // SAFETY: geteuid has no preconditions and cannot fail.
    unsafe { libc::geteuid() }
}

/// Per-user runtime directory: `$XDG_RUNTIME_DIR/sonolux`, or
/// `/tmp/sonolux-$UID` when `XDG_RUNTIME_DIR` is unset. The daemon refuses
/// to use the fallback unless it is a directory owned by this user (see
/// `sonolux::app::ipc_server`), so another user cannot squat it.
pub fn runtime_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join(APP),
        _ => PathBuf::from(format!("/tmp/{APP}-{}", current_uid())),
    }
}

/// The daemon's IPC socket (`SONOLUX_SOCKET` or `<runtime_dir>/sonolux.sock`).
pub fn socket_path() -> PathBuf {
    std::env::var_os("SONOLUX_SOCKET").map_or_else(|| runtime_dir().join("sonolux.sock"), PathBuf::from)
}

/// Where the systemd user unit is installed.
pub fn systemd_user_unit() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from);
    base.join("systemd/user/sonolux.service")
}

/// Where the XDG autostart entry is installed (for sessions without systemd).
pub fn autostart_entry() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from);
    base.join("autostart/sonolux.desktop")
}
