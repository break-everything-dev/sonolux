//! Onset and beat detection on a fixed hop, independent of the render rate.
//!
//! Mono samples are analysed in short Hann windows (~21 ms) every ~10 ms.
//! Each frame's log-compressed magnitude spectrum is compared with the frame
//! [`FLUX_LAG`] hops earlier, maximum-filtered across neighbouring bins (so
//! pitch sweeps and vibrato do not count as onsets). The mean of the
//! increases is the spectral flux; the low band (kick drums, bass) dominates
//! the beat detection function (ODF).
//!
//! A beat fires when the ODF crosses an adaptive threshold: the recent mean
//! plus k standard deviations, at least an absolute floor, at least a
//! decaying echo of the previous beat, and, once a tempo is known, raised for
//! onsets that fall between the expected beats (off-beat bass notes, hats).
//! Firing on the crossing instead of the peak keeps latency low (~10-30 ms).

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

use super::drums::Drums;
use super::spectrum::hann;
use super::tempo::TempoEstimator;

/// ODF frames per second (hop = sample_rate / this).
pub const ODF_RATE_HZ: f32 = 100.0;
/// Analysis window length in seconds (rounded up to a power of two).
const WINDOW_SECS: f32 = 0.021;
/// Upper edge of the "low" band that dominates beat detection.
pub const LOW_BAND_HZ: f32 = 180.0;
/// Highest frequency considered for flux at all.
const MAX_FLUX_HZ: f32 = 12_000.0;
/// Weight of the flux above [`LOW_BAND_HZ`] in the beat ODF.
const HIGH_WEIGHT: f32 = 0.25;
/// Log compression: `ln(1 + GAMMA * magnitude / reference)`. Gentle, so that
/// faint leakage into an empty band (e.g. the click of a pluck in the bass
/// range) is not inflated into a big relative rise.
const GAMMA: f32 = 10.0;
/// The reference is the loudest bin seen recently: it follows louder frames
/// instantly and falls by this many dB per second.
const REFERENCE_RELEASE_DB_PER_SEC: f32 = 3.0;
/// Lowest reference (linear magnitude, -50 dBFS): quieter input is not
/// amplified further.
const REFERENCE_FLOOR: f32 = 0.003;
/// Frames between the compared spectra. Spanning ~30 ms catches attacks that
/// ramp up over a few frames (e.g. sidechain-ducked kicks).
pub const FLUX_LAG: usize = 3;
/// Seconds of ODF history for the adaptive threshold.
const THRESHOLD_SECS: f32 = 1.0;
/// Threshold = mean + `THRESHOLD_K / beat_sensitivity` · std.
const THRESHOLD_K: f32 = 1.6;
/// Absolute ODF floor for beats (in log-flux units): steady pads and hiss
/// never reach it.
const BEAT_FLOOR: f32 = 0.25;
/// Once a tempo is known, the threshold is multiplied by up to
/// `1 + OFF_GRID_PENALTY` for onsets far from the expected beat times.
const OFF_GRID_PENALTY: f32 = 1.0;
/// Distance from the beat grid (in beat periods) where the penalty starts...
const GRID_TOLERANCE: f32 = 0.12;
/// ...and where it is complete.
const GRID_FULL_PENALTY: f32 = 0.3;
/// After a beat, later onsets must exceed this fraction of its strength,
/// decaying with [`ECHO_SECS`]: 49 % after 250 ms, 24 % after 500 ms. This
/// keeps off-beat bass notes from stealing the beat before the tempo is
/// known, while equally strong hits 250 ms apart still count.
const ECHO_FRACTION: f32 = 1.0;
/// Time constant of the post-beat echo threshold.
const ECHO_SECS: f32 = 0.35;
/// An onset this many times stronger than the previous beat counts even
/// within [`MIN_BEAT_SPACING_SECS`]: the previous "beat" was a weak off-beat
/// and must not lock the real one out.
const OVERRIDE_RATIO: f32 = 2.0;
/// Minimum time between two beats.
pub const MIN_BEAT_SPACING_SECS: f32 = 0.25;
/// Beats that must have been detected within the tempo window before a
/// tempo estimate is trusted: periodic swells in beatless music (pads, LFOs)
/// must not produce a BPM.
const MIN_BEATS_FOR_TEMPO: usize = 4;
/// Seconds between tempo estimates.
const TEMPO_INTERVAL_SECS: f32 = 0.5;
/// Decay time constant of the full-band flux reference used to normalise
/// `onset` to 0..1.
const ONSET_REF_DECAY_SECS: f32 = 4.0;

