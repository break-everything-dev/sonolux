//! The visualizer process behind `sonolux run` and `sonolux daemon`.
//!
//! * [`state`]: GL-free application state and IPC request handling.
//! * [`ipc_server`] / [`events`]: the control socket.
//! * [`scheduler`] / [`idle`]: pure timing logic (auto-advance, silence).
//! * `headless`: a main loop without any surfaces (`daemon --headless`).
//! * `platform_glue`: the `sonolux_platform::AppHandler` that renders.

pub mod events;
pub mod idle;
pub mod instance;
pub mod ipc_server;
pub mod scheduler;
pub mod state;

mod audio;
mod headless;
mod platform_glue;
mod signals;
mod watch;

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use sonolux_core::config::{Config, InstanceConfig};
use sonolux_core::ipc::{ErrorKind, Request, Response};
use sonolux_core::palette::{PaletteChoice, Rgb};
use sonolux_render::{PaletteSelector, DEFAULT_ACCENT};

use self::ipc_server::{error, Dispatcher};
use self::state::{AppState, ConfigOverrides, Host};

/// The renderer's palette for a palette string (`render.palette`, IPC,
/// `--palette`), parsed by the one shared parser
/// ([`sonolux_core::palette::PaletteChoice`]). `accent` is the desktop
/// accent colour when known; otherwise the renderer's default accent is used.
pub fn palette_selector(palette: &str, accent: Option<Rgb>) -> PaletteSelector {
    match palette.parse::<PaletteChoice>() {
        Ok(PaletteChoice::Preset) | Err(_) => PaletteSelector::Preset,
        Ok(PaletteChoice::Auto) => PaletteSelector::Auto,
        Ok(PaletteChoice::Accent) => PaletteSelector::Accent(accent.unwrap_or(DEFAULT_ACCENT)),
        Ok(PaletteChoice::Color(rgb)) => PaletteSelector::Accent(rgb),
        Ok(PaletteChoice::Named(id)) => PaletteSelector::Named(id),
    }
}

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
    /// The desktop accent colour is known or changed.
    AccentChanged(sonolux_core::palette::Rgb),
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
        AppEvent::AccentChanged(rgb) => state.set_accent(rgb),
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

/// Run until quit: install signal handlers, bind and serve the socket (so a
/// second daemon fails fast and early requests wait for the loop), then run
/// the main loop; on the way out tell subscribers and remove the socket.
pub fn launch(opts: LaunchOptions) -> Result<()> {
    let relay = signals::Relay::new();
    let _signals = signals::install(&relay)?;
    let bus = events::EventBus::new();
    let mut server = match opts.serve_ipc {
        true => {
            let socket = ipc_server::bind(&opts.socket)?;
            Some(ipc_server::IpcServer::start(
                socket,
                opts.socket.clone(),
                bus.clone(),
                dispatcher(relay.sink()),
            )?)
        }
        false => None,
    };
    let result = if opts.headless {
        headless::run(&opts, &bus, &relay)
    } else {
        platform_glue::run(&opts, &bus, &relay)
    };
    bus.publish(sonolux_core::ipc::Event::ShuttingDown);
    if let Some(server) = server.as_mut() {
        server.shutdown();
    }
    tracing::info!("stopped");
    result
}
