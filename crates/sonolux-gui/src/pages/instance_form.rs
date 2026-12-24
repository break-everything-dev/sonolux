//! The form that adds a desktop instance or edits a running one: its
//! fields, and how they turn into an [`InstanceConfig`]. Drawn by
//! `instances.rs`.

use sonolux_core::config::{Anchor, Dimension, InstanceConfig, Layer, Mode};

/// The add-instance form, also used to edit a running desktop instance.
#[derive(Debug, Clone, PartialEq)]
pub struct NewInstance {
    /// Unique name.
    pub name: String,
    /// `all`, `primary` or a connector.
    pub output: String,
    /// Placement.
    pub anchor: Anchor,
    /// Thickness for edges, in percent of the screen.
    pub thickness: f32,
    /// Width for corners and centre, percent.
    pub width: f32,
    /// Height for corners and centre, percent.
    pub height: f32,
    /// Stacking.
    pub layer: Layer,
    /// Opacity 0..1.
    pub opacity: f32,
    /// Dark halo behind the visuals, 0..1 (for light wallpapers).
    pub backdrop: f32,
    /// Clicks pass through.
    pub click_through: bool,
    /// Distance from the screen's edges in pixels: top, right, bottom, left.
    pub margin: [i32; 4],
    /// Also show visualizations with a background of their own.
    pub allow_opaque: bool,
    /// Save to the config so it starts with Sonolux.
    pub keep: bool,
    /// Validation message.
    pub error: Option<String>,
    /// Editing a running instance (`None` when adding one).
    pub editing: Option<Box<Editing>>,
}

/// Where an edit started from.
#[derive(Debug, Clone, PartialEq)]
pub struct Editing {
    /// The instance's settings in effect when the form opened.
    pub original: InstanceConfig,
    /// The size fields as they opened (anchor, thickness, width, height).
    /// While they are unchanged the original sizes are kept exactly, so a
    /// size in pixels is not rounded to a percentage.
    pub opened_as: (Anchor, f32, f32, f32),
}

impl NewInstance {
    /// Defaults with a name not in `taken`.
    pub fn new(taken: &[&str]) -> Self {
        let name = (1..)
            .map(|n| if n == 1 { "desktop".to_owned() } else { format!("desktop-{n}") })
            .find(|n| !taken.contains(&n.as_str()))
            .unwrap_or_else(|| "desktop-new".to_owned());
        Self {
            name,
            output: "all".into(),
            anchor: Anchor::Bottom,
            thickness: 35.0,
            width: 40.0,
            height: 40.0,
            layer: Layer::Top,
            opacity: 1.0,
            backdrop: 0.0,
            click_through: true,
            margin: [0; 4],
            allow_opaque: false,
            keep: true,
            error: None,
            editing: None,
        }
    }

    /// A form to edit a running instance with settings `cfg`. `saved`: the
    /// config file has it. `output_size`: the logical size of its screen,
    /// to show pixel sizes as percentages.
    pub fn edit(cfg: &InstanceConfig, saved: bool, output_size: Option<(f32, f32)>) -> Self {
        let pct = |d: Dimension, len: Option<f32>, fallback: f32| -> f32 {
            let p = match d {
                Dimension::Percent(p) => p,
                Dimension::Full => 100.0,
                Dimension::Px(px) => len.filter(|l| *l > 0.0).map_or(fallback, |l| px as f32 / l * 100.0),
            };
            if p.is_finite() {
                (p.clamp(5.0, 100.0) * 10.0).round() / 10.0
            } else {
                fallback
            }
        };
        let (ow, oh) = (output_size.map(|s| s.0), output_size.map(|s| s.1));
        let mut form = Self { name: cfg.name.clone(), ..Self::new(&[]) };
        match cfg.anchor {
            Anchor::Fill => {}
            Anchor::Top | Anchor::Bottom => form.thickness = pct(cfg.height, oh, 35.0),
            Anchor::Left | Anchor::Right => form.thickness = pct(cfg.width, ow, 35.0),
            _ => {
                form.width = pct(cfg.width, ow, 40.0);
                form.height = pct(cfg.height, oh, 40.0);
            }
        }
        form.output.clone_from(&cfg.output);
        form.anchor = cfg.anchor;
        form.layer = cfg.layer;
        form.opacity = if cfg.opacity.is_finite() { cfg.opacity.clamp(0.05, 1.0) } else { 1.0 };
        form.backdrop = if cfg.backdrop.is_finite() { cfg.backdrop.clamp(0.0, 1.0) } else { 0.0 };
        form.click_through = cfg.click_through;
        form.margin = cfg.margin;
        form.allow_opaque = cfg.allow_opaque_presets;
        form.keep = saved;
        form.editing = Some(Box::new(Editing {
            original: cfg.clone(),
            opened_as: (form.anchor, form.thickness, form.width, form.height),
        }));
        form
    }