/// Fixed-hop onset detector, beat picker and tempo tracker.
pub struct OnsetDetector {
    hop: usize,
    frame_rate: f32,
    ring: Vec<f32>,
    ring_pos: usize,
    since_hop: usize,
    window: Vec<f32>,
    fft: Arc<dyn RealToComplex<f32>>,
    input: Vec<f32>,
    output: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    norm: f32,
    /// The last [`FLUX_LAG`] log spectra, maximum-filtered across ±1 bin.
    past_log: Vec<f32>,
    past_slot: usize,
    current_log: Vec<f32>,
    low_bins: usize,
    max_bin: usize,
    /// Beat ODF history (ring), long enough for tempo estimation.
    odf: Vec<f32>,
    odf_pos: usize,
    odf_filled: usize,
    threshold_frames: usize,
    min_spacing_frames: u64,
    echo_decay_per_frame: f32,
    frames: u64,
    last_beat_frame: Option<u64>,
    last_beat_strength: f32,
    /// Still following the ODF up after a beat to record its peak strength.
    tracking_peak: bool,
    /// Whether the previous frame's ODF was above its threshold; a beat
    /// fires on the transition to above.
    was_above: bool,
    tempo: TempoEstimator,
    tempo_interval: u64,
    /// Frame indices of the most recent beats (ring), for MIN_BEATS_FOR_TEMPO.
    recent_beats: [u64; 8],
    recent_beat_pos: usize,
    flux_ref: f32,
    flux_ref_decay: f32,
    /// Linear magnitude that counts as "loud": a peak follower over frames.
    reference_amp: f32,
    reference_release: f32,
    /// True while the analyzer's noise gate is closed: no beats from hiss.
    gated: bool,
    sensitivity: f32,
    /// Beats detected since creation (wraps).
    beats: u32,
    /// Strongest normalised onset since the last [`OnsetDetector::take_onset`].
    onset_peak: f32,
    /// Highest bin with a stored log magnitude (flux and drums).
    top_bin: usize,
    /// This hop's rise per bin (for the drum detectors).
    rise: Vec<f32>,
    /// Kick, snare and hi-hat detectors.
    drums: Drums,
}

impl std::fmt::Debug for OnsetDetector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnsetDetector")
            .field("hop", &self.hop)
            .field("window", &self.window.len())
            .field("beats", &self.beats)
            .field("tempo", &self.tempo)
            .finish()
    }
}

impl OnsetDetector {
    /// Detector for mono input at `sample_rate`.
    pub fn new(sample_rate: u32) -> Self {
        let rate = sample_rate.max(1000) as f32;
        let hop = (rate / ODF_RATE_HZ).round().max(1.0) as usize;
        let frame_rate = rate / hop as f32;
        let win = ((rate * WINDOW_SECS) as usize).next_power_of_two().max(64);
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(win);
        let window = hann(win);
        let norm = 2.0 / window.iter().sum::<f32>().max(1e-9);
        let df = rate / win as f32;
        let n_bins = win / 2 + 1;
        let low_bins = ((LOW_BAND_HZ / df).round() as usize).clamp(1, n_bins - 2);
        let max_bin = ((MAX_FLUX_HZ / df) as usize).clamp(low_bins + 1, n_bins - 1);
        let odf_len =
            TempoEstimator::frames_needed(frame_rate).max((THRESHOLD_SECS * frame_rate) as usize + 4);
        let drums = Drums::new(frame_rate, df, n_bins);
        let top_bin = max_bin.max(drums.top_bin()).min(n_bins - 2);
        Self {
            hop,
            frame_rate,
            ring: vec![0.0; win],
            ring_pos: 0,
            since_hop: 0,
            window,
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            norm,
            past_log: vec![0.0; FLUX_LAG * (top_bin + 2)],
            past_slot: 0,
            current_log: vec![0.0; top_bin + 2],
            low_bins,
            max_bin,
            odf: vec![0.0; odf_len],
            odf_pos: 0,
            odf_filled: 0,
            threshold_frames: (THRESHOLD_SECS * frame_rate).round() as usize,
            min_spacing_frames: (MIN_BEAT_SPACING_SECS * frame_rate).round() as u64,
            echo_decay_per_frame: (-1.0 / (ECHO_SECS * frame_rate)).exp(),
            frames: 0,
            last_beat_frame: None,
            last_beat_strength: 0.0,
            tracking_peak: false,
            was_above: false,
            tempo: TempoEstimator::new(frame_rate),
            tempo_interval: (TEMPO_INTERVAL_SECS * frame_rate).round().max(1.0) as u64,
            recent_beats: [u64::MAX; 8],
            recent_beat_pos: 0,
            flux_ref: 0.0,
            flux_ref_decay: (-1.0 / (ONSET_REF_DECAY_SECS * frame_rate)).exp(),
            reference_amp: REFERENCE_FLOOR,
            reference_release: 10f32.powf(-REFERENCE_RELEASE_DB_PER_SEC / 20.0 / frame_rate),
            gated: true,
            sensitivity: 1.0,
            beats: 0,
            onset_peak: 0.0,
            rise: vec![0.0; top_bin + 2],
            top_bin,
            drums,
        }
    }

