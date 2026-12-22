//! The music analyzer: samples in, [`AudioFrame`] out.
//!
//! Pipeline per [`Analyzer::update`] (once per rendered tick):
//!
//! 1. Level and noise gate from the samples received since the last tick.
//! 2. Hann-windowed FFT of the latest `fft_size` samples of each channel,
//!    mapped to [`SPECTRUM_BINS`] log-spaced bins (interpolated where the FFT
//!    is coarser, averaged where finer) with a +3 dB/octave tilt.
//! 3. Automatic gain control against a slowly decaying recent maximum, then
//!    dB scaling into 0..1, frame-rate independent attack/decay smoothing and
//!    gravity peak caps.
//! 4. Band energies, overall and per-channel energy, stereo balance and
//!    width (`stereo.rs`), beat pulse, onset strength and tempo
//!    (beats and tempo come from [`onset`], which runs on a fixed ~10 ms hop
//!    as samples arrive, independent of the render rate).
//! 5. `music_time`, `silence` and zero-crossing-aligned waveforms.
//!
//! Buffers are allocated only by [`Analyzer::new`], [`Analyzer::set_config`]
//! and [`Analyzer::set_sample_rate`]; `push_interleaved` and `update` never
//! allocate.

mod agc;
mod drums;
mod history;
mod notes;
pub mod onset;
pub mod smooth;
mod spectrum;
mod stereo;
pub mod tempo;
mod waveform;

#[cfg(test)]
mod event_tests;
#[cfg(test)]
mod tests;

use sonolux_core::audio::{bands, hz_to_bin_position, AudioFrame, SPECTRUM_BINS, WAVEFORM_SAMPLES};
use sonolux_core::config::AnalysisConfig;

use agc::Agc;
use history::StereoHistory;
use notes::NoteDetector;
use onset::OnsetDetector;
use smooth::{blend, factor_to_tau, AttackDecay, GravityPeaks};
use spectrum::Spectrum;
pub use spectrum::{TILT_DB_PER_OCTAVE, TILT_PIVOT_HZ};
pub(crate) use waveform::downmix as downmix_frame;
use waveform::{downmix, sanitize, trigger_offset, MAX_CHANNELS};

/// dB span of the display: material this far below the AGC reference maps to 0.
pub const DISPLAY_RANGE_DB: f32 = 50.0;
/// Display value (0..1) that the AGC reference level maps to; louder
/// transients use the headroom above it.
const REFERENCE_POSITION: f32 = 0.86;
/// Display values above this are compressed smoothly towards 1 (soft knee).
const KNEE_START: f32 = 0.78;
/// Noise gate: RMS below this (dBFS) counts as silence/hiss.
pub const GATE_DBFS: f32 = -62.0;
/// Width of the gate's soft knee (dB above [`GATE_DBFS`] to fully open).
const GATE_KNEE_DB: f32 = 6.0;
/// Seconds without any new samples after which input counts as silence
/// (a suspended PipeWire sink simply stops delivering data).
const STARVATION_SECS: f32 = 0.15;
/// `silence` rise time once the silence threshold has passed.
const SILENCE_RISE_SECS: f32 = 1.5;
/// `silence` fall time when sound returns.
const SILENCE_FALL_SECS: f32 = 0.18;
/// Seconds of full silence after which the tempo estimate is forgotten.
const TEMPO_FORGET_SECS: f32 = 8.0;
/// Duration of the `beat` pulse.
const BEAT_PULSE_SECS: f32 = 0.25;
/// Decay of the onset envelope.
const ONSET_DECAY_SECS: f32 = 0.12;
/// `music_time` rate at full silence / calm music.
const MUSIC_RATE_MIN: f32 = 0.25;
/// `music_time` rate at full energy.
const MUSIC_RATE_MAX: f32 = 3.0;
/// Smoothing of `music_time`'s rate (no jumps in motion speed).
const MUSIC_RATE_SECS: f32 = 0.6;
/// Time constant of the beat-activity measure used by `music_time`.
const BEAT_ACTIVITY_SECS: f32 = 1.5;
/// Display reference (dB) used when auto gain is disabled.
const FIXED_REFERENCE_DB: f32 = agc::AGC_INITIAL_DB;

