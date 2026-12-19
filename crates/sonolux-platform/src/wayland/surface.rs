//! Creating layer surfaces and xdg toplevels, and layer-shell geometry.

use smithay_client_toolkit::compositor::Region;
use smithay_client_toolkit::seat::pointer::CursorIcon;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor as LayerAnchor, KeyboardInteractivity, Layer as WlrLayer,
};
use smithay_client_toolkit::shell::xdg::window::WindowDecorations;
use smithay_client_toolkit::shell::WaylandSurface;
use sonolux_core::config::{Anchor, Layer, Mode};
use sonolux_core::output::OutputInfo;

use super::{Role, Surf, WlState};
use crate::error::PlatformError;
use crate::pacing::FrameTimer;
use crate::spec::{anchor_stretch, covers_panels, desktop_size, SurfaceSpec};
use crate::types::{Size, SurfaceId};

impl WlState {
    /// Create the protocol objects for a surface; GL follows its first configure.
    pub(super) fn create(&mut self, id: SurfaceId, spec: SurfaceSpec) -> Result<(), PlatformError> {
        let outputs = self.outputs();
        let target = spec.output.as_deref().and_then(|name| {
            outputs
                .iter()
                .find(|(_, i)| i.name.eq_ignore_ascii_case(name))
                // Names can differ between enumerations; fall back to position.
                .or_else(|| {
                    let want = spec.output_info.as_ref()?;
                    outputs.iter().find(|(_, i)| (i.x, i.y) == (want.x, want.y))
                })
        });
        let mode = spec.mode;
        if mode == Mode::Desktop && spec.output.is_some() && target.is_none() {
            return Err(PlatformError::Unsupported(format!(
                "output {:?} not found",
                spec.output.as_deref().unwrap_or_default()
            )));
        }
        if mode == Mode::Stream {
            return Err(PlatformError::Unsupported("stream instances have no surface".into()));
        }
        let wl_surface = self.compositor.create_surface(&self.qh);
        let (role, scale) = match mode {
            Mode::Desktop => {
                let shell = self.layer_shell.as_ref().ok_or_else(|| {
                    PlatformError::Unsupported("the compositor has no zwlr_layer_shell_v1".into())
                })?;
                let size_from = target.or_else(|| outputs.first()).map(|(_, i)| i);
                let layer = shell.create_layer_surface(
                    &self.qh,
                    wl_surface,
                    wlr_layer(spec.layer),
                    Some(self.compositor_kind.layer_namespace(&spec.instance, spec.layer)),
                    target.map(|(o, _)| o),
                );
                let (anchor, (w, h)) = layer_geometry(&spec, size_from);
                let [mt, mr, mb, ml] = spec.margin;
                layer.set_anchor(anchor);
                layer.set_size(w, h);
                layer.set_margin(mt, mr, mb, ml);
                // 0 keeps clear of panels' reserved space; -1 ignores it.
                layer.set_exclusive_zone(if covers_panels(spec.layer) { -1 } else { 0 });
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                if spec.click_through {
                    // A region with no rectangles: nothing is input-sensitive.
                    let empty = Region::new(&self.compositor).map_err(PlatformError::wayland)?;
                    layer.wl_surface().set_input_region(Some(empty.wl_region()));
                }
                let scale = size_from.map_or(1, |i| i.scale.round().max(1.0) as i32);
                layer.commit();
                (Role::Layer(layer), scale)
            }
            Mode::Window | Mode::Fullscreen | Mode::Stream => {
                let xdg = self
                    .xdg
                    .as_ref()
                    .ok_or_else(|| PlatformError::Unsupported("the compositor has no xdg_wm_base".into()))?;
                let window = xdg.create_window(wl_surface, WindowDecorations::RequestServer, &self.qh);
                window.set_title(spec.title.clone());
                window.set_app_id(self.app_id.clone());
                window.set_min_size(Some((160, 90)));
                if mode == Mode::Fullscreen {
                    window.set_fullscreen(target.map(|(o, _)| o));
                }
                window.commit();
                (Role::Toplevel(window), 1)
            }
        };
        let output_name = target.map(|(_, i)| i.name.clone());
        // Some compositors (sway) send the first toplevel configure without a
        // size or the full-screen state; start full-screen surfaces at the
        // output's size rather than the window default.
        let initial = match (mode, target) {
            (Mode::Fullscreen, Some((_, i))) if i.scale > 0.0 => (
                (f64::from(i.width) / i.scale).round() as u32,
                (f64::from(i.height) / i.scale).round() as u32,
            ),
            _ => spec.window_size,
        };
        let surf = Surf {
            gl: None,
            role,
            mode,
            output: target.map(|(o, _)| o.clone()),
            output_name,
            logical: initial,
            spec,
            scale,
            buffer_scale: scale,
            size: Size::default(),
            configured: false,
            ready: false,
            frame_pending: false,
            force_draw: false,
            idle: false,
            timer: FrameTimer::new(if mode == Mode::Desktop {
                self.desktop_frame_interval
            } else {
                self.frame_interval
            }),
        };
        self.surfaces.insert(id, surf);
        Ok(())
    }

