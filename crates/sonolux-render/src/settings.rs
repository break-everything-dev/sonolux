//! Renderer settings derived from the user configuration.

use std::collections::BTreeMap;
use std::time::Duration;

use sonolux_core::config::{Config, PostConfig, RenderConfig};
use sonolux_core::preset::{ParamValue, PresetDefaults};

use crate::palette::PaletteSelector;

/// Everything the renderer needs from the configuration.
///
/// Post-processing values that are `None` fall back to the active preset's
/// `[defaults]`, then to 0 (off).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSettings {
    /// Render resolution relative to the output (0.1..=2). Lower is cheaper;
    /// the result is upscaled with bilinear filtering.
    pub render_scale: f32,
    /// Global post-processing overrides.
    pub post: PostConfig,
    /// Palette selection.
    pub palette: PaletteSelector,
    /// Default transition length (used by [`crate::Transition::default_for`]).
    pub transition: Duration,
    /// Allow on-screen display text (`Renderer::show_osd`).
    pub osd: bool,
    /// Per-preset parameter overrides (`[presets.<id>]` in `config.toml`),
    /// applied whenever that preset is activated.
    pub param_overrides: BTreeMap<String, BTreeMap<String, ParamValue>>,
    /// Seed for `uSeed` and other random choices. `None` = random per run;
    /// set it for reproducible output (tests, previews, video export).
    pub seed: Option<u64>,
    /// Re-activate the active preset (a soft cross-fade into a fresh copy,
    /// parameters and `uSeed` kept) once its `uTime` or `uMusicTime` reaches
    /// this, so the f32 times stay precise (about 1 ms at 3 hours) in very
    /// long sessions. Default [`DEFAULT_REFRESH_AFTER`]; zero disables it.
    pub refresh_after: Duration,
}

/// Default for [`RenderSettings::refresh_after`]: 3 hours.
pub const DEFAULT_REFRESH_AFTER: Duration = Duration::from_secs(3 * 3600);

impl Default for RenderSettings {
    fn default() -> Self {
        Self::from_render_config(&RenderConfig::default())
    }
}

impl From<&RenderConfig> for RenderSettings {
    fn from(cfg: &RenderConfig) -> Self {
        Self::from_render_config(cfg)
    }
}

impl RenderSettings {
    /// Settings from the `[render]` section.
    pub fn from_render_config(cfg: &RenderConfig) -> Self {
        Self {
            render_scale: finite_or(cfg.render_scale, 1.0).clamp(0.1, 2.0),
            post: cfg.post.clone(),
            palette: PaletteSelector::from_config_str(&cfg.palette),
            // Non-finite values from a hand-edited file must not panic or
            // poison the renderer (the config validator is the main gate).
            transition: Duration::try_from_secs_f32(cfg.transition_secs.clamp(0.0, 60.0))
                .unwrap_or(Duration::ZERO),
            osd: cfg.osd,
            param_overrides: BTreeMap::new(),
            seed: None,
            refresh_after: DEFAULT_REFRESH_AFTER,
        }
    }

    /// Settings from a whole configuration: `[render]` plus the per-preset
    /// parameter overrides.
    pub fn from_config(cfg: &Config) -> Self {
        Self { param_overrides: cfg.presets.clone(), ..Self::from_render_config(&cfg.render) }
    }

    /// Effective post-processing values for a preset.
    pub(crate) fn resolve_post(&self, defaults: &PresetDefaults) -> PostValues {
        let pick = |global: Option<f32>, preset: Option<f32>| {
            finite_or(global.or(preset).unwrap_or(0.0), 0.0).clamp(0.0, 4.0)
        };
        PostValues {
            bloom: pick(self.post.bloom, defaults.bloom),
            vignette: pick(self.post.vignette, defaults.vignette).min(1.0),
            grain: pick(self.post.grain, defaults.grain).min(1.0),
            chromatic_aberration: pick(self.post.chromatic_aberration, defaults.chromatic_aberration)
                .min(1.0),
            saturation: if self.post.saturation.is_finite() {
                self.post.saturation.clamp(0.0, 3.0)
            } else {
                1.0
            },
        }
    }
}

fn finite_or(x: f32, default: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        default
    }
}

/// Post-processing strengths in effect for one preset.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct PostValues {
    pub bloom: f32,
    pub vignette: f32,
    pub grain: f32,
    pub chromatic_aberration: f32,
    pub saturation: f32,
}

impl PostValues {
    /// Linear blend (used during transitions).
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Self {
            bloom: l(self.bloom, other.bloom),
            vignette: l(self.vignette, other.vignette),
            grain: l(self.grain, other.grain),
            chromatic_aberration: l(self.chromatic_aberration, other.chromatic_aberration),
            saturation: l(self.saturation, other.saturation),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_falls_back_to_preset_defaults() {
        let mut s = RenderSettings::default();
        let defaults = PresetDefaults { bloom: Some(0.7), vignette: Some(0.3), ..Default::default() };
        let v = s.resolve_post(&defaults);
        assert_eq!((v.bloom, v.vignette, v.grain), (0.7, 0.3, 0.0));
        s.post.bloom = Some(0.0);
        assert_eq!(s.resolve_post(&defaults).bloom, 0.0);
    }

    #[test]
    fn non_finite_transition_does_not_panic() {
        for v in [f32::NAN, f32::INFINITY, -1.0] {
            let cfg = RenderConfig { transition_secs: v, render_scale: v, ..RenderConfig::default() };
            let s = RenderSettings::from_render_config(&cfg);
            assert!(s.transition <= Duration::from_secs(60), "{v}");
            assert!((0.1..=2.0).contains(&s.render_scale), "{v}");
        }
        let mut s = RenderSettings::default();
        s.post.bloom = Some(f32::NAN);
        assert_eq!(s.resolve_post(&PresetDefaults::default()).bloom, 0.0);
    }

    #[test]
    fn from_config_copies_overrides() {
        let cfg =
            Config::from_toml("[render]\nrender_scale = 0.5\npalette = \"ocean\"\n[presets.bars]\nbars = 32")
                .unwrap();
        let s = RenderSettings::from_config(&cfg);
        assert_eq!(s.render_scale, 0.5);
        assert_eq!(s.palette, PaletteSelector::Named("ocean".into()));
        assert_eq!(s.param_overrides["bars"]["bars"], ParamValue::Int(32));
    }
}
