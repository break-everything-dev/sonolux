//! SIGINT/SIGTERM shut down gracefully, SIGHUP reloads the config.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::{Handle, Signals};

use super::{AppEvent, EventSink};

/// Forwards events to the main loop once it exists. Signals are installed
/// before the socket is bound (so an early SIGTERM is never fatal), but the
/// main loop's sink only exists later; a shutdown requested in between is
/// remembered and delivered on [`Relay::connect`].
#[derive(Default)]
pub struct Relay {
    sink: Mutex<Option<EventSink>>,
    early_shutdown: AtomicBool,
}

impl std::fmt::Debug for Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay").finish_non_exhaustive()
    }
}

impl Relay {
    /// A relay with no main loop yet.
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    fn send(&self, event: AppEvent) -> bool {
        let sink = self.sink.lock().unwrap_or_else(|p| p.into_inner()).clone();
        match sink {
            Some(sink) => sink(event),
            None => {
                if matches!(event, AppEvent::Shutdown) {
                    self.early_shutdown.store(true, Ordering::SeqCst);
                }
                true
            }
        }
    }

    /// Attach the main loop; delivers a shutdown that arrived before.
    pub fn connect(&self, sink: EventSink) {
        *self.sink.lock().unwrap_or_else(|p| p.into_inner()) = Some(sink.clone());
        if self.early_shutdown.swap(false, Ordering::SeqCst) {
            sink(AppEvent::Shutdown);
        }
    }
}

/// Stops the signal thread when dropped.
#[derive(Debug)]
pub struct SignalGuard {
    handle: Handle,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for SignalGuard {
    fn drop(&mut self) {
        self.handle.close();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Route signals to the main loop through `relay`. A second SIGINT/SIGTERM
/// while shutting down exits immediately, in case something hangs.
pub fn install(relay: Arc<Relay>) -> Result<SignalGuard> {
    let sink = move |event| relay.send(event);
    let mut signals = Signals::new([SIGINT, SIGTERM, SIGHUP]).context("cannot install signal handlers")?;
    let handle = signals.handle();
    let thread = std::thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            let mut stopping = false;
            for sig in signals.forever() {
                match sig {
                    SIGHUP => {
                        sink(AppEvent::ReloadConfig);
                    }
                    _ if stopping => {
                        tracing::warn!("second termination signal: exiting immediately");
                        std::process::exit(130);
                    }
                    _ => {
                        stopping = true;
                        if !sink(AppEvent::Shutdown) {
                            std::process::exit(130);
                        }
                    }
                }
            }
        })
        .context("cannot start signal thread")?;
    Ok(SignalGuard { handle, thread: Some(thread) })
}
