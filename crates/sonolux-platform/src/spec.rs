//! What a surface should look like ([`SurfaceSpec`]) and desktop-mode geometry.

use sonolux_core::config::{Anchor, Dimension, InstanceConfig, Layer, Mode, X11WindowType};
use sonolux_core::output::{selector_matches, OutputInfo};

/// Default logical size of a window-mode surface.
pub const DEFAULT_WINDOW_SIZE: (u32, u32) = (960, 540);

/// Everything a backend needs to create one surface.
///
/// Usually built with [`SurfaceSpec::for_instance`]; all fields are public so
/// the app (or a test) can tweak them.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceSpec {
    /// Name of the instance this surface belongs to (reported back in
    /// [`crate::SurfaceContext::instance`]).
    pub instance: String,
    /// Presentation mode.
    pub mode: Mode,
    /// Connector name of the output to use (`None`: let the compositor/WM choose).
    pub output: Option<String>,
    /// The output as it was known when the spec was built (used to resolve
    /// percentages and as a fallback when connector names differ, e.g. under
    /// XWayland).
    pub output_info: Option<OutputInfo>,
    /// Desktop mode: stacking layer.
    pub layer: Layer,
    /// Desktop mode: placement on the output.
    pub anchor: Anchor,
    /// Desktop mode: width (ignored for full-width anchors).
    pub width: Dimension,
    /// Desktop mode: height (ignored for full-height anchors).
    pub height: Dimension,
    /// Desktop mode: margins in logical pixels, `[top, right, bottom, left]`.
    pub margin: [i32; 4],
    /// Desktop mode: let pointer input pass through (empty input region).
    pub click_through: bool,
    /// Desktop mode on X11: window type strategy.
    pub x11_window_type: X11WindowType,
    /// Window mode: initial logical size.
    pub window_size: (u32, u32),
    /// Window title (window and full-screen modes; also set on desktop windows
    /// so tools like `xprop`/`wmctrl` can identify them).
    pub title: String,
}

impl SurfaceSpec {
    /// One spec for `instance` on `output` (or on a compositor-chosen output).
    pub fn from_instance(instance: &InstanceConfig, output: Option<&OutputInfo>) -> Self {
        Self {
            instance: instance.name.clone(),
            mode: instance.mode,
            output: output.map(|o| o.name.clone()),
            output_info: output.cloned(),
            layer: instance.layer,
            anchor: instance.anchor,
            width: instance.width,
            height: instance.height,
            margin: instance.margin,
            click_through: instance.click_through,
            x11_window_type: instance.x11_window_type,
            window_size: DEFAULT_WINDOW_SIZE,
            title: format!("Sonolux ({})", instance.name),
        }
    }

    /// The surfaces an instance needs, honouring its output selector
    /// (`"all"`, `"primary"` or a connector name):
    ///
    /// * **desktop**: one surface per selected output. If no output matches
    ///   (e.g. the monitor is unplugged) the result is empty; output hotplug
    ///   ([`crate::AppHandler::outputs_changed`]) is the moment to try again.
    ///   If `outputs` is empty (enumeration unavailable) a single surface on
    ///   a compositor-chosen output is returned.
    /// * **fullscreen**: one surface per selected output (so `"all"` really
    ///   covers every monitor; pass `"primary"` for a single one). With no
    ///   match, one surface on a compositor-chosen output.
    /// * **window**: exactly one surface, placed on the first selected output
    ///   (primary preferred) or wherever the window manager wants.
    /// * **stream**: none (the application renders it without a window).
    pub fn for_instance(instance: &InstanceConfig, outputs: &[OutputInfo]) -> Vec<Self> {
        let mut selected: Vec<&OutputInfo> =
            outputs.iter().filter(|o| selector_matches(&instance.output, o)).collect();
        // Primary first so "window" and fallbacks pick it.
        selected.sort_by_key(|o| !o.primary);
        match instance.mode {
            Mode::Desktop => {
                if outputs.is_empty() {
                    vec![Self::from_instance(instance, None)]
                } else {
                    selected.into_iter().map(|o| Self::from_instance(instance, Some(o))).collect()
                }
            }
            Mode::Fullscreen => {
                if selected.is_empty() {
                    vec![Self::from_instance(instance, None)]
                } else {
                    selected.into_iter().map(|o| Self::from_instance(instance, Some(o))).collect()
                }
            }
            Mode::Window => vec![Self::from_instance(instance, selected.first().copied())],
            Mode::Stream => Vec::new(),
        }
    }

