//! `sonolux service install|uninstall|enable|disable|status`.
//!
//! Prefers a systemd **user** unit (bound to `graphical-session.target`) and
//! falls back to an XDG autostart entry where systemd user sessions are not
//! available (or with `--autostart`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use sonolux_core::ipc::{Client, Request, Response};

use super::{pretty_path, socket_path};
use crate::cli::{GlobalArgs, ServiceAction, ServiceOpts};

/// systemd unit template (`@SONOLUX_BIN@` is replaced).
pub const UNIT_TEMPLATE: &str = include_str!("../../../../data/systemd/sonolux.service");
/// XDG autostart template (`@SONOLUX_BIN@` is replaced).
pub const AUTOSTART_TEMPLATE: &str = include_str!("../../../../data/autostart/sonolux-daemon.desktop");
const UNIT_NAME: &str = "sonolux.service";
const PLACEHOLDER: &str = "@SONOLUX_BIN@";

/// Quote a path for a systemd `ExecStart=` line.
pub fn systemd_quote(path: &str) -> String {
    // `%` starts a specifier and `$` an environment variable in ExecStart.
    let escaped = path.replace('%', "%%").replace('$', "$$");
    if escaped.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '\\') {
        format!("\"{}\"", escaped.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        escaped
    }
}

/// Quote a path for a desktop entry `Exec=` key.
pub fn desktop_exec_quote(path: &str) -> String {
    let escaped = path.replace('%', "%%");
    let reserved = |c: char| c.is_whitespace() || "\"'\\><~|&;$*?#()`".contains(c);
    if escaped.chars().any(reserved) {
        let inner: String = escaped
            .chars()
            .flat_map(|c| if matches!(c, '"' | '`' | '$' | '\\') { vec!['\\', c] } else { vec![c] })
            .collect();
        // Desktop files also unescape backslashes once at the string level.
        format!("\"{}\"", inner.replace('\\', "\\\\"))
    } else {
        escaped
    }
}

/// Replace the placeholder with `value` on directive lines only: comments
/// (`#`, `;`) are copied unchanged, so prose about the placeholder stays
/// readable and a path is never written into it.
fn fill_placeholder(template: &str, value: &str) -> String {
    template
        .split_inclusive('\n')
        .map(|line| {
            let comment = line.trim_start().starts_with(['#', ';']);
            if comment {
                line.to_owned()
            } else {
                line.replace(PLACEHOLDER, value)
            }
        })
        .collect()
}

/// The unit file for `binary`.
pub fn render_unit(binary: &Path) -> String {
    fill_placeholder(UNIT_TEMPLATE, &systemd_quote(&binary.display().to_string()))
}

/// The autostart entry for `binary`.
pub fn render_autostart(binary: &Path) -> String {
    fill_placeholder(AUTOSTART_TEMPLATE, &desktop_exec_quote(&binary.display().to_string()))
}

fn binary_path() -> Result<PathBuf> {
    let exe = std::env::current_exe().context("cannot find the sonolux binary")?;
    Ok(exe.canonicalize().unwrap_or(exe))
}

fn systemctl(args: &[&str]) -> Result<std::process::Output> {
    Command::new("systemctl")
        .arg("--user")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("cannot run systemctl --user {}", args.join(" ")))
}

