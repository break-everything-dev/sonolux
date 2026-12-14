//! `pulse` backend: PulseAudio protocol capture (PulseAudio or pipewire-pulse).
//!
//! Recording uses the blocking "simple" API on the monitor source of the
//! default sink, so the thread sleeps inside `read` between fragments. A
//! second, introspection-only connection checks every few seconds whether the
//! default sink changed and, if so, reconnects to the new sink's monitor.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use libpulse_binding as pa;
use libpulse_simple_binding::Simple;
use pa::context::{Context, FlagSet, State};
use pa::mainloop::standard::Mainloop;
use pa::time::MicroSeconds;
use sonolux_core::config::AudioConfig;

use super::{Backoff, Sink};
use crate::SourceInfo;

/// Application name shown in volume controls.
const APP_NAME: &str = "Sonolux";
/// How often to check whether the default sink changed.
const DEFAULT_CHECK_INTERVAL: Duration = Duration::from_secs(2);
/// Timeout for introspection requests.
const QUERY_TIMEOUT: Duration = Duration::from_secs(2);

/// A short-lived connection used for queries (server info, source list).
pub(crate) struct Introspector {
    mainloop: Mainloop,
    context: Context,
}

impl Introspector {
    /// Connect (without autospawning a server) and wait until ready.
    pub fn connect() -> Result<Self, String> {
        let mut mainloop = Mainloop::new().ok_or("cannot create a PulseAudio main loop")?;
        let mut context = Context::new(&mainloop, APP_NAME).ok_or("cannot create a PulseAudio context")?;
        context.connect(None, FlagSet::NOAUTOSPAWN, None).map_err(|e| format!("cannot connect: {e}"))?;
        let deadline = Instant::now() + QUERY_TIMEOUT;
        loop {
            match context.get_state() {
                State::Ready => break,
                State::Failed | State::Terminated => {
                    return Err(format!("connection failed: {}", context.errno()));
                }
                _ => {}
            }
            Self::iterate(&mut mainloop, deadline)?;
        }
        Ok(Self { mainloop, context })
    }

    /// Run one main-loop iteration, waiting at most until `deadline`.
    fn iterate(mainloop: &mut Mainloop, deadline: Instant) -> Result<(), String> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("PulseAudio server did not answer in time".into());
        }
        // (`PAErr::to_string` returns an Option, so format via Display.)
        mainloop.prepare(Some(MicroSeconds(left.as_micros() as u64))).map_err(|e| format!("{e}"))?;
        mainloop.poll().map_err(|e| format!("{e}"))?;
        mainloop.dispatch().map_err(|e| format!("{e}"))?;
        Ok(())
    }

    /// Wait for an operation to finish.
    fn wait<T: ?Sized>(&mut self, op: &pa::operation::Operation<T>) -> Result<(), String> {
        let deadline = Instant::now() + QUERY_TIMEOUT;
        while op.get_state() == pa::operation::State::Running {
            Self::iterate(&mut self.mainloop, deadline)?;
        }
        Ok(())
    }

    /// `(server name and version, default sink name)`.
    pub fn server_info(&mut self) -> Result<(String, Option<String>), String> {
        let out = Rc::new(RefCell::new(None));
        let o = Rc::clone(&out);
        let op = self.context.introspect().get_server_info(move |info| {
            let name = format!(
                "{} {}",
                info.server_name.as_deref().unwrap_or("PulseAudio"),
                info.server_version.as_deref().unwrap_or("")
            );
            *o.borrow_mut() =
                Some((name.trim().to_owned(), info.default_sink_name.as_ref().map(|s| s.to_string())));
        });
        self.wait(&op)?;
        let result = out.borrow_mut().take();
        result.ok_or_else(|| "no server info".to_owned())
    }

    /// All sources (inputs and monitors of outputs).
    pub fn sources(&mut self) -> Result<Vec<SourceInfo>, String> {
        let out = Rc::new(RefCell::new(Vec::new()));
        let o = Rc::clone(&out);
        let op = self.context.introspect().get_source_info_list(move |item| {
            if let pa::callbacks::ListResult::Item(src) = item {
                o.borrow_mut().push(SourceInfo {
                    name: src.name.as_deref().unwrap_or_default().to_owned(),
                    description: src.description.as_deref().unwrap_or_default().to_owned(),
                    is_monitor: src.monitor_of_sink.is_some(),
                    is_default: false,
                });
            }
        });
        self.wait(&op)?;
        let mut list = std::mem::take(&mut *out.borrow_mut());
        if let Ok((_, Some(sink))) = self.server_info() {
            let monitor = format!("{sink}.monitor");
            for s in &mut list {
                s.is_default = s.name == monitor;
            }
        }
        Ok(list)
    }
}

