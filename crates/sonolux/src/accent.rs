//! The desktop's accent colour, for `palette = "accent"`.
//!
//! Sources, in order:
//! 1. the XDG Desktop Portal (`org.freedesktop.appearance` / `accent-color`,
//!    an `(ddd)` RGB triple in 0..1; KDE Plasma and GNOME 47+ implement it);
//! 2. KDE's `kdeglobals` (`[General] AccentColor=r,g,b`, else the colour
//!    scheme's selection colour);
//! 3. GNOME's `gsettings get org.gnome.desktop.interface accent-color`
//!    (a colour name, mapped to libadwaita's accent values).
//!
//! Reading involves D-Bus and subprocesses, so the app does it on a
//! background [`Watcher`] thread that also follows the portal's
//! `SettingChanged` signal.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use sonolux_core::palette::Rgb;
use zbus::zvariant::{OwnedValue, Value};

/// Where the accent colour came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// XDG Desktop Portal.
    Portal,
    /// KDE `kdeglobals`.
    Kde,
    /// GNOME `gsettings`.
    Gnome,
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Portal => "desktop portal",
            Self::Kde => "KDE settings",
            Self::Gnome => "GNOME settings",
        })
    }
}

const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "accent-color";
/// Longest wait for a synchronous [`read_with_timeout`] (D-Bus activation of a
/// missing portal can otherwise block for the bus's 25 s default).
const READ_TIMEOUT: Duration = Duration::from_secs(2);

/// libadwaita's accent colours, for GNOME's named `accent-color` setting.
const GNOME_ACCENTS: [(&str, &str); 9] = [
    ("blue", "#3584e4"),
    ("teal", "#2190a4"),
    ("green", "#3a944a"),
    ("yellow", "#c88800"),
    ("orange", "#ed5b00"),
    ("red", "#e62d42"),
    ("pink", "#d56199"),
    ("purple", "#9141ac"),
    ("slate", "#6f8396"),
];

/// An RGB triple in 0..1; the portal uses out-of-range values for "unset".
pub fn rgb_from_unit(r: f64, g: f64, b: f64) -> Option<Rgb> {
    let ok = |v: f64| v.is_finite() && (0.0..=1.0).contains(&v);
    (ok(r) && ok(g) && ok(b)).then_some(Rgb([r as f32, g as f32, b as f32]))
}

/// Parse the portal's value: `(ddd)`, possibly wrapped in variants (the
/// older `Read` method adds one).
pub fn rgb_from_variant(value: &Value<'_>) -> Option<Rgb> {
    match value {
        Value::Value(inner) => rgb_from_variant(inner),
        Value::Structure(s) => match s.fields() {
            [Value::F64(r), Value::F64(g), Value::F64(b)] => rgb_from_unit(*r, *g, *b),
            _ => None,
        },
        _ => None,
    }
}

/// Parse `kdeglobals`: `[General] AccentColor`, else `[Colors:Selection]
/// BackgroundNormal` (the colour scheme's highlight).
pub fn parse_kdeglobals(text: &str) -> Option<Rgb> {
    let mut section = "";
    let mut accent = None;
    let mut selection = None;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name;
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        match (section, key.trim()) {
            ("General", "AccentColor") => accent = parse_kde_color(value),
            ("Colors:Selection", "BackgroundNormal") => selection = parse_kde_color(value),
            _ => {}
        }
    }
    accent.or(selection)
}

/// `r,g,b` (0..255) or `#rrggbb`.
fn parse_kde_color(value: &str) -> Option<Rgb> {
    let value = value.trim();
    if value.starts_with('#') {
        return Rgb::from_hex(value);
    }
    let parts: Vec<u8> = value.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    match parts.as_slice() {
        [r, g, b] | [r, g, b, _] => Some(Rgb([r, g, b].map(|c| f32::from(*c) / 255.0))),
        _ => None,
    }
}

/// Parse `gsettings get org.gnome.desktop.interface accent-color` output (`'blue'`).
pub fn parse_gsettings(output: &str) -> Option<Rgb> {
    let name = output.trim().trim_matches('\'').trim_matches('"');
    GNOME_ACCENTS.iter().find(|(n, _)| *n == name).and_then(|(_, hex)| Rgb::from_hex(hex))
}

fn portal_proxy(conn: &zbus::blocking::Connection) -> zbus::Result<zbus::blocking::Proxy<'static>> {
    zbus::blocking::Proxy::new(conn, PORTAL_DEST, PORTAL_PATH, PORTAL_IFACE)
}

fn read_portal(conn: &zbus::blocking::Connection) -> Option<Rgb> {
    let proxy = portal_proxy(conn).ok()?;
    // `ReadOne` (portal v2) returns the value; `Read` (v1) wraps it once more.
    for method in ["ReadOne", "Read"] {
        match proxy.call_method(method, &(NAMESPACE, KEY)) {
            Ok(reply) => {
                let value: OwnedValue = reply.body().deserialize().ok()?;
                return rgb_from_variant(&value);
            }
            Err(e) => tracing::debug!("portal {method}: {e}"),
        }
    }
    None
}

fn read_kde() -> Option<Rgb> {
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))?
        .join("kdeglobals");
    parse_kdeglobals(&std::fs::read_to_string(path).ok()?)
}

fn read_gnome() -> Option<Rgb> {
    crate::commands::find_in_path("gsettings")?;
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "accent-color"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| parse_gsettings(&String::from_utf8_lossy(&out.stdout))).flatten()
}