    /// Tell the detector whether the input is below the noise gate; no
    /// beats are reported while it is.
    pub fn set_gated(&mut self, gated: bool) {
        self.gated = gated;
    }

    /// Beat sensitivity multiplier (higher = more beats).
    pub fn set_sensitivity(&mut self, s: f32) {
        self.sensitivity = if s.is_finite() { s.clamp(0.05, 20.0) } else { 1.0 };
    }

    /// Total beats detected (wrapping).
    pub fn beats(&self) -> u32 {
        self.beats
    }

    /// Kick, snare and hi-hat pulses: 0.4..1 at a hit, decaying to 0 (see
    /// `AudioFeatures::kick`).
    pub fn drum_pulses(&self) -> [f32; 3] {
        [self.drums.kick.pulse(), self.drums.snare.pulse(), self.drums.hat.pulse()]
    }

    /// Kick, snare and hi-hat hits since creation (wrapping).
    pub fn drum_hits(&self) -> [u32; 3] {
        [self.drums.kick.hits, self.drums.snare.hits, self.drums.hat.hits]
    }

    /// Current tempo estimate (0 = unknown).
    pub fn bpm(&self) -> f32 {
        self.tempo.bpm()
    }

    /// Forget the tempo estimate (e.g. after long silence).
    pub fn reset_tempo(&mut self) {
        self.tempo.reset();
    }

    /// Strongest normalised onset (0..1) since the previous call.
    pub fn take_onset(&mut self) -> f32 {
        std::mem::take(&mut self.onset_peak)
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
        // Window the ring in time order (ring_pos is the oldest sample).
        let n = self.ring.len();
        let (tail, head) = self.ring.split_at(self.ring_pos);
        for ((dst, &x), &w) in self.input.iter_mut().zip(head.iter().chain(tail)).zip(&self.window) {
            *dst = x * w;
        }
        debug_assert_eq!(self.input.len(), n);
        if self.fft.process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch).is_err() {
            return;
        }

        // Log-compressed magnitudes relative to the recent loudest bin, so
        // detection behaves the same at any volume.
        let width = self.top_bin + 2;
        let mut frame_peak = 0.0f32;
        for k in 0..width {
            let mag = self.output.get(k).map_or(0.0, |c| c.norm()) * self.norm;
            self.current_log[k] = mag;
            if k >= 1 {
                frame_peak = frame_peak.max(mag);
            }
        }
        if frame_peak.is_finite() {
            self.reference_amp =
                (self.reference_amp * self.reference_release).max(frame_peak).max(REFERENCE_FLOOR);
        }
        let scale = GAMMA / self.reference_amp;
        for v in &mut self.current_log[..width] {
            *v = (1.0 + scale * *v).ln();
        }
        // Compare with the oldest stored (max-filtered) frame, then replace it.
        let slot = self.past_slot * width;
        let (mut low, mut high) = (0.0f32, 0.0f32);
        for k in 1..=self.top_bin {
            let rise = (self.current_log[k] - self.past_log[slot + k]).max(0.0);
            self.rise[k] = rise;
            if k <= self.low_bins {
                low += rise;
            } else if k <= self.max_bin {
                high += rise;
            }
        }
        for k in 0..width {
            let lo = k.saturating_sub(1);
            let hi = (k + 1).min(width - 1);
            let m = self.current_log[lo].max(self.current_log[k]).max(self.current_log[hi]);
            self.past_log[slot + k] = m;
        }
        self.past_slot = (self.past_slot + 1) % FLUX_LAG;
        let low = low / self.low_bins as f32;
        let high = high / (self.max_bin - self.low_bins) as f32;
        let beat_odf = low + HIGH_WEIGHT * high;
        let full =
            (low * self.low_bins as f32 + high * (self.max_bin - self.low_bins) as f32) / self.max_bin as f32;