fn systemctl_ok(args: &[&str]) -> Result<()> {
    let out = systemctl(args)?;
    if out.status.success() {
        Ok(())
    } else {
        Err(anyhow!(
            "systemctl --user {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn systemctl_query(args: &[&str]) -> String {
    systemctl(args).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default()
}

/// Start the enabled `sonolux.service` now (the wallpaper starting Sonolux
/// early in a session). `false` when there is no such service, or it did
/// not start.
pub fn start_enabled_service() -> bool {
    systemd_available()
        && systemctl_query(&["is-enabled", "sonolux.service"]) == "enabled"
        && systemctl_ok(&["start", "sonolux.service"]).is_ok()
}

/// True when a systemd user manager is reachable.
pub fn systemd_available() -> bool {
    Command::new("systemctl")
        .args(["--user", "show-environment"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Backend {
    Systemd,
    Autostart,
}

fn backend(opts: &ServiceOpts) -> Backend {
    if opts.autostart || !systemd_available() {
        Backend::Autostart
    } else {
        Backend::Systemd
    }
}

/// Write `content` to `path` unless identical; returns whether it changed.
fn write_if_changed(path: &Path, content: &str) -> Result<bool> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == content) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("cannot create {}", parent.display()))?;
    }
    std::fs::write(path, content).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(true)
}

fn remove_if_exists(path: &Path) -> Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("cannot remove {}", path.display())),
    }
}

fn warn_dev_build(binary: &Path) {
    let s = binary.display().to_string();
    if s.contains("/target/debug/") || s.contains("/target/release/") {
        eprintln!(
            "\u{26a0} {} is a development build; the service stops working if it is rebuilt or removed.",
            pretty_path(binary)
        );
    }
}

fn daemon_pid(global: &GlobalArgs) -> Option<u32> {
    let mut client = Client::connect(&socket_path(global)).ok()?;
    match client.request(Request::Status).ok()? {
        Response::Status(st) => Some(st.pid),
        _ => None,
    }
}