    /// Whether the surface is transparent (desktop mode) or opaque.
    pub fn transparent(&self) -> bool {
        self.mode == Mode::Desktop
    }
}

/// An axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl Rect {
    /// Construct a rectangle.
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }

    /// Does the rectangle contain the point?
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.width)
            && i64::from(py) < i64::from(self.y) + i64::from(self.height)
    }

    /// Centre point (rounded down).
    pub fn center(&self) -> (i32, i32) {
        (self.x + (self.width / 2) as i32, self.y + (self.height / 2) as i32)
    }

    /// Scale every component (e.g. logical to physical pixels).
    pub fn scaled(&self, factor: f64) -> Self {
        let s = |v: f64| v.round();
        Self {
            x: s(f64::from(self.x) * factor) as i32,
            y: s(f64::from(self.y) * factor) as i32,
            width: (s(f64::from(self.width) * factor) as u32).max(1),
            height: (s(f64::from(self.height) * factor) as u32).max(1),
        }
    }
}

/// Whether a desktop surface on `layer` ignores the space panels reserve
/// (taskbars, docks) and is placed against the edges of the whole output.
///
/// Only `overlay` does: it exists to stay above full-screen video and games,
/// which hide the panels anyway, and a glow or strip that stopped where the
/// taskbar would be would float above the bottom of the film. On `top` a
/// visualizer keeps clear of panels, as windows do; under the windows the
/// panels cover it either way.
pub(crate) fn covers_panels(layer: Layer) -> bool {
    matches!(layer, Layer::Overlay)
}

/// Which dimensions an anchor stretches over the whole output (minus margins).
pub(crate) fn anchor_stretch(anchor: Anchor) -> (bool, bool) {
    match anchor {
        Anchor::Fill => (true, true),
        Anchor::Top | Anchor::Bottom => (true, false),
        Anchor::Left | Anchor::Right => (false, true),
        _ => (false, false),
    }
}

/// Resolve a desktop-mode size (logical pixels) on an output of logical size
/// `out_w` x `out_h`. Stretched dimensions take the full length minus margins.
pub(crate) fn desktop_size(
    anchor: Anchor,
    width: Dimension,
    height: Dimension,
    margin: [i32; 4],
    out_w: u32,
    out_h: u32,
) -> (u32, u32) {
    let [mt, mr, mb, ml] = margin;
    let avail_w = (i64::from(out_w) - i64::from(ml) - i64::from(mr)).max(1) as u32;
    let avail_h = (i64::from(out_h) - i64::from(mt) - i64::from(mb)).max(1) as u32;
    let (sw, sh) = anchor_stretch(anchor);
    let w = if sw { avail_w } else { width.resolve(out_w).clamp(1, avail_w) };
    let h = if sh { avail_h } else { height.resolve(out_h).clamp(1, avail_h) };
    (w, h)
}