    /// Put the form's fields into `cfg`, leaving everything else (preset,
    /// picture, parameters...) as it is.
    pub fn apply_to(&self, cfg: &mut InstanceConfig) {
        cfg.output.clone_from(&self.output);
        cfg.layer = self.layer;
        cfg.opacity = self.opacity;
        cfg.backdrop = self.backdrop;
        cfg.click_through = self.click_through;
        cfg.margin = self.margin;
        cfg.allow_opaque_presets = self.allow_opaque;
        let untouched = self.editing.as_ref().is_some_and(|e| {
            e.opened_as == (self.anchor, self.thickness, self.width, self.height) && cfg.anchor == self.anchor
        });
        if !untouched {
            let (width, height) = self.sizes();
            cfg.width = width;
            cfg.height = height;
        }
        cfg.anchor = self.anchor;
    }

    /// Width and height for the anchor, from the sliders.
    fn sizes(&self) -> (Dimension, Dimension) {
        let pct = |p: f32| Dimension::Percent((p.clamp(5.0, 100.0) * 10.0).round() / 10.0);
        match self.anchor {
            Anchor::Fill => (Dimension::Full, Dimension::Full),
            Anchor::Top | Anchor::Bottom => (Dimension::Full, pct(self.thickness)),
            Anchor::Left | Anchor::Right => (pct(self.thickness), Dimension::Full),
            _ => (pct(self.width), pct(self.height)),
        }
    }

    /// Check the name (an edit keeps its name, so there is nothing to check).
    pub fn validate(&self, taken: &[&str]) -> Result<(), String> {
        if self.editing.is_some() {
            return Ok(());
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the instance a name.".into());
        }
        // The daemon's rule (letters, digits, '_', '.', '-', at most 64).
        if sonolux_core::config::check_instance_name(name).is_err() {
            return Err(
                "Use up to 64 letters, digits, dots, dashes or underscores, starting with a letter or digit."
                    .into(),
            );
        }
        if taken.contains(&name) {
            return Err(format!("An instance called \u{201c}{name}\u{201d} already exists."));
        }
        Ok(())
    }

