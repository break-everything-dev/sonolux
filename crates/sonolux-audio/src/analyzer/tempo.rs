//! Tempo estimation by autocorrelation of the onset envelope.
//!
//! The onset detection function (ODF) arrives at a fixed frame rate (about
//! 100 Hz). Every half second the latest ~7.7 s are autocorrelated (via FFT),
//! candidate beat periods in 70..180 BPM are scored together with their
//! multiples (a real beat period also correlates at 2x and 4x the lag), with
//! a mild preference for moderate tempi. The winner is refined to sub-frame
//! precision from its 4x multiple and passed through hysteresis so the
//! reported tempo is stable and does not jump between octaves.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

/// Lowest reported tempo.
pub const MIN_BPM: f32 = 70.0;
/// Highest reported tempo.
pub const MAX_BPM: f32 = 180.0;
/// Seconds of onset history used for each estimate.
pub const TEMPO_WINDOW_SECS: f32 = 7.7;
/// Tempo preference centre (BPM) used to break octave ties.
const PRIOR_CENTRE_BPM: f32 = 120.0;
/// Width of the preference in octaves (one standard deviation).
const PRIOR_WIDTH_OCTAVES: f32 = 1.0;
/// Minimum normalised autocorrelation for an estimate to count.
const MIN_CONFIDENCE: f32 = 0.12;
/// Relative difference below which two estimates are "the same tempo".
const SAME_TEMPO: f32 = 0.035;
/// Prefer half the winning lag (double tempo) when it correlates at least
/// this well relative to the winner.
const HALF_LAG_RATIO: f32 = 0.85;
/// Consecutive agreeing estimates needed to switch to a new tempo.
const SWITCH_VOTES: u32 = 3;
/// Votes needed when the new tempo is an octave (x2, x1/2) or x3/2 away from
/// the current one: such disagreements are usually estimation errors.
const OCTAVE_SWITCH_VOTES: u32 = 8;

/// Autocorrelation tempo estimator with hysteresis.
pub struct TempoEstimator {
    frame_rate: f32,
    len: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    time: Vec<f32>,
    freq: Vec<Complex<f32>>,
    scratch_fwd: Vec<Complex<f32>>,
    scratch_inv: Vec<Complex<f32>>,
    acf: Vec<f32>,
    bpm: f32,
    confidence: f32,
    candidate: f32,
    votes: u32,
}

impl std::fmt::Debug for TempoEstimator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TempoEstimator")
            .field("bpm", &self.bpm)
            .field("confidence", &self.confidence)
            .finish()
    }
}

impl TempoEstimator {
    /// Estimator for an ODF arriving at `frame_rate` frames per second.
    pub fn new(frame_rate: f32) -> Self {
        let len = Self::frames_needed(frame_rate);
        let fft_len = (2 * len).next_power_of_two();
        let mut planner = RealFftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(fft_len);
        let inv = planner.plan_fft_inverse(fft_len);
        Self {
            frame_rate,
            len,
            time: fwd.make_input_vec(),
            freq: fwd.make_output_vec(),
            scratch_fwd: fwd.make_scratch_vec(),
            scratch_inv: inv.make_scratch_vec(),
            acf: inv.make_output_vec(),
            fwd,
            inv,
            bpm: 0.0,
            confidence: 0.0,
            candidate: 0.0,
            votes: 0,
        }
    }

    /// ODF frames used per estimate.
    pub fn frames_needed(frame_rate: f32) -> usize {
        (TEMPO_WINDOW_SECS * frame_rate).round() as usize
    }

    /// Current tempo (0 = unknown).
    pub fn bpm(&self) -> f32 {
        self.bpm
    }

    /// Forget the tempo.
    pub fn reset(&mut self) {
        self.bpm = 0.0;
        self.confidence = 0.0;
        self.candidate = 0.0;
        self.votes = 0;
    }

