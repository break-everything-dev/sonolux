//! `sonolux render`: deterministic offline rendering.

use anyhow::{bail, Result};

use crate::cli::{GlobalArgs, RenderArgs};

/// Run `sonolux render`.
pub fn run(_global: &GlobalArgs, _args: &RenderArgs) -> Result<()> {
    // TODO(render): implement with `sonolux_render::OfflineRenderer` and
    // `sonolux_audio::{decode_file, Analyzer}` once both crates have landed.
    bail!("offline rendering is not available in this build yet")
}
