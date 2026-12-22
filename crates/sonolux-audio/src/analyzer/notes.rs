//! Note onsets (a key pressed, a string plucked, a sung syllable) and a
//! sustained-noise level, on the onset detector's 100 Hz hop.
//!
//! Drums and beats leave melodies invisible: a piano passage has no kick or
//! snare. Here a larger window (~43 ms, weighted towards its newest samples
//! like the spectrum's, so it shows sounds ~10 ms after they arrive)
//! resolves harmonics between 180 Hz and 5 kHz. A note makes a few bins (its
//! harmonics) rise sharply; noise (snares, hats, a riser) makes many bins
//! rise a little. So the note flux is the mean rise of the band's top tenth
//! of bins, and a note also needs most of the band's rise to sit in those
//! bins. A note fires when the flux crosses an adaptive threshold (median +
//! k·MAD of the last second, above a floor and a decaying echo of the
//! previous note, and higher while lasting noise plays). Its pitch is the
//! lowest strongly rising peak, which is usually the fundamental.
//!
//! The noise level follows noise that lasts, such as a riser or rain-like
//! hiss: the spectral flatness of 1–12 kHz times that band's loudness,
//! rising over ~0.3 s, so the brief noise of a snare or hi-hat barely
//! moves it.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

use super::drums::{median_mad, pulse_at_hit, RUN_HOPS};
use super::onset::ODF_RATE_HZ;
use super::spectrum::{low_latency_window, WINDOW_FALL_SECS};

/// Window length in seconds (rounded up to a power of two: 2048 at 48 kHz).
const WINDOW_SECS: f32 = 0.04;
/// Notes are looked for between these frequencies.
const NOTE_LO_HZ: f32 = 180.0;
const NOTE_HI_HZ: f32 = 5000.0;
/// Hops between the compared spectra (20 ms).
const LAG: usize = 2;
/// Log compression, as in the onset detector: `ln(1 + GAMMA · mag / ref)`.
const GAMMA: f32 = 10.0;
/// The reference (loudest recent bin) falls by this many dB per second...
const REFERENCE_RELEASE_DB_PER_SEC: f32 = 3.0;
/// ...but not below this (linear magnitude, -50 dBFS).
const REFERENCE_FLOOR: f32 = 0.003;
/// The note flux is the mean rise of this share of the band's bins (the
/// largest rises).
const TOP_SHARE: f32 = 0.1;
/// A note needs at least this share of the band's rise in those bins.
const MIN_CONCENTRATION: f32 = 0.45;
/// Threshold: median + `K` · MAD (as a standard deviation) of the last
/// [`HISTORY_SECS`], at least [`FLOOR`].
const K: f32 = 2.0;
const FLOOR: f32 = 0.08;
const HISTORY_SECS: f32 = 1.0;
/// A note must also exceed this share of the previous note's flux, decaying
/// with [`ECHO_SECS`].
const ECHO: f32 = 0.5;
const ECHO_SECS: f32 = 0.06;
/// At full noise level the threshold is this much higher (×(1 + this)).
const NOISE_RAISE: f32 = 1.5;
/// Minimum time between notes (seconds).
const MIN_SPACING_SECS: f32 = 0.06;
/// Decay time constant of the note pulse (seconds).
const PULSE_DECAY_SECS: f32 = 0.15;
/// A peak counts for the pitch if its rise is at least this share of the
/// largest peak rise.
const PITCH_RISE_SHARE: f32 = 0.5;
/// The noise level's band.
const NOISE_LO_HZ: f32 = 1000.0;
const NOISE_HI_HZ: f32 = 12_000.0;
/// Flatness (geometric over arithmetic mean of power) mapped to 0..1:
/// tones and silence-like spectra sit near 0, white noise near 0.56.
const FLATNESS_LO: f32 = 0.12;
const FLATNESS_HI: f32 = 0.45;
/// The band's mean log-compressed magnitude that counts as fully loud.
const NOISE_LOUD: f32 = 0.6;
/// Rise and fall time constants of the noise level (seconds).
const NOISE_ATTACK_SECS: f32 = 0.3;
const NOISE_RELEASE_SECS: f32 = 0.5;