/// Band edges in Hz, in [`sonolux_core::audio::AudioFeatures`] order.
const BANDS: [(f32, f32); 5] = [bands::BASS, bands::LOW_MID, bands::MID, bands::HIGH_MID, bands::TREBLE];
/// Weight of each band in `energy` (sums to 1). Bass carries the pulse of
/// most music; the rest describe how full the mix is.
const ENERGY_WEIGHTS: [f32; 5] = [0.30, 0.20, 0.20, 0.15, 0.15];
/// Scale from the weighted band mean to `energy`: a dense, loud mix (band
/// means around 0.35-0.4) lands at 0.8-0.9, calm passages well below.
const ENERGY_GAIN: f32 = 2.3;
/// Scale from a band's mean display value to its band energy, so strong
/// content in a band approaches 1 (soft knee above).
const BAND_GAIN: f32 = 1.5;

/// Turns audio samples into [`AudioFrame`]s.
///
/// Pure DSP: deterministic, no threads, no I/O. Feed samples with
/// [`Analyzer::push_interleaved`] as they arrive and call
/// [`Analyzer::update`] once per rendered frame.
pub struct Analyzer {
    cfg: AnalysisConfig,
    sample_rate: u32,
    history: StereoHistory,
    spectrum: Spectrum,
    onset: OnsetDetector,
    /// Note onsets and the sustained-noise level.
    notes: NoteDetector,
    agc: Agc,
    frame: AudioFrame,
    /// Unsmoothed display values per bin: left, right, mono.
    raw: [Vec<f32>; 3],
    peaks: GravityPeaks,
    band_bins: [(usize, usize); 5],
    carry: [f32; MAX_CHANNELS],
    carry_len: usize,
    carry_channels: u16,
    /// Frames received since the previous update.
    new_samples: usize,
    starved_secs: f32,
    gate: f32,
    wave_ref: f32,
    silent_secs: f32,
    silence_phase: f32,
    full_silence_secs: f32,
    beats_seen: u32,
    beat_age: f32,
    beat_activity: f32,
    onset_env: f32,
    music_rate: f32,
}

impl std::fmt::Debug for Analyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Analyzer")
            .field("sample_rate", &self.sample_rate)
            .field("fft_size", &self.cfg.fft_size)
            .field("agc_reference_db", &self.agc.reference_db())
            .field("sequence", &self.frame.sequence)
            .finish_non_exhaustive()
    }
}

/// Clamp a user configuration into the ranges the analyzer supports.
fn sanitized(cfg: &AnalysisConfig) -> AnalysisConfig {
    let mut c = cfg.clone();
    let fft = if c.fft_size.is_power_of_two() { c.fft_size } else { c.fft_size.next_power_of_two() };
    c.fft_size = fft.clamp(256, 16_384);
    let finite_or = |v: f32, d: f32| if v.is_finite() { v } else { d };
    c.min_freq = finite_or(c.min_freq, 30.0).clamp(1.0, 20_000.0);
    c.max_freq = finite_or(c.max_freq, 16_000.0).clamp(c.min_freq * 1.5, 96_000.0);
    c.sensitivity = finite_or(c.sensitivity, 1.0).clamp(0.01, 100.0);
    c.attack = finite_or(c.attack, 0.35).clamp(0.0, 0.995);
    c.decay = finite_or(c.decay, 0.82).clamp(0.0, 0.995);
    c.beat_sensitivity = finite_or(c.beat_sensitivity, 1.0).clamp(0.05, 20.0);
    c.music_time_reactivity = finite_or(c.music_time_reactivity, 1.0).clamp(0.0, 4.0);
    c.silence_threshold_secs = finite_or(c.silence_threshold_secs, 2.0).clamp(0.0, 3_600.0);
    c
}

