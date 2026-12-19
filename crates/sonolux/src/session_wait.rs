//! `sonolux daemon --wait-for-display`: start once the desktop session has
//! told the systemd user manager which display it runs on.
//!
//! The systemd unit is started by `graphical-session.target`. A desktop
//! should publish its display (`WAYLAND_DISPLAY`, `DISPLAY`) to the user
//! manager before that target is reached, but the target can be reached
//! earlier: another user unit that wants it and starts at login, before the
//! compositor, is enough. A start condition (`ConditionEnvironment=`) is
//! checked only then, so the unit used to be skipped for the whole session.
//! Now the daemon starts and waits.
//!
//! systemd announces no change of its environment, so the daemon re-reads it
//! (the `Environment` property of `org.freedesktop.systemd1.Manager`)
//! whenever a job finishes (`JobRemoved`, after `Subscribe`): a desktop that
//! is starting up finishes many jobs (compositor, shell, session target)
//! right after publishing its display. Nothing runs between those signals.
//! Once a display is known the daemon executes itself again with the
//! variables it was missing, so it starts exactly as if systemd had started
//! it then; the process id, which systemd watches, stays the same.
//!
//! While it waits, `systemctl --user status sonolux` shows why (the unit sets
//! `NotifyAccess=main`; see [`notify_status`]).

use std::collections::HashSet;
use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::process::Command;

use anyhow::{Context, Result};

/// The unit's status line while the daemon waits; `sonolux start` and
/// `sonolux doctor` recognise it.
pub const WAITING_STATUS: &str =
    "Waiting for the desktop session to publish its display (WAYLAND_DISPLAY or DISPLAY)";

/// The variables that say which display to use.
const DISPLAY_VARS: [&str; 2] = ["WAYLAND_DISPLAY", "DISPLAY"];
/// Variables that describe the session the display belongs to: taken from
/// the manager even when already set, since a value from before the
/// session published its display may be stale (a text login's
/// `XDG_SESSION_TYPE=tty`, say).
const SESSION_VARS: [&str; 9] = [
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "XAUTHORITY",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_TYPE",
    "DESKTOP_SESSION",
    "KDE_FULL_SESSION",
    "KDE_SESSION_VERSION",
];
/// At most this many entries are read from the manager's environment.
const MAX_ENTRIES: usize = 4096;
/// Entries longer than this (bytes) are ignored.
const MAX_ENTRY_LEN: usize = 64 * 1024;

/// True when `get` (an environment lookup) names a display.
pub fn has_display(get: impl Fn(&str) -> Option<OsString>) -> bool {
    DISPLAY_VARS.iter().any(|k| get(k).is_some_and(|v| !v.is_empty()))
}