    pub(super) fn set_fullscreen(&mut self, id: SurfaceId, on: bool) {
        let Some(s) = self.surfaces.get(&id) else { return };
        match &s.role {
            Role::Toplevel(w) if on => w.set_fullscreen(s.output.as_ref()),
            Role::Toplevel(w) => w.unset_fullscreen(),
            Role::Layer(_) => tracing::debug!("{id}: desktop surfaces cannot go full-screen"),
        }
    }

    pub(super) fn show_cursor_on(&self, id: SurfaceId) {
        for p in self.pointers.iter().filter(|p| p.focus == Some(id)) {
            let _ = p.pointer.set_cursor(&self.conn, CursorIcon::Default);
        }
    }
}

pub(super) fn wlr_layer(layer: Layer) -> WlrLayer {
    match layer {
        Layer::Background => WlrLayer::Background,
        Layer::Bottom => WlrLayer::Bottom,
        Layer::Top => WlrLayer::Top,
        Layer::Overlay => WlrLayer::Overlay,
    }
}

/// Anchor edges and requested size (0 = stretch between anchored edges).
pub(super) fn layer_geometry(spec: &SurfaceSpec, output: Option<&OutputInfo>) -> (LayerAnchor, (u32, u32)) {
    let (ow, oh) = output
        .map(|o| {
            let s = if o.scale > 0.0 { o.scale } else { 1.0 };
            ((f64::from(o.width) / s).round() as u32, (f64::from(o.height) / s).round() as u32)
        })
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((1920, 1080));
    let (w, h) = desktop_size(spec.anchor, spec.width, spec.height, spec.margin, ow, oh);
    let (sw, sh) = anchor_stretch(spec.anchor);
    let (t, b, l, r) = (LayerAnchor::TOP, LayerAnchor::BOTTOM, LayerAnchor::LEFT, LayerAnchor::RIGHT);
    let anchor = match spec.anchor {
        Anchor::Fill => t | b | l | r,
        Anchor::Top => t | l | r,
        Anchor::Bottom => b | l | r,
        Anchor::Left => l | t | b,
        Anchor::Right => r | t | b,
        Anchor::Center => LayerAnchor::empty(),
        Anchor::TopLeft => t | l,
        Anchor::TopRight => t | r,
        Anchor::BottomLeft => b | l,
        Anchor::BottomRight => b | r,
    };
    (anchor, (if sw { 0 } else { w }, if sh { 0 } else { h }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::config::{Dimension, InstanceConfig};

    fn spec(anchor: Anchor) -> SurfaceSpec {
        let inst = InstanceConfig {
            anchor,
            width: Dimension::Px(300),
            height: Dimension::Percent(50.0),
            ..Default::default()
        };
        SurfaceSpec::from_instance(&inst, None)
    }

    fn output(scale: f64) -> OutputInfo {
        OutputInfo {
            name: "DP-1".into(),
            description: String::new(),
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
            scale,
            refresh_mhz: 60_000,
            primary: true,
        }
    }

    #[test]
    fn layer_anchor_and_size() {
        let o = output(2.0);
        let (a, size) = layer_geometry(&spec(Anchor::Bottom), Some(&o));
        assert_eq!(a, LayerAnchor::BOTTOM | LayerAnchor::LEFT | LayerAnchor::RIGHT);
        assert_eq!(size, (0, 360), "width stretches, 50% of 720 logical");
        let (a, size) = layer_geometry(&spec(Anchor::Center), Some(&o));
        assert_eq!(a, LayerAnchor::empty());
        assert_eq!(size, (300, 360));
        let (a, size) = layer_geometry(&spec(Anchor::Fill), Some(&o));
        assert!(a.contains(LayerAnchor::TOP | LayerAnchor::BOTTOM | LayerAnchor::LEFT | LayerAnchor::RIGHT));
        assert_eq!(size, (0, 0));
        let (a, size) = layer_geometry(&spec(Anchor::Right), None);
        assert_eq!(a, LayerAnchor::RIGHT | LayerAnchor::TOP | LayerAnchor::BOTTOM);
        assert_eq!(size, (300, 0));
    }

    #[test]
    fn layers_map() {
        assert_eq!(wlr_layer(Layer::Bottom), WlrLayer::Bottom);
        assert_eq!(wlr_layer(Layer::Background), WlrLayer::Background);
        assert_eq!(wlr_layer(Layer::Top), WlrLayer::Top);
        assert_eq!(wlr_layer(Layer::Overlay), WlrLayer::Overlay);
    }
}
