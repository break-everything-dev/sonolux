//! Rate limiting for errors that repeat every frame.
//!
//! A persistent [`crate::Renderer::render`] failure (say, a framebuffer that
//! cannot be resized) happens up to 60 times a second; logging each one
//! floods the journal of a login service. [`ErrorThrottle`] reports the first
//! occurrence at once, then at most once per interval with the number of
//! repeats in between, and starts over when the message changes or after a
//! success.

use std::fmt::{self, Write as _};
use std::hash::{DefaultHasher, Hasher};
use std::time::{Duration, Instant};

/// Default interval between two reports of the same error.
pub const DEFAULT_ERROR_INTERVAL: Duration = Duration::from_secs(60);

/// Decides when a repeating error should be logged.
///
/// ```
/// # use std::time::{Duration, Instant};
/// # use sonolux_render::ErrorThrottle;
/// let mut t = ErrorThrottle::new(Duration::from_secs(60));
/// let now = Instant::now();
/// assert_eq!(t.report(&"boom", now), Some(0)); // first: log it
/// assert_eq!(t.report(&"boom", now), None); // repeats are counted
/// let later = now + Duration::from_secs(61);
/// assert_eq!(t.report(&"boom", later), Some(1)); // "... (1 repeat since)"
/// ```
#[derive(Debug, Clone)]
pub struct ErrorThrottle {
    interval: Duration,
    /// Hash of the message last reported, and when.
    last: Option<(u64, Instant)>,
    suppressed: u64,
}

impl Default for ErrorThrottle {
    fn default() -> Self {
        Self::new(DEFAULT_ERROR_INTERVAL)
    }
}

impl ErrorThrottle {
    /// A throttle reporting the same message at most once per `interval`.
    pub fn new(interval: Duration) -> Self {
        Self { interval, last: None, suppressed: 0 }
    }

    /// Record one occurrence of `error` at `now`. Returns `Some(n)` when it
    /// should be logged, where `n` is how many identical occurrences were
    /// swallowed since the last report (0 for a new message), and `None`
    /// when it should stay quiet. Does not allocate.
    pub fn report(&mut self, error: &dyn fmt::Display, now: Instant) -> Option<u64> {
        let hash = message_hash(error);
        match self.last {
            Some((h, at)) if h == hash && now.saturating_duration_since(at) < self.interval => {
                self.suppressed += 1;
                None
            }
            Some((h, _)) if h == hash => {
                self.last = Some((hash, now));
                Some(std::mem::take(&mut self.suppressed))
            }
            _ => {
                self.last = Some((hash, now));
                self.suppressed = 0;
                Some(0)
            }
        }
    }

    /// The operation succeeded: the next error is reported at once. Returns
    /// how many occurrences of the previous error went unreported (worth a
    /// final log line when non-zero).
    pub fn success(&mut self) -> u64 {
        self.last = None;
        std::mem::take(&mut self.suppressed)
    }
}

/// Hash of the formatted message, computed without building a `String`.
fn message_hash(error: &dyn fmt::Display) -> u64 {
    struct HashWriter(DefaultHasher);
    impl fmt::Write for HashWriter {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    let mut w = HashWriter(DefaultHasher::new());
    // Writing into a hasher cannot fail.
    let _ = write!(w, "{error}");
    w.0.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_then_periodic_with_counts() {
        let mut t = ErrorThrottle::new(Duration::from_secs(10));
        let t0 = Instant::now();
        assert_eq!(t.report(&"fbo incomplete", t0), Some(0));
        for i in 1..=599u64 {
            assert_eq!(t.report(&"fbo incomplete", t0 + Duration::from_millis(i * 16)), None);
        }
        assert_eq!(t.report(&"fbo incomplete", t0 + Duration::from_secs(10)), Some(599));
        assert_eq!(t.report(&"fbo incomplete", t0 + Duration::from_secs(11)), None);
    }

    #[test]
    fn a_new_message_is_reported_at_once() {
        let mut t = ErrorThrottle::new(Duration::from_secs(10));
        let t0 = Instant::now();
        assert_eq!(t.report(&"a", t0), Some(0));
        assert_eq!(t.report(&"a", t0), None);
        assert_eq!(t.report(&"b", t0), Some(0));
        assert_eq!(t.report(&"a", t0), Some(0));
    }

    #[test]
    fn success_resets_and_returns_the_unreported_count() {
        let mut t = ErrorThrottle::new(Duration::from_secs(10));
        let t0 = Instant::now();
        assert_eq!(t.report(&"a", t0), Some(0));
        assert_eq!(t.report(&"a", t0), None);
        assert_eq!(t.report(&"a", t0), None);
        assert_eq!(t.success(), 2);
        assert_eq!(t.success(), 0);
        assert_eq!(t.report(&"a", t0), Some(0), "reported again after recovering");
    }
}
