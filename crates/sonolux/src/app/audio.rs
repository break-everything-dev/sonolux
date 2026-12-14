//! The process's single audio engine, as seen by the app.
//!
//! Wraps [`sonolux_audio::AudioEngine`] so the rest of the app only deals with
//! [`AudioFrame`]s and an [`AudioReport`] for `status`. Capture failures never
//! stop the app: the error shows in the report, the visuals see silence, and
//! starting the engine is retried periodically.

use std::time::{Duration, Instant};

use sonolux_audio::{backend_name, AudioEngine};
use sonolux_core::audio::AudioFrame;
use sonolux_core::config::{AnalysisConfig, Config};
use sonolux_core::ipc::AudioState;

use super::state::AudioReport;

/// How often a failed engine start is retried.
const RETRY_INTERVAL: Duration = Duration::from_secs(5);
/// How often the status report is refreshed (it allocates, so not per frame).
const REPORT_INTERVAL: Duration = Duration::from_millis(500);

/// Audio capture + analysis.
#[derive(Debug)]
pub struct AudioInput {
    engine: Option<AudioEngine>,
    /// Shown while no engine runs.
    silent: AudioFrame,
    report: AudioReport,
    config: Config,
    sensitivity: f32,
    last_attempt: Instant,
    last_report: Instant,
    /// Capture stopped on purpose (see [`AudioInput::set_active`]).
    suspended: bool,
}

impl AudioInput {
    /// Start capturing as configured. Never fails: errors show up in [`Self::report`].
    pub fn start(config: &Config) -> Self {
        let now = Instant::now();
        let mut input = Self {
            engine: None,
            silent: AudioFrame::silent(),
            report: AudioReport::default(),
            config: config.clone(),
            sensitivity: config.analysis.sensitivity,
            last_attempt: now,
            last_report: now,
            suspended: false,
        };
        input.connect();
        input
    }

    fn analysis(&self) -> AnalysisConfig {
        AnalysisConfig { sensitivity: self.sensitivity, ..self.config.analysis.clone() }
    }

    fn connect(&mut self) {
        self.last_attempt = Instant::now();
        match AudioEngine::start(&self.config.audio, &self.analysis()) {
            Ok(engine) => {
                self.engine = Some(engine);
                self.refresh_report();
            }
            Err(e) => {
                if !matches!(&self.report.state, AudioState::Error(old) if *old == e.to_string()) {
                    tracing::warn!("audio: {e} (retrying every {} s)", RETRY_INTERVAL.as_secs());
                }
                self.engine = None;
                self.report = AudioReport {
                    backend: backend_name(self.config.audio.backend).to_owned(),
                    device: self.config.audio.device.clone().unwrap_or_default(),
                    state: AudioState::Error(e.to_string()),
                };
            }
        }
    }

    /// Stop capturing while nothing needs audio (every visualizer paused,
    /// no level meter open), so a paused daemon uses no CPU for audio; start
    /// again when something does.
    pub fn set_active(&mut self, active: bool) {
        if active != self.suspended {
            return;
        }
        if active {
            tracing::debug!("audio: resuming capture");
            self.suspended = false;
            self.connect();
        } else {
            tracing::debug!("audio: nothing needs audio; capture suspended");
            self.suspended = true;
            // Dropping the engine stops and joins its capture thread.
            self.engine = None;
            self.report.state = AudioState::Paused;
        }
    }

    fn refresh_report(&mut self) {
        self.last_report = Instant::now();
        if let Some(engine) = &self.engine {
            let st = engine.status();
            let report = AudioReport { backend: st.backend, device: st.device, state: st.state };
            if report != self.report {
                tracing::debug!("audio: {} {} {:?}", report.backend, report.device, report.state);
                self.report = report;
            }
        }
    }

    /// Analyse whatever arrived since the last call (`dt` seconds ago).
    pub fn update(&mut self, dt: f32) -> &AudioFrame {
        if self.suspended {
            return &self.silent;
        }
        if self.engine.is_none() && self.last_attempt.elapsed() >= RETRY_INTERVAL {
            self.connect();
        }
        if self.last_report.elapsed() >= REPORT_INTERVAL {
            self.refresh_report();
        }
        match &mut self.engine {
            Some(engine) => engine.tick(dt),
            None => &self.silent,
        }
    }

    /// The latest frame without analysing.
    pub fn frame(&self) -> &AudioFrame {
        self.engine.as_ref().map_or(&self.silent, AudioEngine::frame)
    }

    /// Status for `sonolux status`.
    pub fn report(&self) -> &AudioReport {
        &self.report
    }

    /// Apply a reloaded config: restart capture if the audio settings
    /// changed, retune the analyzer if the analysis settings did.
    pub fn apply_config(&mut self, config: &Config) {
        let audio_changed = config.audio != self.config.audio;
        let analysis_changed = config.analysis != self.config.analysis;
        self.config = config.clone();
        if analysis_changed {
            self.sensitivity = config.analysis.sensitivity;
        }
        match &mut self.engine {
            Some(engine) if audio_changed => {
                if let Err(e) = engine.restart(&config.audio) {
                    tracing::error!("audio: cannot switch capture: {e}; keeping the previous source");
                }
                let analysis = self.analysis();
                if let Some(engine) = &mut self.engine {
                    engine.set_analysis_config(&analysis);
                }
            }
            Some(engine) if analysis_changed => engine.set_analysis_config(&AnalysisConfig {
                sensitivity: self.sensitivity,
                ..config.analysis.clone()
            }),
            Some(_) => {}
            None if self.suspended => {}
            None => self.connect(),
        }
        self.refresh_report();
    }

    /// Change the analyzer's sensitivity (arrow keys).
    pub fn set_sensitivity(&mut self, sensitivity: f32) {
        if sensitivity == self.sensitivity {
            return;
        }
        self.sensitivity = sensitivity;
        let analysis = self.analysis();
        if let Some(engine) = &mut self.engine {
            engine.set_analysis_config(&analysis);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::config::AudioBackendKind;

    #[test]
    fn synthetic_audio_plays_and_bad_config_reports_errors() {
        let mut cfg = Config::default();
        cfg.audio.backend = AudioBackendKind::Synthetic;
        let mut input = AudioInput::start(&cfg);
        let mut rms = 0.0f32;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(15));
            rms = rms.max(input.update(0.015).features.rms);
        }
        assert!(rms > 0.0);
        assert_eq!(input.report().backend, "synthetic");

        cfg.audio.backend = AudioBackendKind::File;
        cfg.audio.file = None;
        let input = AudioInput::start(&cfg);
        assert!(matches!(input.report().state, AudioState::Error(_)));
        assert_eq!(input.frame().features.silence, 1.0);
    }

    #[test]
    fn capture_stops_while_nothing_needs_audio() {
        let mut cfg = Config::default();
        cfg.audio.backend = AudioBackendKind::Synthetic;
        let mut input = AudioInput::start(&cfg);
        assert!(input.engine.is_some());
        input.set_active(false);
        assert!(input.engine.is_none(), "the capture thread is stopped");
        assert_eq!(input.report().state, AudioState::Paused);
        // No reconnection attempts while suspended, whatever the config does.
        input.last_attempt -= RETRY_INTERVAL * 2;
        assert_eq!(input.update(0.1).features.silence, 1.0);
        input.apply_config(&cfg);
        assert!(input.engine.is_none());
        input.set_active(true);
        assert!(input.engine.is_some());
        assert_ne!(input.report().state, AudioState::Paused);
    }
}