    /// The instance to start (adding), or its new settings (editing).
    pub fn to_config(&self) -> InstanceConfig {
        let mut cfg = match &self.editing {
            Some(e) => e.original.clone(),
            None => InstanceConfig {
                name: self.name.trim().to_owned(),
                mode: Mode::Desktop,
                autostart: true,
                ..InstanceConfig::default()
            },
        };
        self.apply_to(&mut cfg);
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_instance_names_are_unique() {
        assert_eq!(NewInstance::new(&[]).name, "desktop");
        assert_eq!(NewInstance::new(&["desktop"]).name, "desktop-2");
        assert_eq!(NewInstance::new(&["desktop", "desktop-2"]).name, "desktop-3");
    }

    #[test]
    fn validation_explains_problems() {
        let form = NewInstance::new(&[]);
        assert!(form.validate(&[]).is_ok());
        assert!(form.validate(&["desktop"]).unwrap_err().contains("already exists"));
        let bad = NewInstance { name: "my bar".into(), ..form.clone() };
        assert!(bad.validate(&[]).is_err());
        let empty = NewInstance { name: "  ".into(), ..form };
        assert!(empty.validate(&[]).is_err());
    }

    #[test]
    fn sizes_follow_the_anchor() {
        let mut form = NewInstance::new(&[]);
        form.anchor = Anchor::Top;
        form.thickness = 20.0;
        let cfg = form.to_config();
        assert_eq!((cfg.width, cfg.height), (Dimension::Full, Dimension::Percent(20.0)));
        form.anchor = Anchor::Right;
        let cfg = form.to_config();
        assert_eq!((cfg.width, cfg.height), (Dimension::Percent(20.0), Dimension::Full));
        form.anchor = Anchor::BottomRight;
        form.width = 30.0;
        form.height = 25.0;
        let cfg = form.to_config();
        assert_eq!((cfg.width, cfg.height), (Dimension::Percent(30.0), Dimension::Percent(25.0)));
        assert_eq!(cfg.mode, Mode::Desktop);
        form.anchor = Anchor::Fill;
        assert_eq!(form.to_config().height, Dimension::Full);
    }

    #[test]
    fn editing_starts_from_the_instance_and_keeps_what_the_form_does_not_show() {
        let cfg = InstanceConfig {
            name: "edges".into(),
            anchor: Anchor::Left,
            width: Dimension::Px(192),
            layer: Layer::Overlay,
            opacity: 0.7,
            preset: Some("edge-glow".into()),
            background_image: Some("wallpaper".into()),
            margin: [0, 0, 0, 24],
            allow_opaque_presets: true,
            ..InstanceConfig::default()
        };
        let form = NewInstance::edit(&cfg, true, Some((1920.0, 1200.0)));
        assert_eq!(
            (form.name.as_str(), form.anchor, form.layer, form.keep),
            ("edges", Anchor::Left, Layer::Overlay, true)
        );
        assert_eq!(form.thickness, 10.0, "192 px of 1920");
        assert!(form.validate(&["edges"]).is_ok(), "its own name is not taken");
        // Untouched: identical, pixels included.
        assert_eq!(form.to_config(), cfg);
        // Opacity changed: only that.
        let mut changed = form.clone();
        changed.opacity = 0.4;
        let out = changed.to_config();
        assert_eq!(
            (out.opacity, out.width, out.preset.as_deref()),
            (0.4, Dimension::Px(192), Some("edge-glow"))
        );
        assert_eq!(out.background_image.as_deref(), Some("wallpaper"));
        changed.margin[3] = 8;
        changed.allow_opaque = false;
        let out = changed.to_config();
        assert_eq!((out.margin, out.allow_opaque_presets), ([0, 0, 0, 8], false));
        // A size moved: the slider's percentage.
        changed.thickness = 15.0;
        assert_eq!(changed.to_config().width, Dimension::Percent(15.0));
        // A new anchor: sizes for it.
        let mut moved = form;
        moved.anchor = Anchor::Fill;
        let out = moved.to_config();
        assert_eq!((out.anchor, out.width, out.height), (Anchor::Fill, Dimension::Full, Dimension::Full));
    }

    #[test]
    fn editing_survives_odd_values() {
        let cfg = InstanceConfig {
            anchor: Anchor::TopRight,
            width: Dimension::Px(50_000),
            height: Dimension::Percent(f32::NAN),
            opacity: f32::NAN,
            backdrop: -3.0,
            ..InstanceConfig::default()
        };
        let form = NewInstance::edit(&cfg, false, None);
        assert_eq!((form.width, form.height), (40.0, 40.0), "unknown screen size, NaN: fallbacks");
        assert_eq!((form.opacity, form.backdrop), (1.0, 0.0));
        let form = NewInstance::edit(&cfg, false, Some((1920.0, 1080.0)));
        assert_eq!(form.width, 100.0, "clamped to the screen");
    }
}
