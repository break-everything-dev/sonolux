//! Transitions between presets.

use std::time::Duration;

use crate::post::MixMode;
use crate::runtime::PresetRuntime;
use crate::settings::RenderSettings;

/// How [`crate::Renderer::set_preset`] switches from the previous preset.
/// During a transition both presets render every frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Switch immediately.
    Cut,
    /// Smooth cross-fade over the duration.
    Crossfade(Duration),
    /// The new preset grows through the old one along an organic noise
    /// front with a soft glowing edge.
    Dissolve(Duration),
}

impl Transition {
    /// Cross-fade with the configured default length (`render.transition_secs`).
    pub fn default_for(settings: &RenderSettings) -> Self {
        if settings.transition.is_zero() {
            Self::Cut
        } else {
            Self::Crossfade(settings.transition)
        }
    }

    /// Length of the transition (zero for [`Transition::Cut`]).
    pub fn duration(self) -> Duration {
        match self {
            Self::Cut => Duration::ZERO,
            Self::Crossfade(d) | Self::Dissolve(d) => d,
        }
    }

    pub(crate) fn mix_mode(self) -> MixMode {
        match self {
            Self::Dissolve(_) => MixMode::Dissolve,
            Self::Cut | Self::Crossfade(_) => MixMode::Crossfade,
        }
    }
}

/// The preset being transitioned away from.
#[derive(Debug)]
pub(crate) struct Outgoing {
    pub runtime: PresetRuntime,
    pub mode: MixMode,
    pub duration: f32,
    pub elapsed: f32,
    pub seed: f32,
}

impl Outgoing {
    /// Progress 0..1 towards the new preset.
    pub fn progress(&self) -> f32 {
        if self.duration <= 0.0 {
            1.0
        } else {
            (self.elapsed / self.duration).clamp(0.0, 1.0)
        }
    }
}