/// The `KEY=value` entries of a manager environment, as pairs. Entries that
/// are not of that form, with an empty or odd key, or over-long ones are
/// skipped; at most [`MAX_ENTRIES`] are read.
pub fn parse_environment(entries: &[String]) -> Vec<(String, String)> {
    entries
        .iter()
        .take(MAX_ENTRIES)
        .filter(|e| e.len() <= MAX_ENTRY_LEN)
        .filter_map(|e| e.split_once('='))
        .filter(|(k, _)| {
            !k.is_empty()
                && !k.starts_with(|c: char| c.is_ascii_digit())
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

/// The variables of `manager` to give the daemon when it starts again: all
/// that `current` lacks (what systemd would add for a service started now),
/// and the ones describing the session ([`SESSION_VARS`]) that differ. Other
/// variables already set, such as a unit's own `Environment=` lines, stay.
pub fn missing_from(current: &[(OsString, OsString)], manager: &[(String, String)]) -> Vec<(String, String)> {
    let have: HashSet<&OsString> = current.iter().map(|(k, _)| k).collect();
    manager
        .iter()
        .filter(|(k, v)| {
            let key = OsString::from(k);
            if !have.contains(&key) {
                return true;
            }
            SESSION_VARS.contains(&k.as_str())
                && current.iter().any(|(ck, cv)| *ck == key && *cv != OsString::from(v))
        })
        .cloned()
        .collect()
}

/// Tell systemd the unit's status line, when it listens (`NOTIFY_SOCKET`);
/// an empty `status` clears it. Failures are ignored: it is only a hint.
pub fn notify_status(status: &str) {
    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else { return };
    let Ok(socket) = std::os::unix::net::UnixDatagram::unbound() else { return };
    let message = format!("STATUS={status}");
    let bytes = path.as_bytes();
    let _ = if let Some(name) = bytes.strip_prefix(b"@") {
        // An abstract socket (systemd's user manager uses a path, but the
        // protocol allows both).
        use std::os::linux::net::SocketAddrExt;
        std::os::unix::net::SocketAddr::from_abstract_name(name)
            .and_then(|addr| socket.send_to_addr(message.as_bytes(), &addr))
    } else {
        socket.send_to(message.as_bytes(), &path)
    };
}

/// Return at once when a display is known. Otherwise wait until the systemd
/// user manager knows one, then execute this program again with the same
/// arguments and the variables it was missing (does not return then).
pub fn wait_then_reexec() -> Result<()> {
    if has_display(|k| std::env::var_os(k)) {
        notify_status("");
        return Ok(());
    }
    tracing::info!("no display yet: waiting until the desktop session tells systemd which one to use");
    notify_status(WAITING_STATUS);
    let found = wait_for_manager_display()?;
    let current: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let added = missing_from(&current, &found);
    let names: Vec<&str> =
        added.iter().map(|(k, _)| k.as_str()).filter(|k| DISPLAY_VARS.contains(k)).collect();
    tracing::info!("the session published its display ({}): starting", names.join(", "));
    let mut args = std::env::args_os();
    let program = args.next().filter(|p| std::path::Path::new(p).is_absolute());
    let program = match program {
        Some(p) => p,
        None => std::env::current_exe().context("cannot find the sonolux binary to start again")?.into(),
    };
    let err = Command::new(&program).args(args).envs(added).exec();
    Err(err).with_context(|| format!("cannot start {} again", program.to_string_lossy()))
}

const SYSTEMD: &str = "org.freedesktop.systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// Block until the systemd user manager's environment names a display, and
/// return that environment. Fails when the manager goes away (systemd's
/// restart logic takes over then); follows it when it re-executes (a new
/// owner of its bus name drops our subscription).
fn wait_for_manager_display() -> Result<Vec<(String, String)>> {
    use zbus::message::Type;
    let bus = zbus::blocking::Connection::session()
        .context("cannot reach the session bus to ask systemd for the display")?;
    // Every message this connection receives: the two rules below decide
    // which signals come. Made first, so none is missed.
    let mut messages = zbus::blocking::MessageIterator::from(&bus);
    let follow = || -> zbus::Result<()> {
        let dbus = zbus::blocking::fdo::DBusProxy::new(&bus)?;
        let jobs = zbus::MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(SYSTEMD)?
            .interface(MANAGER)?
            .member("JobRemoved")?
            .build();
        let owner = zbus::MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .arg(0, SYSTEMD)?
            .build();
        dbus.add_match_rule(jobs)?;
        Ok(dbus.add_match_rule(owner)?)
    };
    follow().context("cannot follow the systemd user manager")?;
    // No property cache: systemd does not announce changes of Environment.
    let manager = zbus::blocking::proxy::Builder::<zbus::blocking::Proxy<'_>>::new(&bus)
        .destination(SYSTEMD)?
        .path("/org/freedesktop/systemd1")?
        .interface(MANAGER)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .context("cannot reach the systemd user manager")?;
    let subscribe = || -> Result<()> {
        let _: () = manager.call("Subscribe", &()).context("cannot follow the systemd user manager")?;
        Ok(())
    };
    subscribe()?;
    loop {
        let entries: Vec<String> = manager
            .get_property("Environment")
            .context("cannot read the systemd user manager's environment")?;
        let env = parse_environment(&entries);
        if has_display(|k| env.iter().find(|(name, _)| name == k).map(|(_, v)| OsString::from(v))) {
            let _: Result<(), _> = manager.call("Unsubscribe", &());
            return Ok(env);
        }
        // Sleep until a job finishes or the manager changes hands.
        loop {
            let Some(message) = messages.next() else {
                anyhow::bail!("lost the session bus while waiting for the display");
            };
            let message = message.context("lost the session bus while waiting for the display")?;
            let header = message.header();
            if header.message_type() != Type::Signal {
                continue;
            }
            match header.member().map(|m| m.as_str()) {
                Some("JobRemoved") => break,
                Some("NameOwnerChanged") => {
                    let Ok((name, _old, new)) = message.body().deserialize::<(String, String, String)>()
                    else {
                        continue;
                    };
                    if name != SYSTEMD {
                        continue;
                    }
                    if new.is_empty() {
                        anyhow::bail!("the systemd user manager went away while waiting for the display");
                    }
                    // Re-executed: subscribe again, and look again.
                    subscribe()?;
                    break;
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    }

    #[test]
    fn a_display_is_known_only_with_a_non_empty_variable() {
        assert!(has_display(lookup(&[("WAYLAND_DISPLAY", "wayland-9")])));
        assert!(has_display(lookup(&[("DISPLAY", ":0")])));
        assert!(!has_display(lookup(&[("WAYLAND_DISPLAY", ""), ("DISPLAY", "")])));
        assert!(!has_display(lookup(&[("XDG_SESSION_TYPE", "wayland")])));
    }

    #[test]
    fn the_manager_environment_is_parsed_defensively() {
        let entries: Vec<String> = [
            "WAYLAND_DISPLAY=wayland-9",
            "EMPTY=",
            "WITH_EQUALS=a=b",
            "no_equals_sign",
            "=no-key",
            "9STARTS_WITH_DIGIT=x",
            "BAD-KEY=x",
            "SP ACE=x",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let env = parse_environment(&entries);
        let keys: Vec<&str> = env.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["WAYLAND_DISPLAY", "EMPTY", "WITH_EQUALS"]);
        assert_eq!(env[2].1, "a=b");
        // Hostile sizes: very many entries, a huge one.
        let many: Vec<String> = (0..MAX_ENTRIES + 500).map(|i| format!("K{i}=v")).collect();
        assert_eq!(parse_environment(&many).len(), MAX_ENTRIES);
        let huge = vec![format!("BIG={}", "x".repeat(MAX_ENTRY_LEN)), "OK=1".to_owned()];
        assert_eq!(parse_environment(&huge), vec![("OK".to_owned(), "1".to_owned())]);
    }

    #[test]
    fn only_missing_variables_are_added_as_systemd_would() {
        let current: Vec<(OsString, OsString)> =
            [("PATH", "/bin"), ("SONOLUX_LOG", "debug"), ("XDG_SESSION_TYPE", "tty")]
                .iter()
                .map(|(k, v)| (OsString::from(k), OsString::from(v)))
                .collect();
        let manager: Vec<(String, String)> = [
            ("PATH", "/usr/bin"),
            ("SONOLUX_LOG", "info"),
            ("WAYLAND_DISPLAY", "wayland-9"),
            ("XDG_CURRENT_DESKTOP", "KDE"),
            ("XDG_SESSION_TYPE", "wayland"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
        let added = missing_from(&current, &manager);
        // PATH and SONOLUX_LOG are kept (a unit's own settings win); the
        // stale session type is replaced.
        assert_eq!(
            added,
            vec![
                ("WAYLAND_DISPLAY".into(), "wayland-9".into()),
                ("XDG_CURRENT_DESKTOP".into(), "KDE".into()),
                ("XDG_SESSION_TYPE".into(), "wayland".into()),
            ]
        );
    }
}
