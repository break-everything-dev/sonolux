//! Audio analysis results shared between the analyzer and the renderer.
//!
//! The analyzer (`sonolux-audio`) fills an [`AudioFrame`] once per rendered
//! tick; the renderer uploads it to GPU textures and a uniform block. All
//! values are normalised so that presets look good regardless of the system
//! volume.

use serde::{Deserialize, Serialize};

/// Number of log-spaced frequency bins in [`AudioFrame::spectrum`].
pub const SPECTRUM_BINS: usize = 512;
/// Number of samples per channel in [`AudioFrame::waveform_left`].
pub const WAVEFORM_SAMPLES: usize = 1024;
/// Rows kept in the renderer's spectrum history (spectrogram) texture.
pub const HISTORY_ROWS: usize = 256;

/// Frequency ranges (Hz) used for the band energies in [`AudioFeatures`].
pub mod bands {
    /// Bass: kick drums and bass lines.
    pub const BASS: (f32, f32) = (20.0, 150.0);
    /// Low mids: body of instruments, male vocals.
    pub const LOW_MID: (f32, f32) = (150.0, 400.0);
    /// Mids: most melodic content.
    pub const MID: (f32, f32) = (400.0, 2_000.0);
    /// High mids: presence, snares, vocal clarity.
    pub const HIGH_MID: (f32, f32) = (2_000.0, 5_000.0);
    /// Treble: cymbals, hi-hats, air.
    pub const TREBLE: (f32, f32) = (5_000.0, 16_000.0);
}

/// Scalar features of the current audio, all smoothed and normalised.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioFeatures {
    /// Bass energy, 0..1.
    pub bass: f32,
    /// Low-mid energy, 0..1.
    pub low_mid: f32,
    /// Mid energy, 0..1.
    pub mid: f32,
    /// High-mid energy, 0..1.
    pub high_mid: f32,
    /// Treble energy, 0..1.
    pub treble: f32,
    /// Overall loudness after automatic gain control, 0..1.
    pub energy: f32,
    /// Raw RMS of the latest block before gain control (linear, 0..~1).
    pub rms: f32,
    /// 1.0 at a detected beat, decaying towards 0 over roughly 250 ms.
    pub beat: f32,
    /// Number of beats detected since start (wraps).
    pub beat_count: u32,
    /// Onset strength (normalised spectral flux), 0..1.
    pub onset: f32,
    /// Kick drum pulse: 0.4..1 at a hit (louder hits higher), decaying to 0
    /// in about 0.25 s. Every hit raises it by at least 0.5 (or to 1), so a
    /// hit can be found as a jump of more than 0.2 between frames at 30 fps
    /// or more, even a soft one right after a loud one.
    /// From flux at 35-150 Hz; a bass note can count too.
    pub kick: f32,
    /// Snare or clap pulse, like `kick`: a noisy rise across 1.2-5 kHz,
    /// decaying in about 0.3 s.
    pub snare: f32,
    /// Hi-hat pulse, like `kick`: a noisy rise across 7-16 kHz, decaying in
    /// about 0.1 s.
    pub hat: f32,
    /// Note pulse, like `kick`: a key pressed, a string plucked or a sung
    /// syllable (a sharp rise of a few harmonics between 180 Hz and 5 kHz),
    /// decaying in about 0.4 s.
    pub note: f32,
    /// Pitch of the latest note as a position on the spectrum's axis
    /// (0..1, as for `spectrum`); kept until the next note.
    pub note_pitch: f32,
    /// Noise that lasts, such as a riser or hiss, 0..1: rises over about
    /// 0.3 s, so the brief noise of drums barely moves it.
    pub noise: f32,
    /// Tempo estimate in beats per minute, 0 when unknown.
    pub bpm: f32,
    /// Seconds of "music time": advances faster when the music is energetic
    /// and slower when it is calm. Presets use it to drive motion so the
    /// animation speeds up and slows down with the music.
    pub music_time: f64,
    /// 0 while music plays, ramping to 1 after sustained silence.
    pub silence: f32,
    /// Loudness of the left channel alone, on the same scale as `energy`.
    pub energy_left: f32,
    /// Loudness of the right channel alone, on the same scale as `energy`.
    pub energy_right: f32,
    /// Where the sound sits between the speakers: -1 all left, 0 centred (or
    /// silent), 1 all right. Follows a sound bouncing between the ears.
    pub balance: f32,
    /// Stereo width: 0 when both channels carry the same signal (mono or a
    /// centred sound), towards 1 when they differ (wide pads, room sound).
    pub width: f32,
}

