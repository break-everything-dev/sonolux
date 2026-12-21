//! Frame-rate independent smoothing primitives.
//!
//! Everything here is expressed in seconds, never in "frames", so a 30 Hz and
//! a 144 Hz render loop produce the same envelopes.

/// Time-constant scale for the 0..1 smoothing factors in
/// [`sonolux_core::config::AnalysisConfig`]: `tau = BASE * x / (1 - x)`.
///
/// With this mapping `attack = 0.35` and `decay = 0.82` give time constants
/// of about 30 ms and 250 ms, and the default `decay = 0.5` gives 55 ms; `0`
/// means instant (the default attack: rise smoothing delays the picture) and
/// values close to `1` approach a frozen display.
pub const SMOOTHING_BASE_SECS: f32 = 0.055;

/// Convert a 0..1 smoothing factor from the config into a time constant (s).
pub fn factor_to_tau(x: f32) -> f32 {
    let x = if x.is_finite() { x.clamp(0.0, 0.995) } else { 0.0 };
    SMOOTHING_BASE_SECS * x / (1.0 - x)
}

/// Fraction of the remaining distance an exponential with time constant
/// `tau` covers in `dt` seconds.
pub fn blend(dt: f32, tau: f32) -> f32 {
    if tau <= 1e-6 {
        1.0
    } else {
        1.0 - (-dt / tau).exp()
    }
}

/// Precomputed asymmetric one-pole coefficients for one tick.
#[derive(Debug, Clone, Copy)]
pub struct AttackDecay {
    attack: f32,
    decay: f32,
}

impl AttackDecay {
    /// Coefficients for a tick of `dt` seconds.
    pub fn new(dt: f32, tau_attack: f32, tau_decay: f32) -> Self {
        Self { attack: blend(dt, tau_attack), decay: blend(dt, tau_decay) }
    }

    /// Move `current` towards `target`, rising with the attack and falling
    /// with the decay time constant.
    #[inline]
    pub fn apply(self, current: f32, target: f32) -> f32 {
        let c = if target > current { self.attack } else { self.decay };
        current + (target - current) * c
    }
}

/// Seconds a peak cap stays put before it starts falling.
pub const PEAK_HOLD_SECS: f32 = 0.12;
/// Downward acceleration of peak caps, in full-scale units per second².
/// A cap at the top falls to the bottom in about one second after the hold.
pub const PEAK_GRAVITY: f32 = 2.2;

/// Peak-hold caps that fall with constant acceleration ("gravity").
///
/// Each cap remembers the level it was last pushed to and how long ago, and
/// its current height is computed analytically from that, so it does not
/// depend on how often it is updated.
#[derive(Debug, Clone)]
pub struct GravityPeaks {
    held: Vec<f32>,
    age: Vec<f32>,
}

impl GravityPeaks {
    /// `n` caps, all at zero.
    pub fn new(n: usize) -> Self {
        Self { held: vec![0.0; n], age: vec![f32::MAX / 4.0; n] }
    }

    /// Advance by `dt`, push caps up to `values`, write cap heights to `out`.
    pub fn update(&mut self, values: &[f32], dt: f32, out: &mut [f32]) {
        for (((held, age), &v), o) in
            self.held.iter_mut().zip(self.age.iter_mut()).zip(values).zip(out.iter_mut())
        {
            *age += dt;
            let fall_t = (*age - PEAK_HOLD_SECS).max(0.0);
            let current = (*held - 0.5 * PEAK_GRAVITY * fall_t * fall_t).max(0.0);
            if v >= current {
                *held = v;
                *age = 0.0;
                *o = v;
            } else {
                *o = current;
            }
        }
    }

    /// Drop every cap to zero.
    pub fn reset(&mut self) {
        self.held.fill(0.0);
        self.age.fill(f32::MAX / 4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_factors_map_to_documented_time_constants() {
        assert!((factor_to_tau(0.35) - 0.030).abs() < 0.002);
        assert!((factor_to_tau(0.82) - 0.250).abs() < 0.005);
        assert_eq!(factor_to_tau(0.0), 0.0);
        assert!(factor_to_tau(f32::NAN).is_finite());
    }

    #[test]
    fn blend_is_frame_rate_independent() {
        // Two half steps equal one full step.
        let tau = 0.25;
        let one = blend(0.1, tau);
        let half = blend(0.05, tau);
        let two_halves = 1.0 - (1.0 - half) * (1.0 - half);
        assert!((one - two_halves).abs() < 1e-6);
    }

    #[test]
    fn peaks_fall_with_gravity_independent_of_tick_rate() {
        let run = |dt: f32| {
            let mut p = GravityPeaks::new(1);
            let mut out = [0.0];
            p.update(&[1.0], dt, &mut out);
            let mut t = dt;
            while t < 0.5 {
                p.update(&[0.0], dt, &mut out);
                t += dt;
            }
            (out[0], t)
        };
        let (a, ta) = run(1.0 / 30.0);
        let (b, tb) = run(1.0 / 144.0);
        let expect = |t: f32| 1.0 - 0.5 * PEAK_GRAVITY * (t - PEAK_HOLD_SECS).powi(2);
        // The cap was set during the first tick, so it has aged `t - dt`.
        assert!((a - expect(ta - 1.0 / 30.0)).abs() < 1e-3);
        assert!((b - expect(tb - 1.0 / 144.0)).abs() < 1e-3);
    }
}