/// Finds note onsets and measures sustained noise. Feed mono samples with
/// [`push`](Self::push); read [`pulse`](Self::pulse),
/// [`pitch_hz`](Self::pitch_hz) and [`noise`](Self::noise).
pub struct NoteDetector {
    hop: usize,
    since_hop: usize,
    ring: Vec<f32>,
    ring_pos: usize,
    window: Vec<f32>,
    fft: Arc<dyn RealToComplex<f32>>,
    input: Vec<f32>,
    output: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    norm: f32,
    /// Note band, FFT bins.
    lo: usize,
    hi: usize,
    /// Noise band, FFT bins.
    noise_lo: usize,
    noise_hi: usize,
    df: f32,
    reference: f32,
    reference_release: f32,
    /// This hop's log-compressed magnitudes, bins 0..=hi.
    now: Vec<f32>,
    /// The last [`LAG`] hops' max-filtered magnitudes.
    past: Vec<f32>,
    past_slot: usize,
    rise: Vec<f32>,
    sorted: Vec<f32>,
    history: Vec<f32>,
    history_pos: usize,
    median_scratch: Vec<f32>,
    /// Hops the flux has been above the threshold (0 below it).
    above_for: u32,
    /// Whether this run above the threshold already gave a note.
    fired: bool,
    since_hit: f32,
    last_flux: f32,
    pulse: f32,
    pulse_decay: f32,
    pitch_hz: f32,
    hits: u32,
    noise: f32,
    noise_attack: f32,
    noise_release: f32,
    frame_secs: f32,
    gated: bool,
    sensitivity: f32,
}

impl std::fmt::Debug for NoteDetector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteDetector")
            .field("hits", &self.hits)
            .field("pitch_hz", &self.pitch_hz)
            .field("noise", &self.noise)
            .finish_non_exhaustive()
    }
}

impl NoteDetector {
    /// Detector for mono input at `sample_rate`.
    pub fn new(sample_rate: u32) -> Self {
        let rate = sample_rate.max(1000) as f32;
        let hop = (rate / ODF_RATE_HZ).round().max(1.0) as usize;
        let frame_secs = hop as f32 / rate;
        let win = ((rate * WINDOW_SECS) as usize).next_power_of_two().max(256);
        let fall = (WINDOW_FALL_SECS * rate).round() as usize;
        let window = low_latency_window(win, fall);
        let norm = 2.0 / window.iter().sum::<f32>().max(1e-9);
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(win);
        let df = rate / win as f32;
        let n_bins = win / 2 + 1;
        let bin = |hz: f32| ((hz / df).round() as usize).clamp(2, n_bins - 3);
        let (lo, hi) = (bin(NOTE_LO_HZ), bin(NOTE_HI_HZ));
        let (noise_lo, noise_hi) = (bin(NOISE_LO_HZ), bin(NOISE_HI_HZ));
        let width = hi.max(noise_hi) + 2;
        let history_len = (HISTORY_SECS / frame_secs).round().max(8.0) as usize;
        Self {
            hop,
            since_hop: 0,
            ring: vec![0.0; win],
            ring_pos: 0,
            window,
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            norm,
            lo,
            hi,
            noise_lo,
            noise_hi,
            df,
            reference: REFERENCE_FLOOR,
            reference_release: 10f32.powf(-REFERENCE_RELEASE_DB_PER_SEC / 20.0 * frame_secs),
            now: vec![0.0; width],
            past: vec![0.0; LAG * width],
            past_slot: 0,
            rise: vec![0.0; width],
            sorted: Vec::with_capacity(hi - lo + 1),
            history: vec![0.0; history_len],
            history_pos: 0,
            median_scratch: Vec::with_capacity(history_len),
            above_for: 0,
            fired: false,
            since_hit: 10.0,
            last_flux: 0.0,
            pulse: 0.0,
            pulse_decay: (-frame_secs / PULSE_DECAY_SECS).exp(),
            pitch_hz: 0.0,
            hits: 0,
            noise: 0.0,
            noise_attack: 1.0 - (-frame_secs / NOISE_ATTACK_SECS).exp(),
            noise_release: 1.0 - (-frame_secs / NOISE_RELEASE_SECS).exp(),
            frame_secs,
            gated: true,
            sensitivity: 1.0,
        }
    }