    /// Estimate from the latest ODF values, oldest first. `odf` must yield
    /// at least [`TempoEstimator::frames_needed`] values (extra are ignored).
    pub fn estimate(&mut self, odf: impl Iterator<Item = f32>) {
        // 1. Mean-removed ODF, zero padded (padding to >= 2x avoids circular wrap).
        self.time.fill(0.0);
        let mut n = 0;
        for (dst, v) in self.time.iter_mut().zip(odf.take(self.len)) {
            *dst = v;
            n += 1;
        }
        if n < self.len {
            return;
        }
        // Light binomial smoothing (σ = 1 frame): onset peaks of real music
        // span a few frames, and it makes fractional periods correlate at
        // both neighbouring integer lags.
        let (mut a, mut b) = (self.time[0], self.time[0]);
        for i in 0..n {
            let c = self.time[i];
            let d = self.time[(i + 1).min(n - 1)];
            let e = self.time[(i + 2).min(n - 1)];
            // Output at i-? is centred; a constant group delay is irrelevant
            // for autocorrelation.
            self.time[i] = (a + 4.0 * b + 6.0 * c + 4.0 * d + e) / 16.0;
            a = b;
            b = c;
        }
        let mean = self.time[..n].iter().sum::<f32>() / n as f32;
        for v in &mut self.time[..n] {
            *v -= mean;
        }

        // 2. Autocorrelation = IFFT(|FFT|^2).
        if self.fwd.process_with_scratch(&mut self.time, &mut self.freq, &mut self.scratch_fwd).is_err() {
            return;
        }
        for c in &mut self.freq {
            *c = Complex::new(c.norm_sqr(), 0.0);
        }
        if self.inv.process_with_scratch(&mut self.freq, &mut self.acf, &mut self.scratch_inv).is_err() {
            return;
        }
        let energy = self.acf[0];
        if energy <= 1e-12 || !energy.is_finite() {
            return;
        }
        // Unbiased, normalised: acf[0] = 1.
        for (lag, v) in self.acf.iter_mut().enumerate().take(n) {
            *v = *v / energy * n as f32 / (n - lag) as f32;
        }

        // 3. Score candidate periods.
        let fr = self.frame_rate;
        let lag_min = (60.0 * fr / MAX_BPM).floor().max(2.0) as usize;
        let lag_max = (60.0 * fr / MIN_BPM).ceil() as usize;
        let acf_len = n.min(self.acf.len());
        let mut best = (0usize, f32::MIN, 0.0f32);
        for lag in lag_min..=lag_max {
            // ±1 frame tolerance: true periods are rarely whole frames.
            let local = local_max(&self.acf[..acf_len], lag, 1);
            let s2 = local_max(&self.acf[..acf_len], 2 * lag, 1);
            let s4 = local_max(&self.acf[..acf_len], 4 * lag, 2);
            let bpm = 60.0 * fr / lag as f32;
            let prior = (-0.5 * ((bpm / PRIOR_CENTRE_BPM).log2() / PRIOR_WIDTH_OCTAVES).powi(2)).exp();
            let score = (local + 0.5 * s2 + 0.25 * s4) * (0.6 + 0.4 * prior);
            if score > best.1 {
                best = (lag, score, local);
            }
        }
        let (mut lag, _, mut confidence) = best;
        if lag == 0 {
            return;
        }
        // Octave check: if half the lag correlates almost as well and is still
        // a valid tempo, the winner was a multiple of the real beat period.
        let half = lag / 2;
        if half >= lag_min {
            let half_corr = local_max(&self.acf[..acf_len], half, 1);
            if half_corr >= HALF_LAG_RATIO * confidence {
                lag = half;
                confidence = half_corr;
            }
        }
        self.confidence = confidence;
        if confidence < MIN_CONFIDENCE {
            return;
        }

        // 4. Refine from the highest multiple available (4x lag = 4x precision).
        let period = [4usize, 2, 1]
            .into_iter()
            .find_map(|m| refine_peak(&self.acf[..acf_len], m * lag, m).map(|p| p / m as f32))
            .unwrap_or(lag as f32);
        let estimate = 60.0 * fr / period;
        if !(MIN_BPM * 0.97..=MAX_BPM * 1.03).contains(&estimate) {
            return;
        }
        self.vote(estimate.clamp(MIN_BPM, MAX_BPM));
    }

    /// Hysteresis: track small drifts smoothly, switch to a different tempo
    /// only after repeated agreement (more for octave-related tempi).
    fn vote(&mut self, estimate: f32) {
        let same = |a: f32, b: f32| (a - b).abs() / b.max(1.0) < SAME_TEMPO;
        if self.bpm > 0.0 && same(estimate, self.bpm) {
            self.bpm += 0.35 * (estimate - self.bpm);
            self.votes = 0;
            return;
        }
        if self.candidate > 0.0 && same(estimate, self.candidate) {
            self.votes += 1;
            self.candidate += 0.5 * (estimate - self.candidate);
        } else {
            self.candidate = estimate;
            self.votes = 1;
        }
        let needed = if self.bpm == 0.0 {
            2
        } else if is_related(self.candidate, self.bpm) {
            OCTAVE_SWITCH_VOTES
        } else {
            SWITCH_VOTES
        };
        if self.votes >= needed {
            self.bpm = self.candidate;
            self.votes = 0;
        }
    }
}