fn wait_for_daemon(global: &GlobalArgs, timeout: Duration) -> Option<u32> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(pid) = daemon_pid(global) {
            return Some(pid);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Warn when the systemd user manager lacks the display variables the daemon needs.
fn check_session_environment() {
    let env = systemctl_query(&["show-environment"]);
    let has = |k: &str| env.lines().any(|l| l.starts_with(&format!("{k}=")));
    if !has("WAYLAND_DISPLAY") && !has("DISPLAY") {
        eprintln!(
            "\u{26a0} The systemd user manager does not know your display (no WAYLAND_DISPLAY or DISPLAY).\n  \
             Sonolux waits until it does. Most desktops tell it at login; otherwise run:\n  \
             systemctl --user import-environment WAYLAND_DISPLAY DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE"
        );
    }
}

fn install(backend: Backend, quiet: bool) -> Result<PathBuf> {
    let binary = binary_path()?;
    warn_dev_build(&binary);
    let (path, content) = match backend {
        Backend::Systemd => (sonolux_core::paths::systemd_user_unit(), render_unit(&binary)),
        Backend::Autostart => (sonolux_core::paths::autostart_entry(), render_autostart(&binary)),
    };
    let changed = write_if_changed(&path, &content)?;
    // Only one way of starting at login: with both, two daemons would race at
    // every login (the loser exits with "already running").
    match backend {
        Backend::Systemd => {
            let other = sonolux_core::paths::autostart_entry();
            if remove_if_exists(&other)? && !quiet {
                println!("Removed {} (the systemd unit replaces it)", pretty_path(&other));
            }
        }
        Backend::Autostart => {
            let other = sonolux_core::paths::systemd_user_unit();
            if other.exists() {
                if systemd_available() {
                    let _ = systemctl(&["disable", UNIT_NAME]);
                }
                if remove_if_exists(&other)? && !quiet {
                    println!("Removed {} (the autostart entry replaces it)", pretty_path(&other));
                }
            }
        }
    }
    if backend == Backend::Systemd {
        systemctl_ok(&["daemon-reload"])?;
    }
    if !quiet {
        println!("{} {}", if changed { "Installed" } else { "Up to date:" }, pretty_path(&path));
    }
    Ok(path)
}

/// Run a `service` action.
pub fn run(global: &GlobalArgs, action: &ServiceAction) -> Result<()> {
    let quiet = global.quiet;
    match action {
        ServiceAction::Install(opts) => install(backend(opts), quiet).map(|_| ()),
        ServiceAction::Enable { opts, no_start } => {
            let backend = backend(opts);
            install(backend, quiet)?;
            let running = daemon_pid(global);
            match backend {
                Backend::Systemd => {
                    check_session_environment();
                    if let (Some(pid), false) = (running, *no_start) {
                        if systemctl_query(&["is-active", UNIT_NAME]) != "active" {
                            bail!(
                                "a daemon is already running outside systemd (pid {pid}); \
                                 stop it with `sonolux quit` and run this again"
                            );
                        }
                    }
                    let mut args = vec!["enable", UNIT_NAME];
                    if !no_start {
                        args.insert(1, "--now");
                    }
                    systemctl_ok(&args)?;
                }
                Backend::Autostart => {
                    if !no_start && running.is_none() {
                        let status = Command::new(binary_path()?)
                            .args(["daemon", "--detach"])
                            .stdin(Stdio::null())
                            .status()
                            .context("cannot start the daemon")?;
                        if !status.success() {
                            bail!("the daemon did not start ({status}); see `sonolux doctor`");
                        }
                    }
                }
            }
            if !quiet {
                if *no_start {
                    println!("Sonolux will start at your next login.");
                } else if let Some(pid) = wait_for_daemon(global, Duration::from_secs(5)) {
                    println!("Sonolux is running (pid {pid}) and will start at every login.");
                } else if super::login::unit_state().is_some_and(|st| st.waiting()) {
                    println!(
                        "Enabled. Sonolux is waiting for your desktop session to tell systemd its display, \
                         and starts as soon as it does."
                    );
                } else {
                    println!(
                        "Enabled, but the daemon is not answering yet. Check `sonolux service status` \
                         and `journalctl --user -u sonolux`."
                    );
                }
            }
            Ok(())
        }
        ServiceAction::Disable(opts) => {
            match backend(opts) {
                Backend::Systemd => systemctl_ok(&["disable", "--now", UNIT_NAME])?,
                Backend::Autostart => {
                    remove_if_exists(&sonolux_core::paths::autostart_entry())?;
                    if let Ok(mut c) = Client::connect(&socket_path(global)) {
                        let _ = c.request(Request::Quit);
                    }
                }
            }
            if !quiet {
                println!("Sonolux will no longer start at login.");
            }
            Ok(())
        }
        ServiceAction::Uninstall(_) => {
            let unit = sonolux_core::paths::systemd_user_unit();
            if unit.exists() && systemd_available() {
                let _ = systemctl(&["disable", "--now", UNIT_NAME]);
            }
            let removed_unit = remove_if_exists(&unit)?;
            if removed_unit && systemd_available() {
                let _ = systemctl(&["daemon-reload"]);
            }
            let removed_autostart = remove_if_exists(&sonolux_core::paths::autostart_entry())?;
            if !quiet {
                match (removed_unit, removed_autostart) {
                    (false, false) => println!("Nothing to remove."),
                    _ => {
                        for (removed, path) in [
                            (removed_unit, unit),
                            (removed_autostart, sonolux_core::paths::autostart_entry()),
                        ] {
                            if removed {
                                println!("Removed {}", pretty_path(&path));
                            }
                        }
                    }
                }
            }
            Ok(())
        }
        ServiceAction::Status(_) => status(global),
    }
}

/// Service state for `sonolux service status --json`.
#[derive(Debug, Serialize)]
pub struct ServiceStatus {
    /// systemd user manager reachable.
    pub systemd_available: bool,
    /// Unit file path.
    pub unit_path: PathBuf,
    /// Unit file exists.
    pub unit_installed: bool,
    /// The installed unit is what this Sonolux writes (`None`: no unit, or
    /// not one Sonolux wrote).
    pub unit_current: Option<bool>,
    /// The daemon started by the unit waits for the session's display.
    pub unit_waiting: bool,
    /// The unit was skipped at this login (an older unit found no display).
    pub unit_skipped: bool,
    /// `systemctl --user is-enabled`.
    pub unit_enabled: String,
    /// `systemctl --user is-active`.
    pub unit_active: String,
    /// Autostart entry path.
    pub autostart_path: PathBuf,
    /// Autostart entry exists.
    pub autostart_installed: bool,
    /// Pid of the daemon answering on the socket.
    pub daemon_pid: Option<u32>,
    /// Socket path.
    pub socket: PathBuf,
}

/// Collect the service state.
pub fn collect_status(global: &GlobalArgs) -> ServiceStatus {
    let systemd = systemd_available();
    let unit_path = sonolux_core::paths::systemd_user_unit();
    let autostart_path = sonolux_core::paths::autostart_entry();
    let query = |verb: &str| if systemd { systemctl_query(&[verb, UNIT_NAME]) } else { String::new() };
    let state = if systemd { super::login::unit_state() } else { None };
    ServiceStatus {
        systemd_available: systemd,
        unit_installed: unit_path.exists(),
        unit_current: super::login::installed_unit_is_current(),
        unit_waiting: state.as_ref().is_some_and(super::login::UnitState::waiting),
        unit_skipped: state.as_ref().is_some_and(super::login::UnitState::skipped),
        unit_enabled: query("is-enabled"),
        unit_active: query("is-active"),
        unit_path,
        autostart_installed: autostart_path.exists(),
        autostart_path,
        daemon_pid: daemon_pid(global),
        socket: socket_path(global),
    }
}

/// Whether the user's systemd manager currently runs the Sonolux service.
pub fn runs_under_systemd() -> bool {
    systemd_available()
        && sonolux_core::paths::systemd_user_unit().exists()
        && systemctl_query(&["is-active", UNIT_NAME]) == "active"
}

/// The command that restarts the daemon: through systemd when the service is
/// what runs it, otherwise stop it and start it again by hand.
pub fn restart_command(under_systemd: bool) -> &'static str {
    if under_systemd {
        "systemctl --user restart sonolux"
    } else {
        "sonolux quit && sonolux daemon --detach"
    }
}

