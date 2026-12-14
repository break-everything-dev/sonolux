//! Descriptions of monitors ("outputs"), shared by platform, CLI and GUI.

use serde::{Deserialize, Serialize};

/// A monitor as reported by the windowing system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputInfo {
    /// Connector name (e.g. `DP-1`, `HDMI-A-1`, `eDP-1`).
    pub name: String,
    /// Make/model description, if known.
    pub description: String,
    /// Position of the top-left corner in the global logical coordinate space.
    pub x: i32,
    /// Position of the top-left corner in the global logical coordinate space.
    pub y: i32,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// Scale factor (physical / logical).
    pub scale: f64,
    /// Refresh rate in millihertz (0 if unknown).
    pub refresh_mhz: u32,
    /// Whether this is the primary output (X11) or first output (Wayland).
    pub primary: bool,
}

/// Does `selector` (`"all"`, `"primary"` or a connector name) pick `output`?
pub fn selector_matches(selector: &str, output: &OutputInfo) -> bool {
    match selector {
        "all" | "*" => true,
        "primary" => output.primary,
        name => name.eq_ignore_ascii_case(&output.name),
    }
}
