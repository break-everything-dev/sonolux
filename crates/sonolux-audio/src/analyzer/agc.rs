//! Automatic gain control: normalise against a slowly decaying recent maximum.

use super::smooth::blend;

/// Reference level the AGC starts from (and returns to on reset), in display
/// dB (0 dB = full-scale sine at 1 kHz after tilt). Typical mastered music
/// peaks around here, so loud tracks look right immediately and quiet ones
/// are brought up over the first seconds.
pub const AGC_INITIAL_DB: f32 = -14.0;
/// Lowest reference: at most this much boost, so near-silence stays dark.
pub const AGC_MIN_DB: f32 = -58.0;
/// Highest reference.
pub const AGC_MAX_DB: f32 = 24.0;
/// Rise time constant when the music gets louder (fast: the drop should hit).
const AGC_ATTACK_SECS: f32 = 0.12;
/// How long a new maximum is held before the reference starts to fall.
const AGC_HOLD_SECS: f32 = 1.5;
/// Fall rate after the hold. 3 dB/s means a track 24 dB quieter than the
/// previous one looks as lively as it after about eight seconds.
const AGC_RELEASE_DB_PER_SEC: f32 = 3.0;

/// Peak-following gain reference in dB.
#[derive(Debug, Clone)]
pub struct Agc {
    reference_db: f32,
    since_peak: f32,
}

impl Default for Agc {
    fn default() -> Self {
        Self { reference_db: AGC_INITIAL_DB, since_peak: 0.0 }
    }
}

impl Agc {
    /// Current reference level (dB). Material at this level maps near the
    /// top of the display.
    pub fn reference_db(&self) -> f32 {
        self.reference_db
    }

    /// Feed the loudest display bin of this tick. `gated` freezes the AGC
    /// (silence or hiss must not be amplified into motion).
    pub fn update(&mut self, peak_db: f32, dt: f32, gated: bool) {
        if gated || !peak_db.is_finite() {
            return;
        }
        let peak_db = peak_db.clamp(AGC_MIN_DB, AGC_MAX_DB);
        if peak_db >= self.reference_db {
            self.reference_db += (peak_db - self.reference_db) * blend(dt, AGC_ATTACK_SECS);
            self.since_peak = 0.0;
        } else {
            self.since_peak += dt;
            if self.since_peak > AGC_HOLD_SECS {
                let fall = AGC_RELEASE_DB_PER_SEC * dt;
                self.reference_db = (self.reference_db - fall).max(peak_db);
            }
        }
        self.reference_db = self.reference_db.clamp(AGC_MIN_DB, AGC_MAX_DB);
    }

    /// Use a fixed reference (auto gain disabled).
    pub fn set_fixed(&mut self, db: f32) {
        self.reference_db = db;
        self.since_peak = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_loud_quickly_and_quiet_slowly() {
        let mut agc = Agc::default();
        for _ in 0..60 {
            agc.update(0.0, 1.0 / 60.0, false);
        }
        assert!(agc.reference_db() > -0.5);
        for _ in 0..60 {
            agc.update(-30.0, 1.0 / 60.0, false);
        }
        // Held for 1.5 s: barely moved after 1 s.
        assert!(agc.reference_db() > -1.0);
        for _ in 0..(60 * 12) {
            agc.update(-30.0, 1.0 / 60.0, false);
        }
        assert!((agc.reference_db() + 30.0).abs() < 0.5);
    }

    #[test]
    fn gate_freezes_reference() {
        let mut agc = Agc::default();
        for _ in 0..600 {
            agc.update(-200.0, 1.0 / 60.0, true);
        }
        assert_eq!(agc.reference_db(), AGC_INITIAL_DB);
    }
}
