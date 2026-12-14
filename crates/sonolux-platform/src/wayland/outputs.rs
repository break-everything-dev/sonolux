//! Wayland output enumeration (`wl_output` + `xdg_output` through sctk).

use smithay_client_toolkit::output::{OutputHandler, OutputInfo as WlOutputInfo, OutputState};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::wl_output::{self, Transform};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::{delegate_output, delegate_registry, registry_handlers};
use sonolux_core::output::OutputInfo;

use crate::error::PlatformError;

/// The parts of an sctk output description we use (sctk's struct is
/// `#[non_exhaustive]`, so tests build this instead).
struct Fields<'a> {
    id: u32,
    name: Option<&'a str>,
    description: Option<&'a str>,
    make: &'a str,
    model: &'a str,
    mode: Option<(i32, i32, i32)>,
    transform: Transform,
    scale_factor: i32,
    logical_position: Option<(i32, i32)>,
    location: (i32, i32),
    logical_size: Option<(i32, i32)>,
}

/// Convert sctk's output description into the shared [`OutputInfo`].
pub(crate) fn convert(info: &WlOutputInfo, primary: bool) -> OutputInfo {
    let mode = info.modes.iter().find(|m| m.current).or_else(|| info.modes.first());
    convert_fields(
        &Fields {
            id: info.id,
            name: info.name.as_deref(),
            description: info.description.as_deref(),
            make: &info.make,
            model: &info.model,
            mode: mode.map(|m| (m.dimensions.0, m.dimensions.1, m.refresh_rate)),
            transform: info.transform,
            scale_factor: info.scale_factor,
            logical_position: info.logical_position,
            location: info.location,
            logical_size: info.logical_size,
        },
        primary,
    )
}

fn convert_fields(f: &Fields<'_>, primary: bool) -> OutputInfo {
    let (mut w, mut h, refresh) = f.mode.unwrap_or((0, 0, 0));
    if matches!(f.transform, Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270)
    {
        std::mem::swap(&mut w, &mut h);
    }
    let (w, h) = (w.max(0) as u32, h.max(0) as u32);
    // Fractional scale shows up as logical size < physical size (xdg-output).
    let scale = match f.logical_size {
        Some((lw, _)) if lw > 0 && w > 0 => f64::from(w) / f64::from(lw),
        _ => f64::from(f.scale_factor.max(1)),
    };
    let (x, y) = f.logical_position.unwrap_or(f.location);
    let description = f.description.map_or_else(|| format!("{} {}", f.make, f.model), str::to_string);
    OutputInfo {
        name: f.name.map_or_else(|| format!("wl-output-{}", f.id), str::to_string),
        description: description.trim().to_string(),
        x,
        y,
        width: w,
        height: h,
        scale,
        refresh_mhz: refresh.max(0) as u32,
        primary,
    }
}

/// Every output of `state`, the first-advertised one flagged primary
/// (Wayland has no primary output; see `OutputInfo::primary`).
pub(crate) fn collect(state: &OutputState) -> Vec<(wl_output::WlOutput, OutputInfo)> {
    let mut list: Vec<(wl_output::WlOutput, WlOutputInfo)> =
        state.outputs().filter_map(|o| state.info(&o).map(|i| (o, i))).collect();
    list.sort_by_key(|(_, i)| i.id);
    list.iter().enumerate().map(|(n, (o, i))| (o.clone(), convert(i, n == 0))).collect()
}

struct ListState {
    registry: RegistryState,
    outputs: OutputState,
}

impl OutputHandler for ListState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ProvidesRegistryState for ListState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_output!(ListState);
delegate_registry!(ListState);

/// List outputs over a short-lived connection.
pub(crate) fn list() -> Result<Vec<OutputInfo>, PlatformError> {
    let conn = Connection::connect_to_env().map_err(PlatformError::wayland)?;
    let (globals, mut queue) = registry_queue_init::<ListState>(&conn).map_err(PlatformError::wayland)?;
    let qh = queue.handle();
    let mut state =
        ListState { registry: RegistryState::new(&globals), outputs: OutputState::new(&globals, &qh) };
    // First roundtrip binds outputs, the second collects their events
    // (and xdg-output's, which needs the wl_output bound first).
    for _ in 0..3 {
        queue.roundtrip(&mut state).map_err(PlatformError::wayland)?;
    }
    Ok(collect(&state.outputs).into_iter().map(|(_, i)| i).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(transform: Transform, logical: Option<(i32, i32)>, scale: i32) -> Fields<'static> {
        Fields {
            id: 7,
            name: Some("DP-2"),
            description: None,
            make: "Make",
            model: "Model",
            mode: Some((2560, 1440, 144_000)),
            transform,
            scale_factor: scale,
            logical_position: Some((1920, 0)),
            location: (0, 0),
            logical_size: logical,
        }
    }

    #[test]
    fn converts_output_info() {
        let o = convert_fields(&fields(Transform::Normal, Some((1706, 960)), 2), true);
        assert_eq!(o.name, "DP-2");
        assert_eq!((o.x, o.y, o.width, o.height), (1920, 0, 2560, 1440));
        assert!((o.scale - 2560.0 / 1706.0).abs() < 1e-9, "fractional scale from xdg-output");
        assert_eq!(o.refresh_mhz, 144_000);
        assert_eq!(o.description, "Make Model");
        let o = convert_fields(&fields(Transform::_90, None, 2), false);
        assert_eq!((o.width, o.height, o.scale), (1440, 2560, 2.0));
        let o =
            convert_fields(&Fields { name: None, mode: None, ..fields(Transform::Normal, None, 1) }, false);
        assert_eq!((o.name.as_str(), o.width), ("wl-output-7", 0));
    }
}