impl Analyzer {
    /// A new analyzer for audio at `sample_rate` Hz.
    pub fn new(cfg: &AnalysisConfig, sample_rate: u32) -> Self {
        let cfg = sanitized(cfg);
        let sample_rate = sample_rate.clamp(1_000, 768_000);
        let mut a = Self {
            history: Self::make_history(&cfg, sample_rate),
            spectrum: Spectrum::new(cfg.fft_size, sample_rate, SPECTRUM_BINS, cfg.min_freq, cfg.max_freq),
            onset: OnsetDetector::new(sample_rate),
            notes: NoteDetector::new(sample_rate),
            band_bins: band_bins(&cfg),
            cfg,
            sample_rate,
            agc: Agc::default(),
            frame: AudioFrame::silent(),
            raw: [vec![0.0; SPECTRUM_BINS], vec![0.0; SPECTRUM_BINS], vec![0.0; SPECTRUM_BINS]],
            peaks: GravityPeaks::new(SPECTRUM_BINS),
            carry: [0.0; MAX_CHANNELS],
            carry_len: 0,
            carry_channels: 0,
            new_samples: 0,
            starved_secs: 0.0,
            gate: 0.0,
            wave_ref: 0.05,
            silent_secs: 0.0,
            silence_phase: 1.0,
            full_silence_secs: 0.0,
            beats_seen: 0,
            beat_age: f32::MAX / 4.0,
            beat_activity: 0.0,
            onset_env: 0.0,
            music_rate: MUSIC_RATE_MIN,
        };
        a.onset.set_sensitivity(a.cfg.beat_sensitivity);
        a.notes.set_sensitivity(a.cfg.beat_sensitivity);
        a
    }

    fn make_history(cfg: &AnalysisConfig, rate: u32) -> StereoHistory {
        // Room for the FFT window, and for a waveform plus one period of the
        // lowest displayed frequency to search for a trigger point.
        let trigger_search = (rate as f32 / 25.0) as usize;
        StereoHistory::new(cfg.fft_size.max(WAVEFORM_SAMPLES + trigger_search + 4), rate)
    }

    /// Apply a new configuration. Keeps the analysis state (AGC, tempo...)
    /// when possible; changing the FFT size or frequency range re-plans.
    pub fn set_config(&mut self, cfg: &AnalysisConfig) {
        let cfg = sanitized(cfg);
        let replan = cfg.fft_size != self.cfg.fft_size
            || cfg.min_freq != self.cfg.min_freq
            || cfg.max_freq != self.cfg.max_freq;
        if replan {
            if cfg.fft_size > self.history.capacity() {
                self.history = Self::make_history(&cfg, self.sample_rate);
            }
            self.spectrum =
                Spectrum::new(cfg.fft_size, self.sample_rate, SPECTRUM_BINS, cfg.min_freq, cfg.max_freq);
            self.band_bins = band_bins(&cfg);
        }
        self.onset.set_sensitivity(cfg.beat_sensitivity);
        self.notes.set_sensitivity(cfg.beat_sensitivity);
        self.cfg = cfg;
    }

    /// The configuration in effect (after clamping to supported ranges).
    pub fn config(&self) -> &AnalysisConfig {
        &self.cfg
    }

    /// Change the input sample rate. Clears sample history (old samples
    /// would be misinterpreted) but keeps gain and tempo state.
    pub fn set_sample_rate(&mut self, rate: u32) {
        let rate = rate.clamp(1_000, 768_000);
        if rate == self.sample_rate {
            return;
        }
        self.sample_rate = rate;
        self.history = Self::make_history(&self.cfg, rate);
        self.spectrum =
            Spectrum::new(self.cfg.fft_size, rate, SPECTRUM_BINS, self.cfg.min_freq, self.cfg.max_freq);
        let bpm_sens = self.cfg.beat_sensitivity;
        self.onset = OnsetDetector::new(rate);
        self.onset.set_sensitivity(bpm_sens);
        self.notes = NoteDetector::new(rate);
        self.notes.set_sensitivity(bpm_sens);
        self.beats_seen = 0;
        self.carry_len = 0;
    }