fn status(global: &GlobalArgs) -> Result<()> {
    let st = collect_status(global);
    if global.json {
        println!("{}", serde_json::to_string_pretty(&st)?);
        return Ok(());
    }
    let mark = |ok: bool| if ok { "\u{2713}" } else { "\u{b7}" };
    if st.systemd_available {
        println!(
            "{} systemd unit  {} ({})",
            mark(st.unit_installed),
            pretty_path(&st.unit_path),
            if st.unit_installed { "installed" } else { "not installed" }
        );
        if st.unit_installed {
            println!("  enabled: {}  active: {}", st.unit_enabled, st.unit_active);
            if st.unit_current == Some(false) {
                println!("  \u{26a0} from an older Sonolux: `sonolux service install` updates it");
            }
            if st.unit_waiting {
                println!("  waiting for your desktop session to tell systemd its display");
            }
            if st.unit_skipped {
                println!("  \u{26a0} skipped at this login: systemd did not know your display yet");
            }
        }
    } else {
        println!("\u{b7} systemd user session not available (autostart entries are used instead)");
    }
    println!(
        "{} autostart     {} ({})",
        mark(st.autostart_installed),
        pretty_path(&st.autostart_path),
        if st.autostart_installed { "installed" } else { "not installed" }
    );
    match st.daemon_pid {
        Some(pid) => println!("\u{2713} daemon        running, pid {pid}"),
        None => println!("\u{b7} daemon        not running (start it with `sonolux service enable`)"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn restart_hint_matches_the_setup() {
        assert_eq!(restart_command(true), "systemctl --user restart sonolux");
        assert!(restart_command(false).starts_with("sonolux quit && sonolux daemon"));
    }
    use super::*;

    #[test]
    fn unit_has_the_binary_and_session_binding() {
        let unit = render_unit(Path::new("/usr/bin/sonolux"));
        assert!(unit.contains("ExecStart=/usr/bin/sonolux daemon"));
        assert!(unit.contains("ExecReload=/usr/bin/sonolux reload"));
        assert!(unit.contains("After=graphical-session.target"));
        assert!(unit.contains("PartOf=graphical-session.target"));
        assert!(unit.contains("WantedBy=graphical-session.target"));
        assert!(unit.contains("Restart=on-failure"));
        assert!(!unit.contains(PLACEHOLDER));
        // Comments are copied as written, never filled with the path.
        for line in unit.lines().filter(|l| l.starts_with('#')) {
            assert!(!line.contains("/usr/bin/sonolux"), "{line}");
        }
    }

    #[test]
    fn unit_does_not_restart_forever() {
        let unit = render_unit(Path::new("/usr/bin/sonolux"));
        // No display in the user manager: the unit is skipped, not failed.
        // No start condition: checked once, it skipped Sonolux for a whole
        // session when the session target came before the display. The
        // daemon waits for the display instead, and says so.
        assert!(!unit.contains("ConditionEnvironment="), "{unit}");
        assert!(unit.contains("daemon --wait-for-display\n"), "{unit}");
        assert!(unit.contains("NotifyAccess=main\n"), "{unit}");
        // A crash loop trips the start limit: 5 starts take at least
        // 4 x RestartSec, which must fit in the interval.
        let value = |key: &str| -> u32 {
            unit.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().parse().ok()).unwrap()
        };
        let (interval, burst, restart) =
            (value("StartLimitIntervalSec="), value("StartLimitBurst="), value("RestartSec="));
        assert!((burst - 1) * restart < interval, "{burst} starts every {restart} s within {interval} s");
        assert!(unit.contains("RestartPreventExitStatus=4 5\n"), "already running / bad config");
    }

    #[test]
    fn templates_with_unusual_paths() {
        let unit = render_unit(Path::new("/opt/my apps/sonolux"));
        assert!(unit.contains("ExecStart=\"/opt/my apps/sonolux\" daemon"), "{unit}");
        assert!(unit.contains("ExecReload=\"/opt/my apps/sonolux\" reload"));
        let entry = render_autostart(Path::new("/opt/my apps/sonolux"));
        assert!(entry.contains("Exec=\"/opt/my apps/sonolux\" daemon"), "{entry}");
        assert!(entry.contains("# `sonolux service install --autostart` fills in"), "{entry}");
        let entry = render_autostart(Path::new("/opt/50%/sonolux"));
        assert!(entry.contains("Exec=/opt/50%%/sonolux daemon"), "{entry}");
    }

    #[test]
    fn paths_with_spaces_are_quoted() {
        assert_eq!(systemd_quote("/opt/my apps/sonolux"), "\"/opt/my apps/sonolux\"");
        assert_eq!(systemd_quote("/opt/100%/sonolux"), "/opt/100%%/sonolux");
        assert_eq!(desktop_exec_quote("/usr/bin/sonolux"), "/usr/bin/sonolux");
        assert_eq!(desktop_exec_quote("/opt/my apps/sonolux"), "\"/opt/my apps/sonolux\"");
        let entry = render_autostart(Path::new("/home/u/.cargo/bin/sonolux"));
        assert!(entry.contains("Exec=/home/u/.cargo/bin/sonolux daemon"));
        assert!(entry.starts_with("[Desktop Entry]"));
    }

    #[test]
    fn write_if_changed_is_idempotent() {
        let dir = std::env::temp_dir().join(format!("sonolux-svc-{}", std::process::id()));
        let path = dir.join("a/b.service");
        assert!(write_if_changed(&path, "x").unwrap());
        assert!(!write_if_changed(&path, "x").unwrap());
        assert!(write_if_changed(&path, "y").unwrap());
        assert!(remove_if_exists(&path).unwrap());
        assert!(!remove_if_exists(&path).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
