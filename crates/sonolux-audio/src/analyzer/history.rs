//! Ring buffer of the most recent stereo samples.

/// Cut-off of the low-pass used for oscilloscope triggering (Hz). Low enough
/// to lock onto bass fundamentals, high enough to follow melodies.
const TRIGGER_LOWPASS_HZ: f32 = 250.0;

/// Fixed-capacity history of the latest left/right samples, plus a low-passed
/// mono copy used to find stable trigger points for waveforms.
#[derive(Debug, Clone)]
pub struct StereoHistory {
    left: Vec<f32>,
    right: Vec<f32>,
    trigger: Vec<f32>,
    mask: usize,
    /// Index the next sample is written to.
    write: usize,
    /// Number of valid samples (saturates at capacity).
    filled: usize,
    lp_state: [f32; 2],
    lp_coef: f32,
}

impl StereoHistory {
    /// History with room for at least `capacity` samples per channel.
    pub fn new(capacity: usize, sample_rate: u32) -> Self {
        let cap = capacity.max(16).next_power_of_two();
        let lp_coef =
            1.0 - (-2.0 * std::f32::consts::PI * TRIGGER_LOWPASS_HZ / sample_rate.max(1) as f32).exp();
        Self {
            left: vec![0.0; cap],
            right: vec![0.0; cap],
            trigger: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
            filled: 0,
            lp_state: [0.0; 2],
            lp_coef,
        }
    }

    /// Samples per channel the history can hold.
    pub fn capacity(&self) -> usize {
        self.mask + 1
    }

    /// Low-frequency group delay of the trigger low-pass, in samples: a
    /// crossing in the trigger signal happened this much earlier in the audio.
    pub fn trigger_delay(&self) -> usize {
        // Two one-pole stages, each delaying low frequencies by (1 - a) / a.
        (2.0 * (1.0 - self.lp_coef) / self.lp_coef.max(1e-6)).round() as usize
    }

    /// Samples per channel currently held (saturates at the capacity).
    pub fn filled(&self) -> usize {
        self.filled
    }

    /// Append one stereo frame.
    #[inline]
    pub fn push(&mut self, l: f32, r: f32) {
        let i = self.write;
        self.left[i] = l;
        self.right[i] = r;
        // Two cascaded one-pole low-passes (12 dB/oct) on the mono sum.
        let m = 0.5 * (l + r);
        self.lp_state[0] += (m - self.lp_state[0]) * self.lp_coef;
        self.lp_state[1] += (self.lp_state[0] - self.lp_state[1]) * self.lp_coef;
        // Flush denormals so a fading filter never slows the CPU down.
        for s in &mut self.lp_state {
            if s.abs() < 1e-20 {
                *s = 0.0;
            }
        }
        self.trigger[i] = self.lp_state[1];
        self.write = (i + 1) & self.mask;
        self.filled = (self.filled + 1).min(self.mask + 1);
    }

    /// Ring index of the sample `back` samples before the newest (0 = newest).
    #[inline]
    fn index_back(&self, back: usize) -> usize {
        (self.write.wrapping_sub(1).wrapping_sub(back)) & self.mask
    }

    /// Low-passed mono trigger signal `back` samples before the newest.
    #[inline]
    pub fn trigger_back(&self, back: usize) -> f32 {
        self.trigger[self.index_back(back)]
    }

    /// Copy `out_l.len()` samples per channel, in time order, ending `end_back`
    /// samples before the newest sample (0 = up to and including the newest).
    /// Missing history (right after start-up) reads as zeros.
    pub fn copy_window(&self, end_back: usize, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        for j in 0..n {
            // j = 0 is the oldest sample of the window.
            let back = end_back + (n - 1 - j);
            if back >= self.filled {
                out_l[j] = 0.0;
                out_r[j] = 0.0;
            } else {
                let i = self.index_back(back);
                out_l[j] = self.left[i];
                out_r[j] = self.right[i];
            }
        }
    }

    /// Visit the newest `n` frames (oldest first) without copying.
    pub fn for_each_latest(&self, n: usize, mut f: impl FnMut(f32, f32)) {
        let n = n.min(self.filled);
        for back in (0..n).rev() {
            let i = self.index_back(back);
            f(self.left[i], self.right[i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_is_in_time_order_and_wraps() {
        let mut h = StereoHistory::new(8, 48_000);
        for i in 0..13 {
            h.push(i as f32, -(i as f32));
        }
        let mut l = [0.0; 4];
        let mut r = [0.0; 4];
        h.copy_window(0, &mut l, &mut r);
        assert_eq!(l, [9.0, 10.0, 11.0, 12.0]);
        assert_eq!(r, [-9.0, -10.0, -11.0, -12.0]);
        h.copy_window(2, &mut l, &mut r);
        assert_eq!(l, [7.0, 8.0, 9.0, 10.0]);
    }

    #[test]
    fn missing_history_reads_as_zero() {
        let mut h = StereoHistory::new(8, 48_000);
        h.push(1.0, 1.0);
        let mut l = [9.0; 3];
        let mut r = [9.0; 3];
        h.copy_window(0, &mut l, &mut r);
        assert_eq!(l, [0.0, 0.0, 1.0]);
    }
}
