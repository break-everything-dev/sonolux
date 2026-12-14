//! `sonolux doctor`: explain what works in this session and how to fix what doesn't.

use std::sync::Arc;

use anyhow::{bail, Result};
use serde::Serialize;
use sonolux_core::config::{AudioBackendKind, Config};
use sonolux_core::ipc::{AudioState, Client, Request, Response};
use sonolux_core::preset::PresetLibrary;
use sonolux_platform::{BackendChoice, SessionType};
use sonolux_render::glow::{self, HasContext};
use sonolux_render::{OfflineRenderer, RenderSettings};

use super::{config_path, pretty_path, socket_path};
use crate::app::ipc_server::{probe, SocketState};
use crate::cli::GlobalArgs;

/// Outcome of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Fine.
    Ok,
    /// Works, but could be better.
    Warn,
    /// Broken.
    Fail,
    /// For information.
    Info,
}

impl Level {
    fn symbol(self) -> &'static str {
        match self {
            Self::Ok => "\u{2713}",
            Self::Warn => "\u{26a0}",
            Self::Fail => "\u{2717}",
            Self::Info => "\u{b7}",
        }
    }
}

/// One diagnostic line.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    /// Group heading.
    pub section: &'static str,
    /// Result.
    pub level: Level,
    /// What was found.
    pub message: String,
    /// How to fix it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

#[derive(Debug, Default)]
struct Report {
    checks: Vec<Check>,
}

impl Report {
    fn add(&mut self, section: &'static str, level: Level, message: impl Into<String>, fix: Option<String>) {
        self.checks.push(Check { section, level, message: message.into(), fix });
    }
}

fn session(report: &mut Report) {
    const S: &str = "Session";
    let env = sonolux_platform::detect_environment();
    let desktop = env.desktop.clone().unwrap_or_else(|| "unknown desktop".into());
    let wm = env.compositor.clone().or_else(|| env.x11_wm.clone()).unwrap_or_else(|| "unknown".into());
    match env.session {
        SessionType::Wayland => report.add(
            S,
            Level::Ok,
            format!(
                "Wayland session ({}) on {desktop}, compositor {wm}",
                env.wayland_display.clone().unwrap_or_default()
            ),
            None,
        ),
        SessionType::X11 => report.add(
            S,
            Level::Ok,
            format!(
                "X11 session ({}) on {desktop}, window manager {wm}",
                env.x11_display.clone().unwrap_or_default()
            ),
            None,
        ),
        SessionType::Unknown => report.add(
            S,
            Level::Fail,
            "no display found: only `sonolux render` and `sonolux daemon --headless` work",
            Some(
                "run Sonolux inside your desktop session; for the systemd service run \
                 `systemctl --user import-environment WAYLAND_DISPLAY DISPLAY`"
                    .into(),
            ),
        ),
    }
    if env.session == SessionType::Wayland {
        report.add(
            S,
            if env.layer_shell || env.xwayland { Level::Ok } else { Level::Warn },
            format!(
                "layer-shell: {}, XWayland: {}",
                if env.layer_shell { "yes" } else { "no" },
                if env.xwayland { "yes" } else { "no" }
            ),
            (!env.layer_shell && !env.xwayland).then(|| "enable XWayland for desktop mode".into()),
        );
    }
    if env.x11_display.is_some() && env.session != SessionType::Unknown {
        if !env.x11_compositing && env.recommended == Some(BackendChoice::X11) {
            report.add(
                S,
                Level::Warn,
                "no X11 compositing manager: the desktop visualizer cannot be transparent",
                Some("enable compositing in your window manager, or start picom".into()),
            );
        }
        if !env.x11_input_shape && env.recommended == Some(BackendChoice::X11) {
            report.add(S, Level::Warn, "the X server lacks input shapes: click-through will not work", None);
        }
    }
    match (env.recommended, env.recommended_window) {
        (Some(d), Some(w)) => {
            report.add(S, Level::Ok, format!("backend: {d} for the desktop, {w} for windows"), None)
        }
        (None, Some(w)) => report.add(
            S,
            Level::Warn,
            format!("desktop mode is not possible here; windows and full screen use {w}"),
            None,
        ),
        _ => {}
    }
    for note in env.notes {
        report.add(S, Level::Info, note, None);
    }
    match crate::accent::read_with_timeout() {
        Some((rgb, source)) => {
            report.add(S, Level::Ok, format!("accent colour {} (from the {source})", rgb.to_hex()), None)
        }
        None => report.add(
            S,
            Level::Info,
            "no desktop accent colour found (palette \"accent\" uses a calm blue)",
            None,
        ),
    }
}

