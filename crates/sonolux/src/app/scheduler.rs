//! When to switch presets automatically.
//!
//! [`sonolux_core::playlist::Playlist`] decides *what* comes next; this module
//! decides *when*. It is pure (time is passed in) so it can be unit-tested.
//!
//! Rules:
//! * a preset stays for `duration_secs` of *visible* time (paused or idle time
//!   does not count); 0 disables automatic switching;
//! * with `switch_on_beat`, once the time is up we wait for the next beat so
//!   the change lands on the music, but give up after [`BEAT_WAIT_MAX_SECS`]
//!   (ambient music may have no detectable beats).

use sonolux_core::config::PlaylistConfig;

/// Longest wait for a beat once a preset's time is up.
pub const BEAT_WAIT_MAX_SECS: f32 = 4.0;

/// Automatic preset-change timer for one instance.
#[derive(Debug, Clone)]
pub struct Scheduler {
    duration: f32,
    switch_on_beat: bool,
    elapsed: f32,
    last_beat_count: Option<u32>,
}

impl Scheduler {
    /// A scheduler following `cfg`.
    pub fn new(cfg: &PlaylistConfig) -> Self {
        Self {
            duration: cfg.duration_secs.max(0.0),
            switch_on_beat: cfg.switch_on_beat,
            elapsed: 0.0,
            last_beat_count: None,
        }
    }

    /// A scheduler that never switches on its own (fixed preset).
    pub fn manual() -> Self {
        Self { duration: 0.0, switch_on_beat: false, elapsed: 0.0, last_beat_count: None }
    }

    /// Apply new settings, keeping the time already spent on this preset.
    pub fn reconfigure(&mut self, cfg: &PlaylistConfig) {
        self.duration = cfg.duration_secs.max(0.0);
        self.switch_on_beat = cfg.switch_on_beat;
    }

    /// Start counting again (call after every preset change, manual or not).
    pub fn reset(&mut self) {
        self.elapsed = 0.0;
    }

    /// Seconds the current preset has been visible.
    #[cfg(test)]
    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    /// Advance by `dt` seconds of visible time. `beat_count` is the analyzer's
    /// running beat counter; a change means a beat happened since the last
    /// call. Returns `true` when the instance should switch now (the caller
    /// then switches and calls [`Scheduler::reset`]).
    pub fn tick(&mut self, dt: f32, beat_count: u32) -> bool {
        let beat = self.last_beat_count.is_some_and(|last| last != beat_count);
        self.last_beat_count = Some(beat_count);
        if self.duration <= 0.0 || !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        self.elapsed += dt;
        if self.elapsed < self.duration {
            return false;
        }
        !self.switch_on_beat || beat || self.elapsed >= self.duration + BEAT_WAIT_MAX_SECS
    }

    /// Note the beat counter without advancing time (while paused or idle),
    /// so a beat that happened during a pause does not trigger a switch later.
    pub fn observe(&mut self, beat_count: u32) {
        self.last_beat_count = Some(beat_count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(duration: f32, on_beat: bool) -> PlaylistConfig {
        PlaylistConfig { duration_secs: duration, switch_on_beat: on_beat, ..PlaylistConfig::default() }
    }

    /// Run at 60 Hz for `secs`, with beats at `beats` (seconds); return the
    /// time of the first switch.
    fn first_switch(s: &mut Scheduler, secs: f32, beats: &[f32]) -> Option<f32> {
        let dt = 1.0 / 60.0;
        let mut count = 0u32;
        let mut t = 0.0f32;
        while t < secs {
            t += dt;
            if beats.iter().any(|b| (t - dt..t).contains(b)) {
                count += 1;
            }
            if s.tick(dt, count) {
                return Some(t);
            }
        }
        None
    }

    #[test]
    fn switches_after_duration_without_beat_sync() {
        let mut s = Scheduler::new(&cfg(10.0, false));
        let t = first_switch(&mut s, 20.0, &[]).unwrap();
        assert!((10.0..10.05).contains(&t), "{t}");
    }

    #[test]
    fn waits_for_the_next_beat() {
        let mut s = Scheduler::new(&cfg(10.0, true));
        // Beats every 0.5 s starting at 0.25: the first beat after 10 s is 10.25.
        let beats: Vec<f32> = (0..40).map(|i| 0.25 + i as f32 * 0.5).collect();
        let t = first_switch(&mut s, 20.0, &beats).unwrap();
        assert!((10.25..10.3).contains(&t), "{t}");
    }

    #[test]
    fn gives_up_waiting_for_a_beat() {
        let mut s = Scheduler::new(&cfg(10.0, true));
        let t = first_switch(&mut s, 20.0, &[1.0, 2.0]).unwrap();
        assert!((14.0..14.05).contains(&t), "{t}");
    }

    #[test]
    fn zero_duration_never_switches() {
        let mut s = Scheduler::new(&cfg(0.0, true));
        assert_eq!(first_switch(&mut s, 100.0, &[50.0]), None);
        let mut m = Scheduler::manual();
        assert_eq!(first_switch(&mut m, 100.0, &[]), None);
    }

    #[test]
    fn reset_restarts_the_timer() {
        let mut s = Scheduler::new(&cfg(5.0, false));
        assert!(first_switch(&mut s, 6.0, &[]).is_some());
        s.reset();
        assert_eq!(s.elapsed(), 0.0);
        let t = first_switch(&mut s, 10.0, &[]).unwrap();
        assert!((5.0..5.05).contains(&t), "{t}");
    }

    #[test]
    fn beats_during_pause_do_not_count() {
        let mut s = Scheduler::new(&cfg(1.0, true));
        assert!(!s.tick(0.5, 0));
        assert!(!s.tick(0.6, 0)); // time is up, waiting for a beat
        s.observe(1); // a beat while paused
        assert!(!s.tick(0.01, 1)); // no new beat since observe
        assert!(s.tick(0.01, 2));
    }

    #[test]
    fn first_tick_is_not_a_beat() {
        // The analyzer's counter may already be high when an instance starts.
        let mut s = Scheduler::new(&cfg(0.1, true));
        assert!(!s.tick(0.2, 57));
        assert!(s.tick(0.01, 58));
    }
}
