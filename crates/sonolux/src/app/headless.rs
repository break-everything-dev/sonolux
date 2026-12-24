//! The main loop without any surfaces (`sonolux daemon --headless`).
//!
//! Runs the same [`AppState`], IPC server, playlist and audio analysis as the
//! real visualizer, so control commands can be exercised in CI without a
//! display or GL.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use sonolux_core::config::InstanceConfig;
use sonolux_core::output::OutputInfo;

use super::audio::AudioInput;
use super::events::EventBus;
use super::state::{AppState, Host, HostError, StateOptions};
use super::{handle_event, signals, user_preset_dirs, watch, AppEvent, EventSink, LaunchOptions};

/// Analysis rate while any instance is active.
const ACTIVE_HZ: f32 = 30.0;

/// A host with no windowing system: instances exist only as state.
#[derive(Debug, Default)]
pub struct HeadlessHost {
    quit: bool,
}

impl Host for HeadlessHost {
    fn outputs(&mut self) -> Result<Vec<OutputInfo>, HostError> {
        Ok(Vec::new())
    }
    fn open(&mut self, _instance: &InstanceConfig) -> Result<Vec<String>, HostError> {
        Ok(Vec::new())
    }
    fn close(&mut self, _name: &str) {}
    fn quit(&mut self) {
        self.quit = true;
    }
}

/// Poll interval while idle. The config is validated, but a NaN must never
/// reach `Duration` (it panics), so clamp defensively here too.
fn idle_interval(hz: f32) -> Duration {
    let hz = if hz.is_finite() { hz.clamp(0.1, 60.0) } else { 4.0 };
    Duration::from_secs_f32(1.0 / hz)
}

/// Run headless until quit.
pub fn run(opts: &LaunchOptions, bus: &EventBus, relay: &signals::Relay) -> Result<()> {
    let user_dirs = user_preset_dirs();
    let library = Arc::new(super::state::load_library(&user_dirs));
    let mut state = AppState::new(
        opts.config.clone(),
        library,
        StateOptions {
            config_path: opts.config_path.clone(),
            user_preset_dirs: user_dirs.clone(),
            daemon: opts.daemon,
            overrides: opts.overrides.clone(),
            platform: "headless".into(),
            compositor: "none".into(),
            // A test mode without graphics: nothing worth keeping.
            save_usage: false,
        },
        bus.clone(),
    );

    let (tx, rx) = mpsc::channel::<AppEvent>();
    let sink: EventSink = Arc::new(move |ev| tx.send(ev).is_ok());
    let _watcher = if opts.watch { Some(watch::spawn(user_dirs, sink.clone())?) } else { None };

    let mut host = HeadlessHost::default();
    let mut audio = AudioInput::start(state.config());
    state.audio = audio.report().clone();
    if let Some(inst) = opts.instance.clone() {
        if let Err(e) = state.start(inst, &mut host) {
            anyhow::bail!(e.message);
        }
    } else if opts.daemon && opts.no_instances {
        state.hold_configured();
    } else if opts.daemon {
        state.start_configured(&mut host);
    }
    relay.connect(sink.clone());
    tracing::info!("headless daemon ready");

    let mut last_tick = Instant::now();
    let mut active = true;
    let mut config_serial = state.config_serial();
    let mut sensitivity_serial = state.sensitivity().1;
    while !host.quit && !state.quit_requested() {
        let interval = if active {
            Duration::from_secs_f32(1.0 / ACTIVE_HZ)
        } else {
            idle_interval(state.config().render.idle_poll_hz)
        };
        let wait = interval.saturating_sub(last_tick.elapsed());
        match rx.recv_timeout(wait) {
            Ok(event) => {
                handle_event(&mut state, &mut host, event);
                // Changes may need frames again (e.g. `next` while idle).
                active = true;
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32();
        last_tick = now;
        if state.config_serial() != config_serial {
            config_serial = state.config_serial();
            audio.apply_config(state.config());
        }
        let (sensitivity, serial) = state.sensitivity();
        if serial != sensitivity_serial {
            sensitivity_serial = serial;
            audio.set_sensitivity(sensitivity);
        }
        audio.set_active(state.needs_audio());
        let frame = audio.update(dt);
        active = state.tick(frame, dt, now);
        if state.audio != *audio.report() {
            state.audio = audio.report().clone();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_interval_survives_any_value() {
        assert_eq!(idle_interval(4.0), Duration::from_millis(250));
        for hz in [f32::NAN, f32::INFINITY, -1.0, 0.0, 1e30] {
            let d = idle_interval(hz);
            assert!(d >= Duration::from_millis(16) && d <= Duration::from_secs(10), "{hz}: {d:?}");
        }
    }
}