fn graphics(report: &mut Report) {
    const S: &str = "Graphics";
    let library = Arc::new(PresetLibrary::empty());
    match OfflineRenderer::new(16, 16, library, RenderSettings::default()) {
        Ok(off) => {
            let gl = off.gl();
            let (renderer, version) = match off.make_current() {
                // SAFETY: the renderer's context was just made current on this
                // thread; these queries only read driver strings.
                Ok(()) => unsafe {
                    (gl.get_parameter_string(glow::RENDERER), gl.get_parameter_string(glow::VERSION))
                },
                Err(e) => (format!("unknown ({e})"), String::new()),
            };
            let software = ["llvmpipe", "softpipe", "swrast"].iter().any(|s| renderer.contains(s));
            report.add(
                S,
                if software { Level::Warn } else { Level::Ok },
                format!("OpenGL {version} on {renderer}"),
                software.then(|| {
                    "software rendering is slow: lower render.fps / render.render_scale, or install GPU drivers".into()
                }),
            );
        }
        Err(e) => report.add(
            S,
            Level::Fail,
            format!("cannot create an OpenGL 3.3 context: {e}"),
            Some("install Mesa (libegl1, libgl1-mesa-dri) or your GPU's OpenGL drivers".into()),
        ),
    }
}

fn audio(
    report: &mut Report,
    daemon_audio: Option<(String, String, AudioState)>,
    configured: AudioBackendKind,
) {
    const S: &str = "Audio";
    if let Some((backend, device, state)) = daemon_audio {
        let (level, text) = match &state {
            AudioState::Playing => (Level::Ok, "capturing, music playing".to_owned()),
            AudioState::Silent => (Level::Ok, "capturing (silent right now)".to_owned()),
            AudioState::Connecting => (Level::Warn, "connecting to the sound server".to_owned()),
            AudioState::Error(e) => (Level::Fail, format!("capture failed: {e}")),
        };
        let device = if device.is_empty() { "default monitor".to_owned() } else { device };
        report.add(S, level, format!("daemon: {backend} \u{b7} {device} \u{b7} {text}"), None);
    }
    let backends = sonolux_audio::available_backends();
    for b in &backends {
        if matches!(b.kind, AudioBackendKind::File | AudioBackendKind::Synthetic) {
            continue;
        }
        let wanted = configured == b.kind;
        let level = match (b.available, wanted) {
            (true, _) => Level::Ok,
            (false, true) => Level::Fail,
            (false, false) => Level::Info,
        };
        report.add(S, level, format!("{}: {}", b.name, b.detail), None);
    }
    let server = backends
        .iter()
        .any(|b| b.available && matches!(b.kind, AudioBackendKind::Pipewire | AudioBackendKind::Pulse));
    if configured == AudioBackendKind::Auto && !server {
        report.add(
            S,
            Level::Fail,
            "no PipeWire or PulseAudio server answers",
            Some(
                "start your sound server, or set audio.backend = \"fifo\" (MPD) or \"synthetic\" to test"
                    .into(),
            ),
        );
    }
    match sonolux_audio::list_sources() {
        Ok(sources) => match sources.iter().find(|s| s.is_default && s.is_monitor) {
            Some(m) => {
                report.add(S, Level::Ok, format!("monitor source: {} ({})", m.description, m.name), None)
            }
            None if sources.iter().any(|s| s.is_monitor) => {
                report.add(S, Level::Warn, "no monitor of the default output found; set audio.device", None)
            }
            None => report.add(
                S,
                Level::Warn,
                "no monitor sources: Sonolux cannot hear what is playing",
                Some("select an output device in your sound settings".into()),
            ),
        },
        Err(e) if server => report.add(S, Level::Warn, format!("cannot list sources: {e}"), None),
        Err(_) => {}
    }
}