    /// While the input is below the noise gate no notes fire and the noise
    /// level falls.
    pub fn set_gated(&mut self, gated: bool) {
        self.gated = gated;
    }

    /// Sensitivity multiplier (higher = more notes).
    pub fn set_sensitivity(&mut self, s: f32) {
        self.sensitivity = if s.is_finite() { s.clamp(0.05, 20.0) } else { 1.0 };
    }

    /// The note pulse: 0.4..1 at a note (louder onsets higher), decaying
    /// towards 0.
    pub fn pulse(&self) -> f32 {
        self.pulse
    }

    /// Pitch of the latest note in Hz (0 before the first).
    pub fn pitch_hz(&self) -> f32 {
        self.pitch_hz
    }

    /// Sustained noise, 0..1.
    pub fn noise(&self) -> f32 {
        self.noise
    }

    /// Feed one mono sample.
    #[inline]
    pub fn push(&mut self, x: f32) {
        self.ring[self.ring_pos] = x;
        self.ring_pos += 1;
        if self.ring_pos == self.ring.len() {
            self.ring_pos = 0;
        }
        self.since_hop += 1;
        if self.since_hop >= self.hop {
            self.since_hop = 0;
            self.process_frame();
        }
    }

    fn process_frame(&mut self) {
        let (tail, head) = self.ring.split_at(self.ring_pos);
        for ((dst, &x), &w) in self.input.iter_mut().zip(head.iter().chain(tail)).zip(&self.window) {
            *dst = x * w;
        }
        if self.fft.process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch).is_err() {
            return;
        }
        let width = self.now.len();
        let mut peak = 0.0f32;
        for k in 0..width {
            let mag = self.output.get(k).map_or(0.0, |c| c.norm()) * self.norm;
            self.now[k] = mag;
            if (self.lo..=self.noise_hi.max(self.hi)).contains(&k) {
                peak = peak.max(mag);
            }
        }
        if peak.is_finite() {
            self.reference = (self.reference * self.reference_release).max(peak).max(REFERENCE_FLOOR);
        }
        let noise_target = if self.gated { 0.0 } else { self.noise_level() };
        let rate = if noise_target > self.noise { self.noise_attack } else { self.noise_release };
        self.noise += (noise_target - self.noise) * rate;

        let scale = GAMMA / self.reference;
        for v in &mut self.now {
            *v = (1.0 + scale * *v).ln();
        }
        let slot = self.past_slot * width;
        for k in self.lo..=self.hi {
            self.rise[k] = (self.now[k] - self.past[slot + k]).max(0.0);
        }
        for k in 0..width {
            let a = self.now[k.saturating_sub(1)];
            let b = self.now[(k + 1).min(width - 1)];
            self.past[slot + k] = a.max(self.now[k]).max(b);
        }
        self.past_slot = (self.past_slot + 1) % LAG;

        // Note flux: the mean of the largest rises, and how much of the
        // band's rise they hold.
        self.sorted.clear();
        self.sorted.extend_from_slice(&self.rise[self.lo..=self.hi]);
        let total: f32 = self.sorted.iter().sum();
        let top = ((self.sorted.len() as f32 * TOP_SHARE).round() as usize).clamp(1, self.sorted.len());
        let pivot = self.sorted.len() - top;
        self.sorted.select_nth_unstable_by(pivot, f32::total_cmp);
        let top_sum: f32 = self.sorted[pivot..].iter().sum();
        let flux = top_sum / top as f32;
        let concentration = if total > 1e-6 { top_sum / total } else { 0.0 };