        // Normalised onset strength for `features.onset`.
        self.flux_ref = (self.flux_ref * self.flux_ref_decay).max(full).max(0.02);
        self.onset_peak = self.onset_peak.max((full / self.flux_ref).min(1.0));

        self.pick_beat(beat_odf);
        self.drums.process(&self.rise, !self.gated, self.sensitivity);

        self.odf[self.odf_pos] = beat_odf;
        self.odf_pos = (self.odf_pos + 1) % self.odf.len();
        self.odf_filled = (self.odf_filled + 1).min(self.odf.len());
        self.frames += 1;

        if self.frames.is_multiple_of(self.tempo_interval) && self.odf_filled == self.odf.len() {
            let len = self.odf.len();
            let start = self.odf_pos;
            let odf = &self.odf;
            let needed = TempoEstimator::frames_needed(self.frame_rate);
            let window_start = self.frames.saturating_sub(needed as u64);
            let beats_in_window =
                self.recent_beats.iter().filter(|&&f| f != u64::MAX && f >= window_start).count();
            if beats_in_window < MIN_BEATS_FOR_TEMPO {
                return;
            }
            let iter = (len - needed..len).map(|i| odf[(start + i) % len]);
            self.tempo.estimate(iter);
        }
    }

    /// Decide whether the current frame starts a beat.
    fn pick_beat(&mut self, current: f32) {
        if self.tracking_peak {
            if current > self.last_beat_strength {
                self.last_beat_strength = current;
            } else {
                self.tracking_peak = false;
            }
        }
        // Statistics of the frames before this one (the ring does not hold it yet).
        let m = self.threshold_frames.min(self.odf_filled);
        if m < 8 {
            return;
        }
        let len = self.odf.len();
        let (mut sum, mut sum2) = (0.0f32, 0.0f32);
        for j in 0..m {
            let v = self.odf[(self.odf_pos + len - 1 - j) % len];
            sum += v;
            sum2 += v * v;
        }
        let mean = sum / m as f32;
        let std = (sum2 / m as f32 - mean * mean).max(0.0).sqrt();
        let k = THRESHOLD_K / self.sensitivity;
        let mut threshold = (mean + k * std).max(BEAT_FLOOR / self.sensitivity);
        let mut allowed = !self.gated;
        if let Some(last) = self.last_beat_frame {
            let age = self.frames.saturating_sub(last);
            let echo = ECHO_FRACTION
                * self.last_beat_strength
                * self.echo_decay_per_frame.powi(age.min(10_000) as i32);
            threshold = threshold.max(echo);
            let bpm = self.tempo.bpm();
            if bpm > 0.0 {
                let period = 60.0 * self.frame_rate / bpm;
                let phase = (age as f32 / period).fract();
                let off_grid = phase.min(1.0 - phase);
                let t = ((off_grid - GRID_TOLERANCE) / (GRID_FULL_PENALTY - GRID_TOLERANCE)).clamp(0.0, 1.0);
                threshold *= 1.0 + OFF_GRID_PENALTY * t * t * (3.0 - 2.0 * t);
            }
            if age < self.min_spacing_frames {
                // Only a much stronger onset may follow this closely.
                threshold = threshold.max(OVERRIDE_RATIO * self.last_beat_strength);
                allowed &= !self.tracking_peak;
            }
        }
        // Compare each frame with its own threshold: the threshold moves, so
        // "previous <= current threshold" would miss rises across a drop in it.
        let above = current > threshold;
        if above && !self.was_above && allowed {
            self.accept_beat(current);
        }
        self.was_above = above;
    }

    fn accept_beat(&mut self, strength: f32) {
        self.recent_beats[self.recent_beat_pos] = self.frames;
        self.recent_beat_pos = (self.recent_beat_pos + 1) % self.recent_beats.len();
        self.last_beat_frame = Some(self.frames);
        self.last_beat_strength = strength;
        self.tracking_peak = true;
        self.beats = self.beats.wrapping_add(1);
    }
}
