//! Windowed FFT and mapping onto the log-frequency display axis.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use sonolux_core::audio::bin_position_to_hz;

use super::history::StereoHistory;

/// Spectral tilt applied to the display, in dB per octave, pivoting at
/// [`TILT_PIVOT_HZ`]. Music has roughly pink (−3 dB/oct) spectra, so +3 dB/oct
/// makes it look flat and keeps treble visible.
pub const TILT_DB_PER_OCTAVE: f32 = 3.0;
/// Frequency at which the tilt is 0 dB.
pub const TILT_PIVOT_HZ: f32 = 1_000.0;
/// Power floor added before taking logarithms (−240 dB): keeps silence finite.
const POWER_FLOOR: f32 = 1e-24;
/// Length of the [`low_latency_window`]'s falling edge, seconds (512 samples
/// at 48 kHz). The newest samples weigh almost as much as any, so a sound
/// shows about 10 ms after it arrives instead of half a window later.
pub const WINDOW_FALL_SECS: f32 = 0.0107;

/// Periodic Hann window of length `n`.
pub fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect()
}

/// Asymmetric analysis window of length `n`: a long rising half-Hann, then a
/// falling half-Hann `fall` samples long (at least 2, at most `n / 2`;
/// windows shorter than 4 samples are flat).
///
/// A symmetric Hann window weighs the newest samples at almost nothing, so
/// a sound only shows once it has moved towards the window's centre: about
/// 40 ms late for a 4096-sample window. Putting the window's weight near its
/// end shows sounds about [`WINDOW_FALL_SECS`] after they arrive, while the
/// long rising side keeps the frequency resolution of a long window (an
/// 8192-sample window of this shape resolves bass better than a 4096-sample
/// Hann window and flickers less). The price is somewhat higher side lobes:
/// a pure tone lights a few more bins at the edges.
pub fn low_latency_window(n: usize, fall: usize) -> Vec<f32> {
    if n < 4 {
        return vec![1.0; n];
    }
    let fall = fall.clamp(2, n / 2);
    let rise = n - fall;
    let pi = std::f32::consts::PI;
    (0..n)
        .map(|i| {
            if i < rise {
                0.5 - 0.5 * (pi * i as f32 / rise as f32).cos()
            } else {
                0.5 + 0.5 * (pi * (i - rise) as f32 / fall as f32).cos()
            }
        })
        .collect()
}

/// How one display bin is computed from the FFT.
#[derive(Debug, Clone, Copy)]
enum BinSpec {
    /// The display bin is narrower than an FFT bin: evaluate a smooth
    /// (Catmull-Rom) curve through the FFT magnitudes at this fractional bin.
    Interp(f32),
    /// The display bin spans several FFT bins: average their power, with
    /// fractional weights for the partially covered edge bins.
    Average { first: u32, last: u32, w_first: f32, w_last: f32, inv_width: f32 },
    /// Above the Nyquist frequency.
    Empty,
}

/// FFT of the latest window of both channels, mapped to log-spaced bins with
/// spectral tilt, in dB (0 dB = full-scale sine at the tilt pivot).
pub struct Spectrum {
    size: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    output: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    /// Normalised power per FFT bin, per channel.
    power: [Vec<f32>; 2],
    /// Power normalisation: a full-scale sine centred on a bin reads 1.0.
    norm2: f32,
    map: Vec<BinSpec>,
    /// Tilt as a power gain per display bin.
    tilt: Vec<f32>,
    /// Output in dB per display bin: left, right, mono.
    pub db: [Vec<f32>; 3],
}

impl std::fmt::Debug for Spectrum {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spectrum").field("size", &self.size).field("bins", &self.map.len()).finish()
    }
}

impl Spectrum {
    /// Plan an FFT of `size` samples and the mapping to `bins` display bins
    /// spanning `min_hz..max_hz`.
    pub fn new(size: usize, sample_rate: u32, bins: usize, min_hz: f32, max_hz: f32) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(size);
        let fall = (WINDOW_FALL_SECS * sample_rate as f32).round() as usize;
        let window = low_latency_window(size, fall);
        let n_out = size / 2 + 1;
        let df = sample_rate as f32 / size as f32;
        let nyquist_bin = (size / 2) as f32;

        let mut map = Vec::with_capacity(bins);
        let mut tilt = Vec::with_capacity(bins);
        for i in 0..bins {
            let x0 = i as f32 / bins as f32;
            let x1 = (i + 1) as f32 / bins as f32;
            let xc = (i as f32 + 0.5) / bins as f32;
            let (f_lo, f_hi, f_c) = (
                bin_position_to_hz(x0, min_hz, max_hz),
                bin_position_to_hz(x1, min_hz, max_hz),
                bin_position_to_hz(xc, min_hz, max_hz),
            );
            let (b_lo, b_hi) = (f_lo / df, f_hi / df);
            let spec = if b_lo >= nyquist_bin {
                BinSpec::Empty
            } else if b_hi - b_lo <= 1.0 {
                BinSpec::Interp((f_c / df).min(nyquist_bin))
            } else {
                // FFT bin k covers [k - 0.5, k + 0.5].
                let b_hi = b_hi.min(nyquist_bin + 0.5);
                let first = (b_lo + 0.5).floor();
                let last = (b_hi + 0.5).floor().min(nyquist_bin);
                let w_first = (first + 0.5).min(b_hi) - b_lo;
                let w_last = b_hi - (last - 0.5).max(b_lo);
                BinSpec::Average {
                    first: first as u32,
                    last: last as u32,
                    w_first: w_first.max(0.0),
                    w_last: w_last.max(0.0),
                    inv_width: 1.0 / (b_hi - b_lo),
                }
            };
            map.push(spec);
            let tilt_db = TILT_DB_PER_OCTAVE * (f_c / TILT_PIVOT_HZ).log2();
            tilt.push(10f32.powf(tilt_db / 10.0));
        }