    /// Current input sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Append interleaved samples with `channels` channels. Mono is
    /// duplicated to both sides; more than two channels are downmixed to
    /// stereo (FL, FR, FC, LFE, surround pairs). A trailing partial frame is
    /// kept until the next call. Non-finite samples are treated as 0.
    pub fn push_interleaved(&mut self, samples: &[f32], channels: u16) {
        let ch = usize::from(channels);
        if ch == 0 || samples.is_empty() {
            return;
        }
        let ch_used = ch.min(MAX_CHANNELS);
        let mut rest = samples;
        // Complete a frame split across calls.
        if self.carry_len > 0 {
            if self.carry_channels != channels {
                self.carry_len = 0;
            } else {
                let need = ch - self.carry_len;
                let take = need.min(rest.len());
                for (i, &x) in rest[..take].iter().enumerate() {
                    let idx = self.carry_len + i;
                    if idx < MAX_CHANNELS {
                        self.carry[idx] = x;
                    }
                }
                self.carry_len += take;
                rest = &rest[take..];
                if self.carry_len < ch {
                    return;
                }
                let frame = self.carry;
                self.push_frame(&frame[..ch_used]);
                self.carry_len = 0;
            }
        }
        let mut chunks = rest.chunks_exact(ch);
        for frame in &mut chunks {
            self.push_frame(&frame[..ch_used]);
        }
        let tail = chunks.remainder();
        if !tail.is_empty() {
            let n = tail.len().min(MAX_CHANNELS);
            self.carry[..n].copy_from_slice(&tail[..n]);
            self.carry_len = tail.len();
            self.carry_channels = channels;
        }
    }

    #[inline]
    fn push_frame(&mut self, frame: &[f32]) {
        let (l, r) = downmix(frame);
        let (l, r) = (sanitize(l), sanitize(r));
        self.history.push(l, r);
        self.onset.push(0.5 * (l + r));
        self.notes.push(0.5 * (l + r));
        self.new_samples += 1;
    }

