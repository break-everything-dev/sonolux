//! Backend-independent timing helpers: frame-rate cap, idle polling,
//! double-click detection and pointer auto-hide. Pure logic, unit-tested.

use std::time::{Duration, Instant};

/// Per-surface frame-rate cap.
///
/// A frame is "due" slightly before its nominal time (`slack`), so a display
/// whose refresh equals the cap is never halved by timer jitter.
#[derive(Debug, Clone)]
pub(crate) struct FrameTimer {
    interval: Duration,
    slack: Duration,
    next_due: Option<Instant>,
}

impl FrameTimer {
    pub(crate) fn new(interval: Duration) -> Self {
        let slack = (interval / 4).min(Duration::from_millis(2));
        Self { interval, slack, next_due: None }
    }

    /// May a frame be drawn at `now`?
    pub(crate) fn is_due(&self, now: Instant) -> bool {
        self.next_due.is_none_or(|due| now + self.slack >= due)
    }

    /// When the next frame becomes due (`None`: immediately).
    pub(crate) fn next_due(&self) -> Option<Instant> {
        self.next_due.map(|d| d.checked_sub(self.slack).unwrap_or(d))
    }

    /// Record that a frame was drawn at `now`.
    pub(crate) fn drawn(&mut self, now: Instant) {
        self.next_due = Some(match self.next_due {
            // Keep a steady cadence while on time; resynchronise after a stall.
            Some(due) if now < due + self.interval => (due + self.interval).max(now),
            _ => now + self.interval,
        });
    }

    /// Forget the schedule (draw immediately next time).
    pub(crate) fn reset(&mut self) {
        self.next_due = None;
    }
}

/// Detects double-clicks (two presses close in time and space).
#[derive(Debug, Clone)]
pub(crate) struct DoubleClick {
    max_interval: Duration,
    max_distance: f64,
    last: Option<(Instant, f64, f64)>,
}

impl DoubleClick {
    pub(crate) fn new(max_interval: Duration) -> Self {
        Self { max_interval, max_distance: 6.0, last: None }
    }

    /// Register a primary-button press; returns `true` when it completes a
    /// double-click (a third click then starts a new pair).
    pub(crate) fn press(&mut self, now: Instant, x: f64, y: f64) -> bool {
        if let Some((t, lx, ly)) = self.last {
            let close = (x - lx).hypot(y - ly) <= self.max_distance;
            if close && now.duration_since(t) <= self.max_interval {
                self.last = None;
                return true;
            }
        }
        self.last = Some((now, x, y));
        false
    }
}

/// Hides the pointer after a delay without motion (full-screen surfaces).
#[derive(Debug, Clone)]
pub(crate) struct CursorAutoHide {
    delay: Duration,
    deadline: Option<Instant>,
    hidden: bool,
}

impl CursorAutoHide {
    pub(crate) fn new(delay: Duration) -> Self {
        Self { delay, deadline: None, hidden: false }
    }

    /// Pointer moved (or entered). Returns `true` if the cursor must be shown.
    pub(crate) fn moved(&mut self, now: Instant) -> bool {
        self.deadline = Some(now + self.delay);
        std::mem::replace(&mut self.hidden, false)
    }

    /// Stop tracking (pointer left, or the surface is no longer full-screen).
    /// Returns `true` if the cursor must be shown again.
    pub(crate) fn disarm(&mut self) -> bool {
        self.deadline = None;
        std::mem::replace(&mut self.hidden, false)
    }

    /// Returns `true` exactly once when the cursor should be hidden now.
    pub(crate) fn poll(&mut self, now: Instant) -> bool {
        match self.deadline {
            Some(d) if now >= d && !self.hidden => {
                self.hidden = true;
                self.deadline = None;
                true
            }
            _ => false,
        }
    }

    /// When [`Self::poll`] should next be called.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }
}

/// Earliest of several optional deadlines.
pub(crate) fn earliest(deadlines: impl IntoIterator<Item = Option<Instant>>) -> Option<Instant> {
    deadlines.into_iter().flatten().min()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn frame_timer_caps_rate() {
        let t0 = Instant::now();
        let mut ft = FrameTimer::new(MS * 20);
        assert!(ft.is_due(t0));
        ft.drawn(t0);
        assert!(!ft.is_due(t0 + MS * 10));
        assert!(ft.is_due(t0 + MS * 18), "within slack");
        assert_eq!(ft.next_due(), Some(t0 + MS * 18));
        ft.drawn(t0 + MS * 19);
        // Cadence kept: next due at 40 ms, not 39.
        assert!(!ft.is_due(t0 + MS * 37));
        assert!(ft.is_due(t0 + MS * 38));
    }

    #[test]
    fn frame_timer_resyncs_after_stall() {
        let t0 = Instant::now();
        let mut ft = FrameTimer::new(MS * 10);
        ft.drawn(t0);
        ft.drawn(t0 + MS * 500);
        assert!(!ft.is_due(t0 + MS * 505));
        assert!(ft.is_due(t0 + MS * 510));
        ft.reset();
        assert!(ft.is_due(t0));
    }

    #[test]
    fn double_click() {
        let t0 = Instant::now();
        let mut dc = DoubleClick::new(MS * 400);
        assert!(!dc.press(t0, 10.0, 10.0));
        assert!(dc.press(t0 + MS * 200, 12.0, 11.0));
        assert!(!dc.press(t0 + MS * 300, 12.0, 11.0), "third click starts over");
        assert!(!dc.press(t0 + MS * 900, 12.0, 11.0), "too slow");
        assert!(!dc.press(t0 + MS * 1000, 100.0, 11.0), "too far");
    }

    #[test]
    fn cursor_auto_hide() {
        let t0 = Instant::now();
        let mut c = CursorAutoHide::new(MS * 2000);
        assert!(!c.poll(t0));
        assert!(!c.moved(t0));
        assert_eq!(c.deadline(), Some(t0 + MS * 2000));
        assert!(!c.poll(t0 + MS * 1999));
        assert!(c.poll(t0 + MS * 2000));
        assert!(!c.poll(t0 + MS * 2500), "only once");
        assert!(c.moved(t0 + MS * 3000), "show again on motion");
        assert!(!c.disarm());
        assert_eq!(c.deadline(), None);
    }

    #[test]
    fn earliest_deadline() {
        let t0 = Instant::now();
        assert_eq!(earliest([None, Some(t0 + MS), Some(t0)]), Some(t0));
        assert_eq!(earliest([None, None]), None);
    }
}
