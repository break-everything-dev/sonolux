//! Preset rotation.
//!
//! Pure logic (no clocks, no I/O) so it is easy to test. The app decides
//! *when* to advance (timer, beat, user command); the playlist decides *what*
//! comes next.

/// An ordered (optionally shuffled) rotation over preset ids.
#[derive(Debug, Clone)]
pub struct Playlist {
    order: Vec<String>,
    pos: usize,
    shuffle: bool,
    rng: u64,
}

impl Playlist {
    /// Create a playlist over `candidates`. `seed` makes shuffling reproducible.
    pub fn new(candidates: Vec<String>, shuffle: bool, seed: u64) -> Self {
        let mut p = Self { order: candidates, pos: 0, shuffle, rng: seed | 1 };
        if shuffle {
            p.shuffle_order(None);
        }
        p
    }

    /// Current preset id, if the playlist is non-empty.
    pub fn current(&self) -> Option<&str> {
        self.order.get(self.pos).map(String::as_str)
    }

    /// All ids in rotation order.
    pub fn ids(&self) -> &[String] {
        &self.order
    }

    /// Advance and return the new current id. When a shuffled playlist wraps
    /// around it is reshuffled, never repeating the last preset immediately.
    pub fn advance(&mut self) -> Option<&str> {
        if self.order.is_empty() {
            return None;
        }
        self.pos += 1;
        if self.pos >= self.order.len() {
            self.pos = 0;
            if self.shuffle {
                let last = self.order.last().cloned();
                self.shuffle_order(last.as_deref());
            }
        }
        self.current()
    }

    /// Go back one and return the new current id.
    pub fn previous(&mut self) -> Option<&str> {
        if self.order.is_empty() {
            return None;
        }
        self.pos = self.pos.checked_sub(1).unwrap_or(self.order.len() - 1);
        self.current()
    }

    /// Jump to a random preset other than the current one.
    pub fn random(&mut self) -> Option<&str> {
        match self.order.len() {
            0 => None,
            1 => self.current(),
            n => {
                let offset = 1 + (self.next_rand() % (n as u64 - 1)) as usize;
                self.pos = (self.pos + offset) % n;
                self.current()
            }
        }
    }

    /// Make `id` current, adding it to the rotation if missing.
    pub fn set_current(&mut self, id: &str) {
        if let Some(i) = self.order.iter().position(|x| x == id) {
            self.pos = i;
        } else {
            self.pos = (self.pos + 1).min(self.order.len());
            self.order.insert(self.pos, id.to_owned());
        }
    }

    /// Replace the candidates, keeping the current preset if still present.
    pub fn set_candidates(&mut self, candidates: Vec<String>) {
        let current = self.current().map(str::to_owned);
        self.order = candidates;
        self.pos = 0;
        if self.shuffle {
            self.shuffle_order(None);
        }
        if let Some(c) = current {
            if let Some(i) = self.order.iter().position(|x| *x == c) {
                self.pos = i;
            }
        }
    }

    fn next_rand(&mut self) -> u64 {
        // xorshift64*: tiny, deterministic, good enough for shuffling.
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn shuffle_order(&mut self, avoid_first: Option<&str>) {
        for i in (1..self.order.len()).rev() {
            let j = (self.next_rand() % (i as u64 + 1)) as usize;
            self.order.swap(i, j);
        }
        if let Some(avoid) = avoid_first {
            if self.order.len() > 1 && self.order[0] == avoid {
                self.order.swap(0, 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("p{i}")).collect()
    }

    #[test]
    fn sequential_wraps() {
        let mut p = Playlist::new(ids(3), false, 1);
        assert_eq!(p.current(), Some("p0"));
        assert_eq!(p.advance(), Some("p1"));
        assert_eq!(p.advance(), Some("p2"));
        assert_eq!(p.advance(), Some("p0"));
        assert_eq!(p.previous(), Some("p2"));
    }

    #[test]
    fn shuffle_visits_everything_without_immediate_repeat() {
        let mut p = Playlist::new(ids(5), true, 42);
        let mut last = p.current().unwrap().to_owned();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..50 {
            let next = p.advance().unwrap().to_owned();
            assert_ne!(next, last);
            seen.insert(next.clone());
            last = next;
        }
        assert_eq!(seen.len(), 5);
    }

    #[test]
    fn random_never_repeats_current() {
        let mut p = Playlist::new(ids(4), false, 7);
        for _ in 0..20 {
            let before = p.current().unwrap().to_owned();
            assert_ne!(p.random().unwrap(), before);
        }
    }

    #[test]
    fn empty_playlist_is_safe() {
        let mut p = Playlist::new(vec![], true, 1);
        assert_eq!(p.advance(), None);
        assert_eq!(p.previous(), None);
        assert_eq!(p.random(), None);
    }

    #[test]
    fn set_current_inserts_unknown() {
        let mut p = Playlist::new(ids(2), false, 1);
        p.set_current("extra");
        assert_eq!(p.current(), Some("extra"));
        assert_eq!(p.ids().len(), 3);
    }
}
