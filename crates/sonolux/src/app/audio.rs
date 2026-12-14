//! The process's single audio engine, as seen by the app.
//!
//! Wraps `sonolux_audio` so the rest of the app only deals with
//! [`AudioFrame`]s and an [`AudioReport`] for `status`. Capture failures never
//! stop the app: the engine reports the error and is retried periodically.

use std::time::{Duration, Instant};

use sonolux_core::audio::AudioFrame;
use sonolux_core::config::Config;
use sonolux_core::ipc::AudioState;

use super::state::AudioReport;

/// How often a failed capture is retried.
const RETRY_INTERVAL: Duration = Duration::from_secs(5);

/// Audio capture + analysis.
#[derive(Debug)]
pub struct AudioInput {
    frame: AudioFrame,
    report: AudioReport,
    config: Config,
    last_attempt: Option<Instant>,
    sensitivity: f32,
}

impl AudioInput {
    /// Start capturing as configured. Never fails: errors show up in [`Self::report`].
    pub fn start(config: &Config) -> Self {
        let mut input = Self {
            frame: AudioFrame::silent(),
            report: AudioReport::default(),
            config: config.clone(),
            last_attempt: None,
            sensitivity: config.analysis.sensitivity,
        };
        input.connect();
        input
    }

    fn connect(&mut self) {
        self.last_attempt = Some(Instant::now());
        // TODO(audio): open `sonolux_audio`'s engine here once its API lands.
        self.report = AudioReport {
            backend: format!("{:?}", self.config.audio.backend).to_lowercase(),
            device: self.config.audio.device.clone().unwrap_or_default(),
            state: AudioState::Error("audio capture is not available in this build yet".into()),
        };
    }

    /// Analyse whatever arrived since the last call (`dt` seconds ago).
    pub fn update(&mut self, _dt: f32) -> &AudioFrame {
        if matches!(self.report.state, AudioState::Error(_))
            && self.last_attempt.is_none_or(|t| t.elapsed() >= RETRY_INTERVAL)
        {
            self.connect();
        }
        &self.frame
    }

    /// The latest frame without analysing.
    pub fn frame(&self) -> &AudioFrame {
        &self.frame
    }

    /// Status for `sonolux status`.
    pub fn report(&self) -> &AudioReport {
        &self.report
    }

    /// Apply a reloaded config (restarts capture if the audio settings changed).
    pub fn apply_config(&mut self, config: &Config) {
        let restart = config.audio != self.config.audio || config.analysis != self.config.analysis;
        self.config = config.clone();
        if restart {
            self.connect();
        }
    }

    /// Change the analyzer's sensitivity (arrow keys).
    pub fn set_sensitivity(&mut self, sensitivity: f32) {
        self.sensitivity = sensitivity;
    }
}