    /// Analyse the latest audio and advance all time-based features by `dt`
    /// seconds (the time since the previous call). Call once per rendered tick.
    pub fn update(&mut self, dt: f32) -> &AudioFrame {
        let dt = if dt.is_finite() { dt.clamp(0.0, 1.0) } else { 0.0 };
        let rate = self.sample_rate as f32;

        // A stalled source (e.g. suspended sink) is silence, not a frozen picture.
        if self.new_samples == 0 {
            self.starved_secs += dt;
            if self.starved_secs > STARVATION_SECS {
                let n = ((dt * rate) as usize).min(self.history.capacity());
                for _ in 0..n {
                    self.history.push(0.0, 0.0);
                    self.onset.push(0.0);
                    self.notes.push(0.0);
                }
            }
        } else {
            self.starved_secs = 0.0;
        }

        // 1. Level of the newest block and noise gate.
        let block = self.new_samples.clamp((rate * 0.01) as usize, (rate * 0.1) as usize);
        let mut sums = stereo::BlockSums::default();
        self.history.for_each_latest(block, |l, r| sums.add(l, r));
        let rms = (sums.ll.max(sums.rr) / block.max(1) as f32).sqrt();
        let level_db = 20.0 * (rms + 1e-12).log10();
        let gated = level_db < GATE_DBFS;
        self.onset.set_gated(gated);
        self.notes.set_gated(gated);
        let gate_target = smoothstep(GATE_DBFS, GATE_DBFS + GATE_KNEE_DB, level_db);
        let gate_tau = if gate_target > self.gate { 0.01 } else { 0.12 };
        self.gate += (gate_target - self.gate) * blend(dt, gate_tau);

        // 2. Spectrum.
        self.spectrum.compute(&self.history);

        // 3. Gain control and display scaling.
        let peak_db = self.spectrum.db[2].iter().cloned().fold(f32::MIN, f32::max);
        if self.cfg.auto_gain {
            self.agc.update(peak_db, dt, gated);
        } else {
            self.agc.set_fixed(FIXED_REFERENCE_DB);
        }
        let reference = self.agc.reference_db();
        let offset = 20.0 * self.cfg.sensitivity.log10() - reference;
        for (raw, db) in self.raw.iter_mut().zip(&self.spectrum.db) {
            for (v, &d) in raw.iter_mut().zip(db) {
                *v = soft_knee(REFERENCE_POSITION + (d + offset) / DISPLAY_RANGE_DB) * self.gate;
            }
        }
        let smoothing = AttackDecay::new(dt, factor_to_tau(self.cfg.attack), factor_to_tau(self.cfg.decay));
        let f = &mut self.frame;
        for (out, raw) in
            [&mut f.spectrum_left, &mut f.spectrum_right, &mut f.spectrum].into_iter().zip(&self.raw)
        {
            for (o, &r) in out.iter_mut().zip(raw) {
                *o = smoothing.apply(*o, r);
            }
        }
        self.peaks.update(&f.spectrum, dt, &mut f.peaks);

        // 4. Bands, energy, and the stereo picture.
        let band_values = band_means(&self.raw[2], &self.band_bins);
        let energy_raw = energy_of(&band_values);
        let energy_left = energy_of(&band_means(&self.raw[0], &self.band_bins));
        let energy_right = energy_of(&band_means(&self.raw[1], &self.band_bins));
        let feat = &mut f.features;
        feat.energy_left = smoothing.apply(feat.energy_left, energy_left);
        feat.energy_right = smoothing.apply(feat.energy_right, energy_right);
        feat.balance += (sums.balance() * self.gate - feat.balance) * blend(dt, stereo::BALANCE_SECS);
        feat.width += (sums.width() * self.gate - feat.width) * blend(dt, stereo::WIDTH_SECS);
        for (dst, v) in
            [&mut feat.bass, &mut feat.low_mid, &mut feat.mid, &mut feat.high_mid, &mut feat.treble]
                .into_iter()
                .zip(band_values)
        {
            *dst = smoothing.apply(*dst, soft_knee(BAND_GAIN * v));
        }
        feat.energy = smoothing.apply(feat.energy, energy_raw);
        feat.rms = rms;

        // 5. Beats, onsets, tempo.
        let beats = self.onset.beats();
        if beats != self.beats_seen {
            let new = beats.wrapping_sub(self.beats_seen);
            self.beats_seen = beats;
            feat.beat_count = feat.beat_count.wrapping_add(new);
            self.beat_age = 0.0;
            self.beat_activity += 0.5 * (1.0 - self.beat_activity);
        } else {
            self.beat_age += dt;
        }
        self.beat_activity *= (-dt / BEAT_ACTIVITY_SECS).exp();
        let x = (self.beat_age / BEAT_PULSE_SECS).min(1.0);
        feat.beat = (1.0 - x) * (1.0 - x);
        let onset = self.onset.take_onset() * self.gate;
        self.onset_env = onset.max(self.onset_env * (-dt / ONSET_DECAY_SECS).exp());
        feat.onset = self.onset_env;
        let [kick, snare, hat] = self.onset.drum_pulses();
        feat.kick = kick * self.gate;
        feat.snare = snare * self.gate;
        feat.hat = hat * self.gate;
        feat.note = self.notes.pulse() * self.gate;
        if self.notes.pitch_hz() > 0.0 {
            feat.note_pitch = hz_to_bin_position(self.notes.pitch_hz(), self.cfg.min_freq, self.cfg.max_freq);
        }
        feat.noise = self.notes.noise() * self.gate;

        // 6. Silence.
        if gated {
            self.silent_secs += dt;
        } else {
            self.silent_secs = 0.0;
        }
        if self.silent_secs >= self.cfg.silence_threshold_secs && gated {
            self.silence_phase = (self.silence_phase + dt / SILENCE_RISE_SECS).min(1.0);
        } else {
            self.silence_phase = (self.silence_phase - dt / SILENCE_FALL_SECS).max(0.0);
        }
        let p = 1.0 - self.silence_phase;
        feat.silence = 1.0 - p * p * p;
        if self.silence_phase >= 1.0 {
            self.full_silence_secs += dt;
            if self.full_silence_secs > TEMPO_FORGET_SECS {
                self.onset.reset_tempo();
            }
        } else {
            self.full_silence_secs = 0.0;
        }
        feat.bpm = self.onset.bpm();

        // 7. Music time: faster when the music is loud and rhythmic.
        let drive = (feat.energy * (0.75 + 0.5 * self.beat_activity)).clamp(0.0, 1.0);
        let target = MUSIC_RATE_MIN * (MUSIC_RATE_MAX / MUSIC_RATE_MIN).powf(drive);
        let target = target.powf(self.cfg.music_time_reactivity);
        self.music_rate += (target - self.music_rate) * blend(dt, MUSIC_RATE_SECS);
        feat.music_time += f64::from(self.music_rate * dt);

        // 8. Waveforms, aligned to a rising zero crossing, gain-normalised.
        let available = self.history.filled();
        let search = (rate / 25.0) as usize;
        let end_back = trigger_offset(&self.history, WAVEFORM_SAMPLES, search, available);
        self.history.copy_window(end_back, &mut f.waveform_left, &mut f.waveform_right);
        let peak = f.waveform_left.iter().chain(&f.waveform_right).fold(0.0f32, |m, x| m.max(x.abs()));
        self.wave_ref =
            if peak > self.wave_ref { peak } else { (self.wave_ref * (-dt / 2.0).exp()).max(peak).max(0.02) };
        let gain = 0.95 / self.wave_ref * self.gate * self.cfg.sensitivity.min(4.0);
        for x in f.waveform_left.iter_mut().chain(f.waveform_right.iter_mut()) {
            *x = (*x * gain).clamp(-1.0, 1.0);
        }

        f.sequence = f.sequence.wrapping_add(1);
        self.new_samples = 0;
        &self.frame
    }