/// One analysed snapshot of the audio, ready for rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioFrame {
    /// Mono magnitude spectrum on a log-frequency axis, 0..1, length [`SPECTRUM_BINS`].
    pub spectrum: Vec<f32>,
    /// Left-channel spectrum, same layout as [`AudioFrame::spectrum`].
    pub spectrum_left: Vec<f32>,
    /// Right-channel spectrum, same layout as [`AudioFrame::spectrum`].
    pub spectrum_right: Vec<f32>,
    /// Peak-hold caps for the mono spectrum (fall slowly), 0..1.
    pub peaks: Vec<f32>,
    /// Left-channel waveform, -1..1, length [`WAVEFORM_SAMPLES`].
    pub waveform_left: Vec<f32>,
    /// Right-channel waveform, -1..1, length [`WAVEFORM_SAMPLES`].
    pub waveform_right: Vec<f32>,
    /// Scalar features.
    pub features: AudioFeatures,
    /// Monotonic counter, incremented by the analyzer on every update.
    pub sequence: u64,
}

impl AudioFrame {
    /// A frame representing silence (all zeros), with correctly sized buffers.
    pub fn silent() -> Self {
        Self {
            spectrum: vec![0.0; SPECTRUM_BINS],
            spectrum_left: vec![0.0; SPECTRUM_BINS],
            spectrum_right: vec![0.0; SPECTRUM_BINS],
            peaks: vec![0.0; SPECTRUM_BINS],
            waveform_left: vec![0.0; WAVEFORM_SAMPLES],
            waveform_right: vec![0.0; WAVEFORM_SAMPLES],
            features: AudioFeatures { silence: 1.0, ..AudioFeatures::default() },
            sequence: 0,
        }
    }

    /// True when every buffer has its documented length and every value is finite.
    /// The renderer asserts this in debug builds.
    pub fn is_well_formed(&self) -> bool {
        let lens_ok = self.spectrum.len() == SPECTRUM_BINS
            && self.spectrum_left.len() == SPECTRUM_BINS
            && self.spectrum_right.len() == SPECTRUM_BINS
            && self.peaks.len() == SPECTRUM_BINS
            && self.waveform_left.len() == WAVEFORM_SAMPLES
            && self.waveform_right.len() == WAVEFORM_SAMPLES;
        let finite = [
            &self.spectrum,
            &self.spectrum_left,
            &self.spectrum_right,
            &self.peaks,
            &self.waveform_left,
            &self.waveform_right,
        ]
        .iter()
        .all(|v| v.iter().all(|x| x.is_finite()));
        let f = &self.features;
        let features_finite =
            [f.energy_left, f.energy_right, f.balance, f.width].iter().all(|x| x.is_finite());
        lens_ok && finite && features_finite && f.music_time.is_finite()
    }
}

impl Default for AudioFrame {
    fn default() -> Self {
        Self::silent()
    }
}

/// Map a normalised log-frequency position `x` (0..1) to Hz for a spectrum
/// spanning `min_hz..max_hz`. Presets and the analyzer agree on this mapping.
pub fn bin_position_to_hz(x: f32, min_hz: f32, max_hz: f32) -> f32 {
    min_hz * (max_hz / min_hz).powf(x.clamp(0.0, 1.0))
}

/// Inverse of [`bin_position_to_hz`].
pub fn hz_to_bin_position(hz: f32, min_hz: f32, max_hz: f32) -> f32 {
    ((hz.max(min_hz) / min_hz).ln() / (max_hz / min_hz).ln()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_frame_is_well_formed() {
        assert!(AudioFrame::silent().is_well_formed());
    }

    #[test]
    fn bin_mapping_round_trips() {
        for hz in [30.0_f32, 100.0, 1_000.0, 16_000.0] {
            let x = hz_to_bin_position(hz, 30.0, 16_000.0);
            let back = bin_position_to_hz(x, 30.0, 16_000.0);
            assert!((back - hz).abs() / hz < 1e-3, "{hz} -> {x} -> {back}");
        }
    }
}