/// Where a desktop-mode surface goes on an output, in the output's coordinate
/// space (logical pixels on Wayland; X11 uses the same maths on pixels).
///
/// Mirrors layer-shell semantics so X11 and Wayland place instances
/// identically: margins apply to anchored edges; a centred surface is offset
/// by half the difference of opposing margins.
pub fn desktop_rect(
    anchor: Anchor,
    width: Dimension,
    height: Dimension,
    margin: [i32; 4],
    output: Rect,
) -> Rect {
    let [mt, mr, mb, ml] = margin;
    let (w, h) = desktop_size(anchor, width, height, margin, output.width, output.height);
    let (wi, hi) = (w as i32, h as i32);
    let (ow, oh) = (output.width as i32, output.height as i32);
    let left = output.x + ml;
    let right = output.x + ow - mr - wi;
    let hcenter = output.x + (ow - wi) / 2 + (ml - mr) / 2;
    let top = output.y + mt;
    let bottom = output.y + oh - mb - hi;
    let vcenter = output.y + (oh - hi) / 2 + (mt - mb) / 2;
    let (x, y) = match anchor {
        Anchor::Fill | Anchor::TopLeft => (left, top),
        Anchor::Top => (left, top),
        Anchor::Bottom => (left, bottom),
        Anchor::Left => (left, top),
        Anchor::Right => (right, top),
        Anchor::Center => (hcenter, vcenter),
        Anchor::TopRight => (right, top),
        Anchor::BottomLeft => (left, bottom),
        Anchor::BottomRight => (right, bottom),
    };
    Rect::new(x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(name: &str, primary: bool, x: i32) -> OutputInfo {
        OutputInfo {
            name: name.into(),
            description: String::new(),
            x,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
            refresh_mhz: 60_000,
            primary,
        }
    }

    #[test]
    fn desktop_one_surface_per_selected_output() {
        let outputs = [out("DP-1", false, 0), out("HDMI-A-1", true, 1920)];
        let inst = InstanceConfig::default();
        let specs = SurfaceSpec::for_instance(&inst, &outputs);
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].output.as_deref(), Some("HDMI-A-1"), "primary first");

        let inst = InstanceConfig { output: "primary".into(), ..InstanceConfig::default() };
        let specs = SurfaceSpec::for_instance(&inst, &outputs);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].output.as_deref(), Some("HDMI-A-1"));

        let inst = InstanceConfig { output: "dp-1".into(), ..InstanceConfig::default() };
        let specs = SurfaceSpec::for_instance(&inst, &outputs);
        assert_eq!(specs[0].output.as_deref(), Some("DP-1"), "names match case-insensitively");

        let inst = InstanceConfig { output: "VGA-9".into(), ..InstanceConfig::default() };
        assert!(SurfaceSpec::for_instance(&inst, &outputs).is_empty(), "missing output: nothing");
        assert_eq!(SurfaceSpec::for_instance(&inst, &[]).len(), 1, "unknown outputs: one surface");
    }

    #[test]
    fn window_and_fullscreen_selection() {
        let outputs = [out("DP-1", false, 0), out("HDMI-A-1", true, 1920)];
        let win = InstanceConfig { mode: Mode::Window, ..InstanceConfig::default() };
        let specs = SurfaceSpec::for_instance(&win, &outputs);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].output.as_deref(), Some("HDMI-A-1"));
        assert!(!specs[0].transparent());

        let fs = InstanceConfig { mode: Mode::Fullscreen, ..InstanceConfig::default() };
        assert_eq!(SurfaceSpec::for_instance(&fs, &outputs).len(), 2);
        let fs1 = InstanceConfig { output: "nope".into(), ..fs };
        let specs = SurfaceSpec::for_instance(&fs1, &outputs);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].output, None, "unknown output: compositor's choice");
    }

    #[test]
    fn rect_bottom_bar() {
        let o = Rect::new(1920, 0, 1920, 1080);
        let r = desktop_rect(Anchor::Bottom, Dimension::Full, Dimension::Percent(35.0), [0; 4], o);
        assert_eq!(r, Rect::new(1920, 1080 - 378, 1920, 378));
        let r = desktop_rect(Anchor::Bottom, Dimension::Px(10), Dimension::Px(200), [0, 10, 20, 30], o);
        assert_eq!(r, Rect::new(1920 + 30, 1080 - 20 - 200, 1920 - 40, 200), "width ignored, margins");
    }

    #[test]
    fn rect_corners_and_center() {
        let o = Rect::new(0, 0, 1000, 500);
        let (w, h) = (Dimension::Px(100), Dimension::Px(50));
        assert_eq!(desktop_rect(Anchor::TopLeft, w, h, [5, 0, 0, 7], o), Rect::new(7, 5, 100, 50));
        assert_eq!(desktop_rect(Anchor::BottomRight, w, h, [0, 7, 5, 0], o), Rect::new(893, 445, 100, 50));
        assert_eq!(desktop_rect(Anchor::Center, w, h, [0; 4], o), Rect::new(450, 225, 100, 50));
        assert_eq!(desktop_rect(Anchor::Fill, w, h, [10; 4], o), Rect::new(10, 10, 980, 480));
        assert_eq!(desktop_rect(Anchor::Right, w, h, [0; 4], o), Rect::new(900, 0, 100, 500));
    }

    #[test]
    fn rect_never_degenerates() {
        let o = Rect::new(0, 0, 100, 100);
        let r = desktop_rect(Anchor::Fill, Dimension::Full, Dimension::Full, [80, 80, 80, 80], o);
        assert!(r.width >= 1 && r.height >= 1);
        let r = desktop_rect(Anchor::Center, Dimension::Px(5000), Dimension::Px(0), [0; 4], o);
        assert_eq!((r.width, r.height), (100, 1));
    }

    #[test]
    fn rect_helpers() {
        let r = Rect::new(10, 10, 100, 50);
        assert!(r.contains(10, 10) && r.contains(109, 59) && !r.contains(110, 30));
        assert_eq!(r.center(), (60, 35));
        assert_eq!(r.scaled(2.0), Rect::new(20, 20, 200, 100));
    }
}