/// True when `a` and `b` are related by 2, 1/2, 3/2 or 2/3.
fn is_related(a: f32, b: f32) -> bool {
    let r = a / b;
    [2.0f32, 0.5, 1.5, 2.0 / 3.0, 3.0, 1.0 / 3.0].iter().any(|k| (r / k - 1.0).abs() < 0.06)
}

/// Peak value within `±tol` of `centre`, refined between integer lags by
/// parabolic interpolation (0 if out of range). Fractional beat periods
/// otherwise read lower than their whole-number multiples.
fn local_max(acf: &[f32], centre: usize, tol: usize) -> f32 {
    if centre + tol + 1 >= acf.len() || centre < tol + 1 {
        return 0.0;
    }
    let (mut k, mut best) = (centre, f32::MIN);
    for (i, &v) in acf.iter().enumerate().take(centre + tol + 1).skip(centre - tol) {
        if v > best {
            best = v;
            k = i;
        }
    }
    let (a, b, c) = (acf[k - 1], acf[k], acf[k + 1]);
    let denom = a - 2.0 * b + c;
    let refined = if b >= a && b >= c && denom < -1e-9 {
        let delta = (0.5 * (a - c) / denom).clamp(-0.5, 0.5);
        b - 0.25 * (a - c) * delta
    } else {
        b
    };
    refined.max(0.0)
}

/// Sub-sample position of the peak within `±tol` of `centre`, via parabolic
/// interpolation. `None` when out of range or not a local maximum.
fn refine_peak(acf: &[f32], centre: usize, tol: usize) -> Option<f32> {
    let lo = centre.checked_sub(tol)?.max(1);
    let hi = centre + tol;
    if hi + 1 >= acf.len() {
        return None;
    }
    let (mut k, mut best) = (lo, f32::MIN);
    for (i, &v) in acf.iter().enumerate().take(hi + 1).skip(lo) {
        if v > best {
            best = v;
            k = i;
        }
    }
    let (a, b, c) = (acf[k - 1], acf[k], acf[k + 1]);
    if b < a || b < c {
        return None;
    }
    let denom = a - 2.0 * b + c;
    let delta = if denom.abs() > 1e-9 { 0.5 * (a - c) / denom } else { 0.0 };
    Some(k as f32 + delta.clamp(-0.5, 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Onset-like pulses (instant rise, fast decay) on the beat, weaker ones
    /// on the off-beat, at exact fractional positions.
    fn pulses(bpm: f32, fr: f32, n: usize, offbeat: f32) -> Vec<f32> {
        let period = 60.0 * fr / bpm;
        (0..n)
            .map(|i| {
                let t = i as f32 / period;
                let since_beat = t.fract() * period;
                let since_off = (t + 0.5).fract() * period;
                (-since_beat / 1.5).exp() + offbeat * (-since_off / 1.5).exp()
            })
            .collect()
    }

    #[test]
    fn finds_tempo_of_pulse_train() {
        for bpm in [72.0, 95.0, 120.0, 128.0, 140.0, 174.0] {
            let fr = 100.0;
            let mut t = TempoEstimator::new(fr);
            let odf = pulses(bpm, fr, TempoEstimator::frames_needed(fr), 0.4);
            for _ in 0..4 {
                t.estimate(odf.iter().cloned());
            }
            assert!((t.bpm() - bpm).abs() / bpm < 0.02, "expected {bpm}, got {}", t.bpm());
        }
    }

    #[test]
    fn ignores_noise() {
        let fr = 100.0;
        let mut t = TempoEstimator::new(fr);
        let mut x = 12345u32;
        let odf: Vec<f32> = (0..TempoEstimator::frames_needed(fr))
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x as f32 / u32::MAX as f32) * 0.1
            })
            .collect();
        for _ in 0..4 {
            t.estimate(odf.iter().cloned());
        }
        assert_eq!(t.bpm(), 0.0);
    }

    #[test]
    fn related_tempi() {
        assert!(is_related(240.0, 120.0));
        assert!(is_related(80.0, 120.0));
        assert!(!is_related(126.0, 120.0));
    }
}
