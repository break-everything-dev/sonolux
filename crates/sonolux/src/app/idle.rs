//! Fade out and stop rendering when the music stops.
//!
//! The analyzer's `features.silence` ramps to 1 after a couple of seconds of
//! silence. Once it has stayed at ~1 for `render.silence_timeout` seconds we
//! fade the instance out and then report [`IdlePhase::Idle`], at which point
//! the platform stops scheduling frames (CPU drops to ~0). When sound returns
//! we fade back in. Pure logic: time is passed in.

/// `features.silence` at or above this counts as silent.
pub const SILENT_LEVEL: f32 = 0.98;
/// Fade-out length.
pub const FADE_OUT_SECS: f32 = 1.5;
/// Fade-in length when sound returns (quicker: the music has already started).
pub const FADE_IN_SECS: f32 = 0.4;

/// Where an instance is in the idle cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdlePhase {
    /// Drawing normally (possibly fading in).
    Active,
    /// Silent for long enough: fading out.
    FadingOut,
    /// Fully faded out; no frames needed until sound returns.
    Idle,
}

/// Idle state machine for one instance.
#[derive(Debug, Clone)]
pub struct IdleMachine {
    timeout: f32,
    silent_for: f32,
    visibility: f32,
    phase: IdlePhase,
}

impl IdleMachine {
    /// `timeout`: seconds of silence before fading out; 0 disables idling.
    pub fn new(timeout: f32) -> Self {
        Self { timeout: timeout.max(0.0), silent_for: 0.0, visibility: 1.0, phase: IdlePhase::Active }
    }

    /// Change the timeout (config reload).
    pub fn set_timeout(&mut self, timeout: f32) {
        self.timeout = timeout.max(0.0);
    }

    /// Current phase.
    #[cfg(test)]
    pub fn phase(&self) -> IdlePhase {
        self.phase
    }

    /// True when no frames are needed.
    pub fn is_idle(&self) -> bool {
        self.phase == IdlePhase::Idle
    }

    /// Multiplier for the instance's opacity: 1 visible .. 0 faded out.
    pub fn visibility(&self) -> f32 {
        self.visibility
    }

    /// Wake up immediately (e.g. the user switched preset while idle), as if
    /// sound had just returned.
    pub fn wake(&mut self) {
        self.silent_for = 0.0;
        if self.phase != IdlePhase::Active {
            self.phase = IdlePhase::Active;
        }
    }

    /// Advance by `dt` seconds with the analyzer's current `silence` level.
    pub fn update(&mut self, silence: f32, dt: f32) -> IdlePhase {
        let dt = if dt.is_finite() { dt.clamp(0.0, 1.0) } else { 0.0 };
        if silence >= SILENT_LEVEL {
            self.silent_for += dt;
        } else {
            self.silent_for = 0.0;
        }
        let should_hide = self.timeout > 0.0 && self.silent_for >= self.timeout;
        if should_hide {
            self.visibility = (self.visibility - dt / FADE_OUT_SECS).max(0.0);
            self.phase = if self.visibility <= 0.0 { IdlePhase::Idle } else { IdlePhase::FadingOut };
        } else {
            self.visibility = (self.visibility + dt / FADE_IN_SECS).min(1.0);
            self.phase = IdlePhase::Active;
        }
        self.phase
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: &mut IdleMachine, silence: f32, secs: f32) -> IdlePhase {
        let dt = 1.0 / 30.0;
        let mut t = 0.0;
        let mut phase = m.phase();
        while t < secs {
            phase = m.update(silence, dt);
            t += dt;
        }
        phase
    }

    #[test]
    fn music_keeps_it_active() {
        let mut m = IdleMachine::new(10.0);
        assert_eq!(run(&mut m, 0.0, 60.0), IdlePhase::Active);
        assert_eq!(m.visibility(), 1.0);
    }

    #[test]
    fn silence_fades_out_then_idles() {
        let mut m = IdleMachine::new(10.0);
        assert_eq!(run(&mut m, 1.0, 9.9), IdlePhase::Active);
        assert_eq!(run(&mut m, 1.0, 0.5), IdlePhase::FadingOut);
        assert!(m.visibility() < 1.0 && m.visibility() > 0.0);
        assert_eq!(run(&mut m, 1.0, FADE_OUT_SECS), IdlePhase::Idle);
        assert_eq!(m.visibility(), 0.0);
        assert!(m.is_idle());
    }

    #[test]
    fn sound_wakes_it_up_and_fades_in() {
        let mut m = IdleMachine::new(2.0);
        run(&mut m, 1.0, 5.0);
        assert!(m.is_idle());
        assert_eq!(m.update(0.0, 0.1), IdlePhase::Active);
        assert!(m.visibility() > 0.0 && m.visibility() < 1.0);
        run(&mut m, 0.0, FADE_IN_SECS);
        assert_eq!(m.visibility(), 1.0);
    }

    #[test]
    fn brief_gaps_do_not_count() {
        let mut m = IdleMachine::new(3.0);
        for _ in 0..10 {
            run(&mut m, 1.0, 2.0);
            m.update(0.2, 0.05);
        }
        assert_eq!(m.phase(), IdlePhase::Active);
        assert_eq!(m.visibility(), 1.0);
    }

    #[test]
    fn zero_timeout_never_idles() {
        let mut m = IdleMachine::new(0.0);
        assert_eq!(run(&mut m, 1.0, 120.0), IdlePhase::Active);
    }

    #[test]
    fn wake_cancels_a_fade() {
        let mut m = IdleMachine::new(1.0);
        run(&mut m, 1.0, 5.0);
        m.wake();
        assert_eq!(m.phase(), IdlePhase::Active);
        // Still silent: it will fade out again after the full timeout.
        assert_eq!(m.update(1.0, 0.5), IdlePhase::Active);
    }
}