/// Read the accent colour from every source in order (may block on D-Bus).
pub fn read(conn: Option<&zbus::blocking::Connection>) -> Option<(Rgb, Source)> {
    if let Some(rgb) = conn.and_then(read_portal) {
        return Some((rgb, Source::Portal));
    }
    if let Some(rgb) = read_kde() {
        return Some((rgb, Source::Kde));
    }
    read_gnome().map(|rgb| (rgb, Source::Gnome))
}

/// [`read`] on a helper thread, giving up after a couple of seconds.
pub fn read_with_timeout() -> Option<(Rgb, Source)> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("accent-read".into())
        .spawn(move || {
            let conn = zbus::blocking::Connection::session().ok();
            let _ = tx.send(read(conn.as_ref()));
        })
        .ok()?;
    rx.recv_timeout(READ_TIMEOUT).ok().flatten()
}

/// Keeps the app's accent colour current: reads it now, again on
/// [`Watcher::refresh`] (config reload) and whenever the portal reports a change.
#[derive(Debug)]
pub struct Watcher {
    refresh: Sender<()>,
}

impl Watcher {
    /// Start watching; `deliver` receives every new colour.
    pub fn spawn(deliver: impl Fn(Rgb) -> bool + Send + Sync + 'static) -> std::io::Result<Self> {
        let deliver = std::sync::Arc::new(deliver);
        let (refresh, requests) = mpsc::channel::<()>();
        let reader = deliver.clone();
        std::thread::Builder::new().name("accent".into()).spawn(move || {
            let conn = zbus::blocking::Connection::session().ok();
            if let Some(conn) = conn.clone() {
                let follow = reader.clone();
                let _ = std::thread::Builder::new()
                    .name("accent-signals".into())
                    .spawn(move || follow_portal(&conn, &*follow));
            }
            let mut last = None;
            loop {
                if let Some((rgb, source)) = read(conn.as_ref()) {
                    if last != Some(rgb) {
                        tracing::info!("desktop accent colour {} (from the {source})", rgb.to_hex());
                        last = Some(rgb);
                        if !reader(rgb) {
                            return;
                        }
                    }
                }
                match requests.recv_timeout(Duration::from_secs(3600)) {
                    Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })?;
        Ok(Self { refresh })
    }

    /// Read the colour again (e.g. after `sonolux reload`).
    pub fn refresh(&self) {
        let _ = self.refresh.send(());
    }
}

/// Block on the portal's `SettingChanged` signal and forward accent changes.
fn follow_portal(conn: &zbus::blocking::Connection, deliver: &(dyn Fn(Rgb) -> bool + Send + Sync)) {
    let Ok(proxy) = portal_proxy(conn) else { return };
    let Ok(signals) = proxy.receive_signal("SettingChanged") else { return };
    for msg in signals {
        let Ok((namespace, key, value)) = msg.body().deserialize::<(String, String, OwnedValue)>() else {
            continue;
        };
        if namespace == NAMESPACE && key == KEY {
            if let Some(rgb) = rgb_from_variant(&value) {
                tracing::info!("desktop accent colour changed to {}", rgb.to_hex());
                if !deliver(rgb) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_values() {
        let v = Value::from((0.2f64, 0.5f64, 1.0f64));
        assert_eq!(rgb_from_variant(&v).unwrap().to_hex(), "#3380ff");
        let wrapped = Value::Value(Box::new(v.try_clone().unwrap()));
        assert_eq!(rgb_from_variant(&wrapped), rgb_from_variant(&v));
        // Out of range means "no accent colour set".
        assert!(rgb_from_variant(&Value::from((-1.0f64, -1.0f64, -1.0f64))).is_none());
        assert!(rgb_from_variant(&Value::from("blue")).is_none());
        assert!(rgb_from_variant(&Value::from((1.0f64, 2u32))).is_none());
    }

    #[test]
    fn kdeglobals() {
        let text = "[General]\nColorScheme=BreezeDark\nAccentColor=61,174,233\n\n[KDE]\nfoo=bar\n";
        assert_eq!(parse_kdeglobals(text).unwrap().to_hex(), "#3daee9");
        let scheme_only = "[Colors:Selection]\nBackgroundNormal=200,100,50\n[General]\nName=x\n";
        assert_eq!(parse_kdeglobals(scheme_only).unwrap().to_hex(), "#c86432");
        assert_eq!(parse_kdeglobals("[General]\nAccentColor=#112233\n").unwrap().to_hex(), "#112233");
        assert!(parse_kdeglobals("[General]\nAccentColor=1,2\n").is_none());
        assert!(parse_kdeglobals("[Other]\nAccentColor=1,2,3\n").is_none());
    }

    #[test]
    fn gsettings_names() {
        assert_eq!(parse_gsettings("'blue'\n").unwrap().to_hex(), "#3584e4");
        assert_eq!(parse_gsettings("'slate'").unwrap().to_hex(), "#6f8396");
        assert!(parse_gsettings("'chartreuse'").is_none());
        assert!(parse_gsettings("").is_none());
    }

    #[test]
    fn unit_range() {
        assert!(rgb_from_unit(0.0, 1.0, 0.5).is_some());
        assert!(rgb_from_unit(f64::NAN, 0.0, 0.0).is_none());
        assert!(rgb_from_unit(1.5, 0.0, 0.0).is_none());
    }
}