fn config_and_presets(report: &mut Report, global: &GlobalArgs) -> Result<()> {
    const S: &str = "Configuration";
    let path = config_path(global);
    let check = super::config_cmd::check(&path)?;
    if !check.exists {
        report.add(S, Level::Ok, format!("{} not present: defaults in use", pretty_path(&path)), None);
    } else if check.is_ok() {
        report.add(S, Level::Ok, format!("{} is valid", pretty_path(&path)), None);
    }
    for e in &check.errors {
        report.add(S, Level::Fail, e.clone(), Some("run `sonolux config edit`".into()));
    }
    for w in &check.warnings {
        report.add(S, Level::Warn, w.clone(), None);
    }
    let library = PresetLibrary::load(&crate::app::user_preset_dirs());
    let user = library.iter().filter(|p| p.origin != sonolux_core::preset::PresetOrigin::Builtin).count();
    let transparent = library.iter().filter(|p| p.manifest.transparent).count();
    report.add(
        "Presets",
        if library.is_empty() { Level::Fail } else { Level::Ok },
        format!(
            "{} presets ({} for the desktop, {} from {}), {} palettes",
            library.len(),
            transparent,
            user,
            pretty_path(&sonolux_core::paths::user_presets_dir()),
            library.palettes().count()
        ),
        None,
    );
    for e in library.errors() {
        report.add("Presets", Level::Warn, format!("skipped: {e}"), None);
    }
    Ok(())
}

fn daemon(report: &mut Report, global: &GlobalArgs) -> Option<(String, String, AudioState)> {
    const S: &str = "Daemon";
    let socket = socket_path(global);
    let mut audio = None;
    match probe(&socket) {
        SocketState::Live => {
            let status = Client::connect(&socket).ok().and_then(|mut c| match c.request(Request::Status) {
                Ok(Response::Status(st)) => Some(st),
                _ => None,
            });
            match status {
                Some(st) => {
                    report.add(
                        S,
                        Level::Ok,
                        format!(
                            "running: pid {}, {} on {}, {} instance(s)",
                            st.pid,
                            st.platform,
                            st.compositor,
                            st.instances.len()
                        ),
                        None,
                    );
                    audio = Some((st.audio_backend, st.audio_device, st.audio_state));
                }
                None => report.add(S, Level::Warn, "socket exists but the daemon does not answer", None),
            }
        }
        SocketState::Stale => report.add(
            S,
            Level::Warn,
            format!("stale socket {} (a previous daemon crashed?)", socket.display()),
            Some("`sonolux daemon` removes it automatically".into()),
        ),
        SocketState::Free => report.add(
            S,
            Level::Info,
            "not running",
            Some("start it with `sonolux service enable` (now and at login) or `sonolux daemon`".into()),
        ),
    }
    let st = super::service::collect_status(global);
    if st.unit_installed {
        report.add(
            S,
            Level::Info,
            format!("systemd unit installed (enabled: {}, active: {})", st.unit_enabled, st.unit_active),
            None,
        );
    } else if st.autostart_installed {
        report.add(S, Level::Info, "starts at login via XDG autostart", None);
    }
    audio
}

/// Run every check and print the report.
pub fn run(global: &GlobalArgs) -> Result<()> {
    let mut report = Report::default();
    session(&mut report);
    graphics(&mut report);
    // Ask the daemon first (its audio state belongs in the Audio section),
    // but list the daemon section last.
    let mut daemon_report = Report::default();
    let daemon_audio = daemon(&mut daemon_report, global);
    let configured = Config::load(&config_path(global)).map(|c| c.audio.backend).unwrap_or_default();
    audio(&mut report, daemon_audio, configured);
    config_and_presets(&mut report, global)?;
    report.checks.extend(daemon_report.checks);
    let failed = report.checks.iter().filter(|c| c.level == Level::Fail).count();
    if global.json {
        println!("{}", serde_json::to_string_pretty(&report.checks)?);
    } else {
        let mut section = "";
        for c in &report.checks {
            if c.section != section {
                section = c.section;
                println!("\n{section}");
            }
            println!("  {} {}", c.level.symbol(), c.message);
            if let Some(fix) = &c.fix {
                println!("    \u{2192} {fix}");
            }
        }
        println!();
        let warned = report.checks.iter().filter(|c| c.level == Level::Warn).count();
        match (failed, warned) {
            (0, 0) => println!("Everything looks good."),
            (0, w) => println!("{w} warning(s); Sonolux should work."),
            (f, _) => println!("{f} problem(s) found."),
        }
    }
    if failed > 0 {
        bail!(super::ExitError::new(1, format!("{failed} check(s) failed")));
    }
    Ok(())
}
