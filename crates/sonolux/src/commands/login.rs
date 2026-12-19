//! What the systemd unit did at login, for `sonolux doctor`, `sonolux service
//! status` and the "not running" message: is the installed unit current,
//! did this login skip it, is the daemon waiting for the session's display
//! (see `session_wait.rs`).

use std::path::Path;
use std::process::{Command, Stdio};

use super::service::render_unit;
use crate::session_wait::WAITING_STATUS;

/// The unit's state as the user manager reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitState {
    /// `ActiveState` (`active`, `inactive`, `failed`...).
    pub active: String,
    /// `UnitFileState` (`enabled`, `disabled`...).
    pub file_state: String,
    /// `StatusText`: the daemon's own status line.
    pub status_text: String,
    /// `ConditionResult`: `no` when a start condition skipped it.
    pub condition_ok: bool,
}

impl UnitState {
    /// Parse `systemctl show` output (`Key=value` lines).
    pub fn parse(show: &str) -> Self {
        let mut st = Self { condition_ok: true, ..Self::default() };
        for line in show.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "ActiveState" => st.active = v.to_owned(),
                "UnitFileState" => st.file_state = v.to_owned(),
                "StatusText" => st.status_text = v.to_owned(),
                "ConditionResult" => st.condition_ok = v != "no",
                _ => {}
            }
        }
        st
    }

    /// The daemon runs but waits for the session's display.
    pub fn waiting(&self) -> bool {
        self.active == "active" && self.status_text == WAITING_STATUS
    }

    /// Enabled, but this login skipped it: an older unit's start condition
    /// found no display.
    pub fn skipped(&self) -> bool {
        !self.condition_ok && self.active != "active" && self.file_state == "enabled"
    }
}

/// Ask the user manager about `sonolux.service` (`None` without one).
pub fn unit_state() -> Option<UnitState> {
    let out = Command::new("systemctl")
        .args(["--user", "show", "sonolux.service"])
        .args(["-p", "ActiveState", "-p", "UnitFileState", "-p", "StatusText", "-p", "ConditionResult"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(UnitState::parse(&String::from_utf8_lossy(&out.stdout)))
}

/// The binary an installed unit runs (its `ExecStart=`, unquoted as
/// `service::systemd_quote` quotes it).
pub fn exec_binary(unit: &str) -> Option<String> {
    let value = unit.lines().map(str::trim_start).find_map(|l| l.strip_prefix("ExecStart="))?;
    let raw = if let Some(rest) = value.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        loop {
            match chars.next()? {
                '\\' => out.push(chars.next()?),
                '"' => break,
                c => out.push(c),
            }
        }
        out
    } else {
        value.split_whitespace().next()?.to_owned()
    };
    Some(raw.replace("%%", "%").replace("$$", "$"))
}

/// Whether the installed unit text is what this Sonolux writes for the
/// binary it names (`None` when it names none: not ours to judge).
pub fn unit_is_current(unit: &str) -> Option<bool> {
    let binary = exec_binary(unit)?;
    Some(render_unit(Path::new(&binary)) == unit)
}

/// The installed unit file, current or not (`None` when there is none).
pub fn installed_unit_is_current() -> Option<bool> {
    let text = std::fs::read_to_string(sonolux_core::paths::systemd_user_unit()).ok()?;
    unit_is_current(&text)
}

/// Why the daemon is not answering although the login service is set up, in
/// a sentence for the "not running" message.
pub fn not_running_hint() -> Option<String> {
    if !sonolux_core::paths::systemd_user_unit().exists() {
        return None;
    }
    let st = unit_state()?;
    if st.waiting() {
        Some(
            "Sonolux's login service is running but waiting for your desktop session to tell systemd \
             its display; it starts by itself when that happens (`sonolux doctor` explains more)."
                .to_owned(),
        )
    } else if st.skipped() {
        Some(
            "Sonolux's login service was skipped at this login because systemd did not know your display \
             yet. Run `sonolux service install` (the updated service waits for it) and \
             `systemctl --user start sonolux`."
                .to_owned(),
        )
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_state_is_read_from_systemctl_show() {
        let st = UnitState::parse(&format!(
            "ActiveState=active\nUnitFileState=enabled\nStatusText={WAITING_STATUS}\nConditionResult=yes\n"
        ));
        assert!(st.waiting() && !st.skipped());
        let st = UnitState::parse(
            "ActiveState=inactive\nUnitFileState=enabled\nStatusText=\nConditionResult=no\n",
        );
        assert!(st.skipped() && !st.waiting());
        // Disabled on purpose, or running normally: neither.
        let st = UnitState::parse("ActiveState=inactive\nUnitFileState=disabled\nConditionResult=no\n");
        assert!(!st.skipped());
        let st =
            UnitState::parse("ActiveState=active\nUnitFileState=enabled\nStatusText=\nConditionResult=yes\n");
        assert!(!st.skipped() && !st.waiting());
        // Garbage in: a neutral state.
        let st = UnitState::parse("no equals\n=\nStatusText=a=b\n");
        assert_eq!(st.status_text, "a=b");
        assert!(!st.waiting() && !st.skipped());
    }

    #[test]
    fn the_binary_is_read_back_from_any_path_the_unit_can_name() {
        for path in ["/usr/bin/sonolux", "/opt/my apps/sonolux", "/home/x/50%/s$x/\"q\"/b\\s/sonolux"] {
            let unit = render_unit(Path::new(path));
            assert_eq!(exec_binary(&unit).as_deref(), Some(path), "{unit}");
            assert_eq!(unit_is_current(&unit), Some(true));
        }
        assert_eq!(exec_binary("[Service]\nType=simple\n"), None);
        assert_eq!(exec_binary("ExecStart=\"/unterminated"), None);
    }

    #[test]
    fn an_older_unit_is_not_current() {
        let current = render_unit(Path::new("/usr/bin/sonolux"));
        // Before --wait-for-display: a start condition, a plain `daemon`.
        let old = current
            .replace("ExecStart=/usr/bin/sonolux daemon --wait-for-display\n", "ExecStart=/usr/bin/sonolux daemon\n")
            .replace("NotifyAccess=main\n", "")
            .replace(
                "PartOf=graphical-session.target\n",
                "PartOf=graphical-session.target\nConditionEnvironment=|WAYLAND_DISPLAY\nConditionEnvironment=|DISPLAY\n",
            );
        assert_ne!(old, current);
        assert_eq!(unit_is_current(&old), Some(false));
        // A hand-written unit that names no binary is not judged.
        assert_eq!(unit_is_current("[Unit]\nDescription=mine\n"), None);
    }
}
