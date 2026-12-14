//! [`AudioEngine`]: capture plus analysis, the one-stop API for the app.

use sonolux_core::audio::AudioFrame;
use sonolux_core::config::{AnalysisConfig, AudioConfig};
use sonolux_core::ipc::AudioState;

use crate::{Analyzer, AudioError, Capture, CaptureStatus};

/// A running [`Capture`] feeding an [`Analyzer`].
///
/// Call [`AudioEngine::tick`] once per rendered frame (or idle poll); it
/// drains the captured audio and returns the fresh analysis.
#[derive(Debug)]
pub struct AudioEngine {
    /// `None` only while switching, or after a failed restart whose fallback
    /// also failed (the analyzer then sees silence).
    capture: Option<Capture>,
    analyzer: Analyzer,
    audio: AudioConfig,
}

impl AudioEngine {
    /// Start capturing and analysing.
    pub fn start(audio: &AudioConfig, analysis: &AnalysisConfig) -> Result<Self, AudioError> {
        let capture = Capture::start(audio)?;
        // The real rate arrives with the first data; drain_into adapts.
        let rate = match capture.status().sample_rate {
            0 => audio.sample_rate,
            r => r,
        };
        Ok(Self { capture: Some(capture), analyzer: Analyzer::new(analysis, rate), audio: audio.clone() })
    }

    /// Drain new audio, analyse, and advance time-based features by `dt` seconds.
    pub fn tick(&mut self, dt: f32) -> &AudioFrame {
        if let Some(c) = &mut self.capture {
            c.drain_into(&mut self.analyzer);
        }
        self.analyzer.update(dt)
    }

    /// The latest analysis (from the previous [`AudioEngine::tick`]).
    pub fn frame(&self) -> &AudioFrame {
        self.analyzer.frame()
    }

    /// The analyzer (diagnostics such as the AGC reference).
    pub fn analyzer(&self) -> &Analyzer {
        &self.analyzer
    }

    /// Capture backend, device and state.
    pub fn status(&self) -> CaptureStatus {
        match &self.capture {
            Some(c) => c.status(),
            None => CaptureStatus {
                backend: crate::capture::backend_name(self.audio.backend).to_owned(),
                device: String::new(),
                state: AudioState::Error("audio capture is not running".into()),
                sample_rate: 0,
                channels: 0,
                dropped_samples: 0,
            },
        }
    }

    /// The audio configuration in use.
    pub fn audio_config(&self) -> &AudioConfig {
        &self.audio
    }

    /// Apply new analysis settings without interrupting capture.
    pub fn set_analysis_config(&mut self, cfg: &AnalysisConfig) {
        self.analyzer.set_config(cfg);
    }

    /// Switch to a different capture configuration. The old capture is
    /// stopped first (a FIFO must not have two readers). If the new one
    /// cannot start, the previous configuration is restored and the error
    /// returned.
    pub fn restart(&mut self, audio: &AudioConfig) -> Result<(), AudioError> {
        self.capture = None;
        match Capture::start(audio) {
            Ok(capture) => {
                self.capture = Some(capture);
                self.audio = audio.clone();
                self.analyzer.reset();
                Ok(())
            }
            Err(e) => {
                self.capture = Capture::start(&self.audio).ok();
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::config::AudioBackendKind;
    use std::time::Duration;

    #[test]
    fn engine_runs_and_restarts() {
        let synth = AudioConfig { backend: AudioBackendKind::Synthetic, ..AudioConfig::default() };
        let mut engine = AudioEngine::start(&synth, &AnalysisConfig::default()).unwrap();
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(20));
            engine.tick(0.02);
        }
        assert!(engine.frame().features.rms > 0.0);
        assert_eq!(engine.status().backend, "synthetic");
        let bad = AudioConfig { backend: AudioBackendKind::File, file: None, ..AudioConfig::default() };
        assert!(engine.restart(&bad).is_err());
        assert_eq!(engine.status().backend, "synthetic", "previous capture restored");
        assert_eq!(engine.audio_config().backend, AudioBackendKind::Synthetic);
    }
}
