//! `sonolux doctor`: explain what works in this session and how to fix what doesn't.

use std::process::{Command, Stdio};

use anyhow::{bail, Result};
use serde::Serialize;
use sonolux_core::ipc::{AudioState, Client, Request, Response};
use sonolux_core::preset::PresetLibrary;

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

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// Run a command with a timeout-free, quiet invocation; stdout on success.
fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn session(report: &mut Report) {
    const S: &str = "Session";
    let wayland = env("WAYLAND_DISPLAY");
    let x11 = env("DISPLAY");
    let kind = env("XDG_SESSION_TYPE").unwrap_or_default();
    let desktop = env("XDG_CURRENT_DESKTOP").unwrap_or_else(|| "unknown desktop".into());
    match (&wayland, &x11) {
        (Some(w), _) => report.add(S, Level::Ok, format!("Wayland session ({w}) on {desktop}"), None),
        (None, Some(d)) => report.add(S, Level::Ok, format!("X11 session ({d}) on {desktop}"), None),
        (None, None) => report.add(
            S,
            Level::Fail,
            format!("no display found (XDG_SESSION_TYPE={kind:?}); only `sonolux render` and the headless daemon work"),
            Some(
                "run Sonolux from inside your desktop session; for the systemd service run \
                 `systemctl --user import-environment WAYLAND_DISPLAY DISPLAY`"
                    .into(),
            ),
        ),
    }
    platform_checks(report);
}

/// Compositor capabilities and the recommended backend.
fn platform_checks(report: &mut Report) {
    const S: &str = "Session";
    // TODO(platform): use `sonolux_platform::detect_environment()` for
    // layer-shell / XWayland availability once the crate has landed.
    let desktop = env("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    if env("WAYLAND_DISPLAY").is_some() {
        if desktop.contains("gnome") {
            let xwayland = env("DISPLAY").is_some();
            report.add(
                S,
                if xwayland { Level::Ok } else { Level::Warn },
                if xwayland {
                    "GNOME has no layer-shell: desktop mode uses an XWayland window (recommended backend: x11)"
                        .to_owned()
                } else {
                    "GNOME without XWayland: desktop mode is unavailable; window and full-screen work".to_owned()
                },
                (!xwayland).then(|| "enable XWayland (it is on by default in GNOME)".to_owned()),
            );
        } else {
            report.add(S, Level::Info, "recommended backend: layer-shell (KDE, sway, Hyprland...)", None);
        }
    } else if env("DISPLAY").is_some() {
        let compositing = command_output("xprop", &["-root", "_NET_SUPPORTING_WM_CHECK"]).is_some();
        report.add(S, Level::Info, "recommended backend: x11", None);
        if !compositing {
            report.add(
                S,
                Level::Warn,
                "could not query the window manager; transparency needs a compositing window manager",
                Some("use a compositing WM (KWin, Mutter, picom with openbox/i3...)".into()),
            );
        }
    }
}

fn graphics(report: &mut Report) {
    const S: &str = "Graphics";
    // TODO(render): probe the GL renderer/version with a headless context from
    // `sonolux_render` once available; glxinfo/eglinfo are optional tools.
    match command_output("glxinfo", &["-B"]) {
        Some(text) => {
            let field = |k: &str| {
                text.lines()
                    .find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().to_owned()))
                    .unwrap_or_default()
            };
            let renderer = field("OpenGL renderer string:");
            let version = field("OpenGL core profile version string:");
            let software = renderer.contains("llvmpipe") || renderer.contains("softpipe");
            report.add(
                S,
                if software { Level::Warn } else { Level::Ok },
                format!("OpenGL {version} on {renderer}"),
                software.then(|| {
                    "software rendering is slow: lower render.fps / render.render_scale or install GPU drivers".into()
                }),
            );
        }
        None => report.add(S, Level::Info, "GL details not checked (install mesa-utils for glxinfo)", None),
    }
}

fn audio(report: &mut Report, daemon_audio: Option<(String, String, AudioState)>) {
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
    // TODO(audio): ask `sonolux_audio` which backends are reachable once available.
    match command_output("pactl", &["info"]) {
        Some(info) => {
            let server = info
                .lines()
                .find_map(|l| l.strip_prefix("Server Name:"))
                .map(str::trim)
                .unwrap_or("unknown")
                .to_owned();
            let sink = command_output("pactl", &["get-default-sink"]).unwrap_or_default();
            report.add(S, Level::Ok, format!("sound server reachable: {server}"), None);
            if sink.is_empty() {
                report.add(
                    S,
                    Level::Warn,
                    "no default output device",
                    Some("select an output in your sound settings".into()),
                );
            } else {
                report.add(S, Level::Ok, format!("monitor source: {sink}.monitor"), None);
            }
        }
        None => {
            let pipewire =
                env("XDG_RUNTIME_DIR").is_some_and(|d| std::path::Path::new(&d).join("pipewire-0").exists());
            let pulse = env("XDG_RUNTIME_DIR")
                .is_some_and(|d| std::path::Path::new(&d).join("pulse/native").exists());
            match (pipewire, pulse) {
                (true, _) => report.add(S, Level::Ok, "PipeWire socket found", None),
                (false, true) => report.add(S, Level::Ok, "PulseAudio socket found", None),
                _ => report.add(
                    S,
                    Level::Warn,
                    "no PipeWire or PulseAudio server found",
                    Some(
                        "start your sound server, or use `audio.backend = \"fifo\"` (MPD) or \"synthetic\" to test"
                            .into(),
                    ),
                ),
            }
        }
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
    audio(&mut report, daemon_audio);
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
