//! The visualizer process behind `sonolux run` and `sonolux daemon`.
//!
//! * [`state`]: GL-free application state and IPC request handling.
//! * [`ipc_server`] / [`events`]: the control socket.
//! * [`scheduler`] / [`idle`]: pure timing logic (auto-advance, silence).
//! * `headless`: a main loop without any surfaces (`daemon --headless`).
//! * `platform_glue`: the `sonolux_platform::AppHandler` that renders.

// TODO(platform): the platform glue uses the remaining items; drop this then.
#![allow(dead_code)]

pub mod events;
pub mod idle;
pub mod instance;
pub mod ipc_server;
pub mod scheduler;
pub mod state;

mod audio;
mod headless;
mod signals;
mod watch;

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use sonolux_core::config::{Config, InstanceConfig};
use sonolux_core::ipc::{ErrorKind, Request, Response};

use self::ipc_server::{error, Dispatcher};
use self::state::{AppState, ConfigOverrides, Host};

/// Messages into the main loop from other threads.
#[derive(Debug)]
pub enum AppEvent {
    /// An IPC request; answer on the channel.
    Request(Request, mpsc::Sender<Response>),
    /// SIGINT / SIGTERM.
    Shutdown,
    /// SIGHUP: re-read the config.
    ReloadConfig,
    /// `--watch` saw user preset files change.
    PresetsChanged,
}

/// Delivers an [`AppEvent`] to the main loop; `false` if the loop is gone.
pub type EventSink = Arc<dyn Fn(AppEvent) -> bool + Send + Sync>;

/// How long an IPC request may wait for the main loop.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// A [`Dispatcher`] that forwards requests to the main loop and waits.
pub fn dispatcher(sink: EventSink) -> Dispatcher {
    Arc::new(move |request| {
        let (tx, rx) = mpsc::channel();
        if !sink(AppEvent::Request(request, tx)) {
            return error(ErrorKind::Internal, "the daemon is shutting down");
        }
        rx.recv_timeout(REQUEST_TIMEOUT)
            .unwrap_or_else(|_| error(ErrorKind::Internal, "the daemon did not answer in time"))
    })
}

/// Apply one [`AppEvent`] on the main thread.
pub fn handle_event(state: &mut AppState, host: &mut dyn Host, event: AppEvent) {
    match event {
        AppEvent::Request(request, reply) => {
            let response = state.handle(request, host);
            // The client may have given up waiting; nothing to do then.
            let _ = reply.send(response);
        }
        AppEvent::Shutdown => {
            tracing::info!("shutting down");
            state.shutdown(host);
        }
        AppEvent::ReloadConfig => match state.reload_config(host) {
            Ok(()) => tracing::info!("config reloaded"),
            Err(e) => tracing::error!("config not reloaded: {e}"),
        },
        AppEvent::PresetsChanged => state.reload_presets(),
    }
}

/// Everything needed to start the visualizer process.
#[derive(Debug, Clone)]
pub struct LaunchOptions {
    /// Loaded configuration.
    pub config: Config,
    /// Where it came from (for `reload`).
    pub config_path: PathBuf,
    /// Daemon semantics (start configured instances, survive with none).
    pub daemon: bool,
    /// No surfaces at all.
    pub headless: bool,
    /// Hot-reload user presets.
    pub watch: bool,
    /// IPC socket path.
    pub socket: PathBuf,
    /// Serve IPC on `socket` (false when another daemon owns it).
    pub serve_ipc: bool,
    /// `sonolux run`: the single instance to show.
    pub instance: Option<InstanceConfig>,
    /// Command-line config overrides.
    pub overrides: ConfigOverrides,
    /// `--size` for window mode.
    pub window_size: Option<(u32, u32)>,
}

/// User preset directories, in override order.
pub fn user_preset_dirs() -> Vec<PathBuf> {
    vec![sonolux_core::paths::user_presets_dir()]
}

/// Run until quit. Installs signal handlers, then binds the socket (so a
/// second daemon fails fast), then runs the main loop.
pub fn launch(opts: LaunchOptions) -> Result<()> {
    let relay = signals::Relay::new();
    let _signals = signals::install(relay.clone())?;
    let listener = if opts.serve_ipc { Some(ipc_server::bind(&opts.socket)?) } else { None };
    if opts.headless {
        headless::run(opts, listener, &relay)
    } else {
        run_platform(opts, listener, &relay)
    }
}

fn run_platform(
    opts: LaunchOptions,
    listener: Option<std::os::unix::net::UnixListener>,
    relay: &signals::Relay,
) -> Result<()> {
    // TODO(platform): drive `sonolux_platform::run` with an AppHandler once the
    // platform crate's API has landed. Until then only headless mode works.
    let _ = relay;
    if listener.is_some() {
        let _ = std::fs::remove_file(&opts.socket);
    }
    anyhow::bail!(
        "windowed modes are not available in this build yet (the platform backend is missing); \
         use `sonolux daemon --headless`"
    )
}