    /// The most recent frame produced by [`Analyzer::update`].
    pub fn frame(&self) -> &AudioFrame {
        &self.frame
    }

    /// Current AGC reference in display dB (diagnostics).
    pub fn gain_reference_db(&self) -> f32 {
        self.agc.reference_db()
    }

    /// Current `music_time` rate (music seconds per real second).
    pub fn music_time_rate(&self) -> f32 {
        self.music_rate
    }

    /// Forget all audio and state, as if newly created.
    pub fn reset(&mut self) {
        *self = Self::new(&self.cfg.clone(), self.sample_rate);
    }
}

/// Mean display value of each band in `raw` (one channel's display bins).
fn band_means(raw: &[f32], band_bins: &[(usize, usize); 5]) -> [f32; 5] {
    band_bins.map(|(lo, hi)| {
        let slice = raw.get(lo..hi).unwrap_or(&[]);
        slice.iter().sum::<f32>() / slice.len().max(1) as f32
    })
}

/// `energy` from band means: their weighted mean, scaled, with a soft knee.
fn energy_of(band_values: &[f32; 5]) -> f32 {
    let weighted: f32 = band_values.iter().zip(ENERGY_WEIGHTS).map(|(v, w)| v * w).sum();
    soft_knee(ENERGY_GAIN * weighted)
}

/// Display-bin ranges `[lo, hi)` for each band.
fn band_bins(cfg: &AnalysisConfig) -> [(usize, usize); 5] {
    BANDS.map(|(lo, hi)| {
        let to_bin =
            |hz: f32| (hz_to_bin_position(hz, cfg.min_freq, cfg.max_freq) * SPECTRUM_BINS as f32).round();
        let a = (to_bin(lo) as usize).min(SPECTRUM_BINS - 1);
        let b = (to_bin(hi) as usize).clamp(a + 1, SPECTRUM_BINS);
        (a, b)
    })
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Linear up to [`KNEE_START`], then a smooth approach to 1.
#[inline]
fn soft_knee(v: f32) -> f32 {
    if v <= KNEE_START {
        v.max(0.0)
    } else {
        let room = 1.0 - KNEE_START;
        KNEE_START + room * ((v - KNEE_START) / room).tanh()
    }
}