        self.since_hit += self.frame_secs;
        self.pulse *= self.pulse_decay;
        let (centre, spread) = median_mad(&self.history, &mut self.median_scratch);
        let echo = ECHO * self.last_flux * (-self.since_hit / ECHO_SECS).exp();
        // Noise makes random bins rise from hop to hop, a few of them
        // sharply, so lasting noise raises the bar.
        let threshold = (centre + K / self.sensitivity * spread).max(FLOOR / self.sensitivity).max(echo)
            * (1.0 + NOISE_RAISE * self.noise);
        let above = flux > threshold;
        // One note per run above the threshold, on the first hop where
        // everything holds, within the run's first two hops: a loud attack
        // can spread its rise widely for a hop before its harmonics stand out.
        self.above_for = if above { self.above_for.saturating_add(1) } else { 0 };
        if !above {
            self.fired = false;
        }
        if above
            && self.above_for <= RUN_HOPS
            && !self.fired
            && !self.gated
            && concentration >= MIN_CONCENTRATION
            && self.since_hit >= MIN_SPACING_SECS
        {
            if let Some(hz) = self.pitch() {
                self.pitch_hz = hz;
            }
            self.hits = self.hits.wrapping_add(1);
            self.since_hit = 0.0;
            self.last_flux = flux;
            // 0.4 at the threshold, 1 at twice its height above the centre.
            let accent = ((flux - centre) / (threshold - centre).max(1e-6) - 1.0).clamp(0.0, 1.0);
            self.pulse = pulse_at_hit(self.pulse, accent);
            self.fired = true;
        }
        self.history[self.history_pos] = flux;
        self.history_pos = (self.history_pos + 1) % self.history.len();
    }

    /// The lowest peak that rose by at least [`PITCH_RISE_SHARE`] of the
    /// largest peak rise, in Hz (refined between bins).
    fn pitch(&self) -> Option<f32> {
        let is_peak = |k: usize| self.now[k] >= self.now[k - 1] && self.now[k] >= self.now[k + 1];
        let best = (self.lo..=self.hi).filter(|&k| is_peak(k)).map(|k| self.rise[k]).fold(0.0f32, f32::max);
        if best <= 0.0 {
            return None;
        }
        let k = (self.lo..=self.hi).find(|&k| is_peak(k) && self.rise[k] >= PITCH_RISE_SHARE * best)?;
        let (a, b, c) = (self.now[k - 1], self.now[k], self.now[k + 1]);
        let den = a - 2.0 * b + c;
        let offset = if den.abs() > 1e-9 { (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { 0.0 };
        Some((k as f32 + offset) * self.df)
    }

    /// Sustained-noise target from this hop's linear magnitudes (before
    /// compression): flatness of 1–12 kHz times its loudness.
    fn noise_level(&self) -> f32 {
        let band = &self.now[self.noise_lo..=self.noise_hi];
        let n = band.len() as f32;
        let (mut log_sum, mut sum, mut loud) = (0.0f32, 0.0f32, 0.0f32);
        let scale = GAMMA / self.reference;
        for &m in band {
            let p = m * m + 1e-20;
            log_sum += p.ln();
            sum += p;
            loud += (1.0 + scale * m).ln();
        }
        if sum <= 1e-18 {
            return 0.0;
        }
        let flatness = (log_sum / n).exp() / (sum / n);
        let flat = ((flatness - FLATNESS_LO) / (FLATNESS_HI - FLATNESS_LO)).clamp(0.0, 1.0);
        let loud = (loud / n / NOISE_LOUD).clamp(0.0, 1.0);
        flat * loud
    }
}
