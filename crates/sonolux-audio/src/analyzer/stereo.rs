//! Where the sound sits between the speakers: balance and width.
//!
//! Both come from the newest block of samples (the same one that sets the
//! noise gate), so they follow the music as quickly as the level does.
//!
//! * **Balance** compares the two channels' RMS amplitudes:
//!   `(R - L) / (R + L)`. A sound panned with a linear pan law lands at its
//!   pan position: hard left is -1, a 60 % right pan is 0.6. Loud centred
//!   material (most bass) pulls it towards 0, as it should.
//! * **Width** is `1 - correlation` of the two channels, clamped to 0..1:
//!   0 for mono or a centred sound, about 1 for unrelated channels (wide pads,
//!   reverb) or opposite ones. A sound on one side only is not wide, it is
//!   off-centre, so a one-sided block has width 0 and a balance near ±1.

/// Smoothing of `balance`: quick enough to follow a sound alternating
/// between the ears several times a second, slow enough not to jitter.
pub(super) const BALANCE_SECS: f32 = 0.04;
/// Smoothing of `width`, which describes the mix rather than single notes.
pub(super) const WIDTH_SECS: f32 = 0.2;
/// A channel with less than this fraction of the other's power (-40 dB)
/// counts as silent for `width`.
const ONE_SIDED_POWER: f32 = 1e-4;

/// Sums of squares and of products over one block of stereo samples.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct BlockSums {
    /// Sum of left squared.
    pub ll: f32,
    /// Sum of right squared.
    pub rr: f32,
    /// Sum of left times right.
    pub lr: f32,
}

impl BlockSums {
    /// Add one sample pair.
    #[inline]
    pub(super) fn add(&mut self, l: f32, r: f32) {
        self.ll += l * l;
        self.rr += r * r;
        self.lr += l * r;
    }

    /// The unsmoothed balance, -1 (left) .. 1 (right); 0 for silence.
    pub(super) fn balance(&self) -> f32 {
        let (l, r) = (self.ll.max(0.0).sqrt(), self.rr.max(0.0).sqrt());
        let b = (r - l) / (l + r);
        if l + r > 1e-9 && b.is_finite() {
            b.clamp(-1.0, 1.0)
        } else {
            0.0
        }
    }

    /// The unsmoothed width, 0 (same signal) .. 1 (unrelated or opposite).
    pub(super) fn width(&self) -> f32 {
        let (lo, hi) = (self.ll.min(self.rr), self.ll.max(self.rr));
        // Also false for NaN: no usable signal.
        let usable = hi > 1e-12 && lo >= ONE_SIDED_POWER * hi;
        if !usable {
            return 0.0;
        }
        let corr = self.lr / (self.ll * self.rr).sqrt();
        if corr.is_finite() {
            (1.0 - corr).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sums(pairs: impl Iterator<Item = (f32, f32)>) -> BlockSums {
        let mut s = BlockSums::default();
        for (l, r) in pairs {
            s.add(l, r);
        }
        s
    }

    fn sine(n: usize, f: f32) -> impl Iterator<Item = f32> {
        (0..n).map(move |i| (i as f32 * f * std::f32::consts::TAU / 48_000.0).sin())
    }

    #[test]
    fn balance_follows_the_pan_position() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(sums(sine(4800, 440.0).map(|x| (x, 0.0))).balance(), -1.0));
        assert!(near(sums(sine(4800, 440.0).map(|x| (0.0, x))).balance(), 1.0));
        assert!(near(sums(sine(4800, 440.0).map(|x| (x, x))).balance(), 0.0));
        // Linear pan law: gains 1 - p and 1 + p.
        for p in [-0.8f32, -0.3, 0.25, 0.6] {
            let b = sums(sine(4800, 440.0).map(|x| (x * (1.0 - p), x * (1.0 + p)))).balance();
            assert!(near(b, p), "pan {p}: balance {b}");
        }
    }

    #[test]
    fn width_is_zero_for_mono_and_one_sided_sound_and_high_for_unrelated_channels() {
        assert_eq!(sums(sine(4800, 440.0).map(|x| (x, x))).width(), 0.0);
        assert_eq!(sums(sine(4800, 440.0).map(|x| (x, 0.5 * x))).width(), 0.0);
        assert_eq!(sums(sine(4800, 440.0).map(|x| (x, 0.0))).width(), 0.0);
        // Two different notes: nearly uncorrelated.
        let w = sums(sine(4800, 440.0).zip(sine(4800, 523.0))).width();
        assert!(w > 0.9, "unrelated channels: width {w}");
        // Opposite polarity: as wide as it gets.
        assert_eq!(sums(sine(4800, 440.0).map(|x| (x, -x))).width(), 1.0);
    }

    #[test]
    fn silence_and_hostile_sums_give_neutral_values() {
        let zero = BlockSums::default();
        assert_eq!((zero.balance(), zero.width()), (0.0, 0.0));
        for v in [f32::NAN, f32::INFINITY, -1.0, f32::MAX] {
            let s = BlockSums { ll: v, rr: v, lr: v };
            let (b, w) = (s.balance(), s.width());
            assert!(b.is_finite() && (-1.0..=1.0).contains(&b), "{v}: balance {b}");
            assert!(w.is_finite() && (0.0..=1.0).contains(&w), "{v}: width {w}");
        }
    }
}