impl Drop for Introspector {
    fn drop(&mut self) {
        self.context.disconnect();
    }
}

/// Check that a PulseAudio(-compatible) server answers; returns its name.
pub(crate) fn probe() -> Result<String, String> {
    Introspector::connect()?.server_info().map(|(name, _)| name)
}

/// Sources known to the server, for device pickers.
pub(crate) fn list_sources() -> Result<Vec<SourceInfo>, String> {
    Introspector::connect()?.sources()
}

/// Record until stopped, reconnecting with backoff.
pub(crate) fn run(cfg: &AudioConfig, mut sink: Sink) {
    let rate = cfg.sample_rate.clamp(8_000, 192_000);
    let spec = pa::sample::Spec { format: pa::sample::Format::F32le, channels: 2, rate };
    let frame_bytes = 8usize;
    let frag_frames = (rate as usize * cfg.latency_ms.clamp(2, 500) as usize / 1000).max(32);
    let frag_bytes = frag_frames * frame_bytes;
    let attr = pa::def::BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: frag_bytes as u32,
    };
    let follow_default = cfg.device.is_none();
    let mut buf = vec![0u8; frag_bytes];
    let mut backoff = Backoff::new();

    while !sink.stopped() {
        sink.set_connecting();
        // Resolve the default sink's monitor by name, so we can notice when
        // the default changes; fall back to the server's alias.
        let mut introspector = if follow_default { Introspector::connect().ok() } else { None };
        let default_sink =
            introspector.as_mut().and_then(|i| i.server_info().ok()).and_then(|(_, sink)| sink);
        let device = match (&cfg.device, &default_sink) {
            (Some(d), _) => d.clone(),
            (None, Some(s)) => format!("{s}.monitor"),
            (None, None) => "@DEFAULT_MONITOR@".to_owned(),
        };
        let simple = Simple::new(
            None,
            APP_NAME,
            pa::stream::Direction::Record,
            Some(&device),
            "Visualizer",
            &spec,
            None,
            Some(&attr),
        );
        let simple = match simple {
            Ok(s) => s,
            Err(e) => {
                sink.set_error(format!("cannot record from {device}: {e}"));
                if backoff.wait(&sink) {
                    return;
                }
                continue;
            }
        };
        backoff.reset();
        sink.set_device(device.clone());
        sink.set_format(rate, 2);
        sink.set_running();
        tracing::info!(%device, rate, latency_ms = cfg.latency_ms, "PulseAudio capture connected");

        let mut next_check = Instant::now() + DEFAULT_CHECK_INTERVAL;
        let lost = loop {
            if sink.stopped() {
                return;
            }
            if let Err(e) = simple.read(&mut buf) {
                break format!("read failed: {e}");
            }
            sink.push_f32le(&buf, 2);
            if follow_default && Instant::now() >= next_check {
                next_check = Instant::now() + DEFAULT_CHECK_INTERVAL;
                let current = introspector.as_mut().and_then(|i| i.server_info().ok()).map(|(_, s)| s);
                match current {
                    Some(now) if now != default_sink => {
                        tracing::info!(new = ?now, "default output changed; following it");
                        break String::new();
                    }
                    Some(_) => {}
                    // Introspection connection lost: reconnect it lazily.
                    None => introspector = Introspector::connect().ok(),
                }
            }
        };
        if !lost.is_empty() {
            sink.set_error(lost);
            if backoff.wait(&sink) {
                return;
            }
        }
    }
}