        let wsum: f32 = window.iter().sum();
        let norm = 2.0 / wsum.max(1e-9);
        Self {
            size,
            norm2: norm * norm,
            in_l: fft.make_input_vec(),
            in_r: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            power: [vec![0.0; n_out], vec![0.0; n_out]],
            map,
            tilt,
            db: [vec![-240.0; bins], vec![-240.0; bins], vec![-240.0; bins]],
        }
    }

    /// Analyse the latest window of `history` and refresh [`Spectrum::db`].
    pub fn compute(&mut self, history: &StereoHistory) {
        history.copy_window(0, &mut self.in_l, &mut self.in_r);
        let norm2 = self.norm2;
        for ch in 0..2 {
            let input = if ch == 0 { &mut self.in_l } else { &mut self.in_r };
            for (x, w) in input.iter_mut().zip(&self.window) {
                *x *= w;
            }
            // Cannot fail: every buffer was created by this plan.
            if self.fft.process_with_scratch(input, &mut self.output, &mut self.scratch).is_err() {
                self.output.fill(Complex::new(0.0, 0.0));
            }
            let power = &mut self.power[ch];
            for (p, c) in power.iter_mut().zip(&self.output) {
                *p = c.norm_sqr() * norm2;
            }
            // Replace DC by its neighbour: a DC offset must not light up the bass,
            // and interpolation near 0 Hz stays smooth.
            if power.len() > 1 {
                power[0] = power[1];
            }
        }

        let [db_l, db_r, db_m] = &mut self.db;
        for (i, spec) in self.map.iter().enumerate() {
            let (pl, pr) = match *spec {
                BinSpec::Interp(pos) => {
                    (interp_power(&self.power[0], pos), interp_power(&self.power[1], pos))
                }
                BinSpec::Average { first, last, w_first, w_last, inv_width } => (
                    average_power(&self.power[0], first, last, w_first, w_last) * inv_width,
                    average_power(&self.power[1], first, last, w_first, w_last) * inv_width,
                ),
                BinSpec::Empty => (0.0, 0.0),
            };
            let t = self.tilt[i];
            let (pl, pr) = (pl * t, pr * t);
            db_l[i] = power_to_db(pl);
            db_r[i] = power_to_db(pr);
            db_m[i] = power_to_db(0.5 * (pl + pr));
        }
    }
}

#[inline]
fn power_to_db(p: f32) -> f32 {
    10.0 * (p + POWER_FLOOR).log10()
}

/// Catmull-Rom interpolation of magnitudes at fractional FFT bin `pos`,
/// returned as power. Smooth through the bass where display bins are finer
/// than FFT bins (no staircase).
#[inline]
fn interp_power(power: &[f32], pos: f32) -> f32 {
    let last = power.len() as isize - 1;
    let k = pos.floor() as isize;
    let t = pos - k as f32;
    let m = |i: isize| power[i.clamp(0, last) as usize].sqrt();
    let (p0, p1, p2, p3) = (m(k - 1), m(k), m(k + 1), m(k + 2));
    let a = 2.0 * p1;
    let b = p2 - p0;
    let c = 2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3;
    let d = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let mag = 0.5 * (a + t * (b + t * (c + t * d)));
    let mag = mag.max(0.0);
    mag * mag
}

/// Weighted sum of power over FFT bins `first..=last`.
#[inline]
fn average_power(power: &[f32], first: u32, last: u32, w_first: f32, w_last: f32) -> f32 {
    let (first, last) = (first as usize, (last as usize).min(power.len() - 1));
    if first >= last {
        return power[first.min(power.len() - 1)] * (w_first + w_last) * 0.5;
    }
    let inner: f32 = power[first + 1..last].iter().sum();
    power[first] * w_first + inner + power[last] * w_last
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::audio::hz_to_bin_position;

    fn sine_history(freq: f32, amp: f32, rate: u32, n: usize) -> StereoHistory {
        let mut h = StereoHistory::new(n, rate);
        for i in 0..n {
            let s = amp * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin();
            h.push(s, s);
        }
        h
    }

    #[test]
    fn full_scale_sine_reads_zero_db_at_pivot() {
        let mut s = Spectrum::new(4096, 48_000, 512, 30.0, 16_000.0);
        s.compute(&sine_history(1_000.0, 1.0, 48_000, 4096));
        let max = s.db[2].iter().cloned().fold(f32::MIN, f32::max);
        assert!(max > -3.5 && max < 0.5, "peak {max} dB");
    }

    #[test]
    fn bass_interpolation_is_smooth() {
        // A 60 Hz tone: display bins around it must rise and fall without
        // plateaus (neighbouring bins never identical).
        let mut s = Spectrum::new(4096, 48_000, 512, 30.0, 16_000.0);
        s.compute(&sine_history(60.0, 0.5, 48_000, 4096));
        let centre = (hz_to_bin_position(60.0, 30.0, 16_000.0) * 512.0) as usize;
        for i in centre - 10..centre + 10 {
            assert!((s.db[2][i] - s.db[2][i + 1]).abs() > 1e-4, "plateau at {i}");
        }
    }

    #[test]
    fn mapping_covers_all_fft_power_regimes() {
        // Small FFT (coarse everywhere) and huge FFT (fine everywhere) both work.
        for size in [256, 16_384] {
            let mut s = Spectrum::new(size, 44_100, 512, 30.0, 16_000.0);
            s.compute(&sine_history(2_000.0, 0.5, 44_100, size));
            assert!(s.db.iter().all(|v| v.iter().all(|x| x.is_finite())));
        }
    }
}
