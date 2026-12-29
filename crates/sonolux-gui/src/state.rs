//! What the control panel knows about the daemon, updated by [`WorkerMsg`]s.
//!
//! This is plain data plus a reducer ([`AppState::apply`]) so it can be unit
//! tested without a window or a socket.

use std::time::{Duration, Instant};

use sonolux_core::ipc::{Event, InstanceStatus, PaletteInfo, PresetInfo, StatusInfo};
use sonolux_core::output::OutputInfo;
use sonolux_core::usage::UsageReport;

use crate::worker::{Levels, WorkerMsg};

/// How long a toast stays on screen.
pub const TOAST_TTL: Duration = Duration::from_secs(5);
/// How long "Start Sonolux" waits before giving up on the daemon appearing.
pub const START_TIMEOUT: Duration = Duration::from_secs(12);
/// Label of the usage request: its failures show on the Usage page, not as
/// toasts (it repeats every few seconds while the page is open).
pub const USAGE_LABEL: &str = "load the usage history";
/// Label of the request that tells the visualizer about saved changes. They
/// are on screen and in the file already, so failing does no harm.
pub const SYNC_LABEL: &str = "take over the saved changes";

/// Connection to the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    /// No answer from the worker yet (first moments after launch).
    Unknown,
    /// Talking to a daemon.
    Connected {
        /// Its version.
        version: String,
    },
    /// No daemon.
    Disconnected {
        /// Why, for humans.
        reason: String,
    },
}

/// Tone of a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    /// Confirmation.
    Info,
    /// Something failed.
    Error,
}

/// A short message in the corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    /// Text.
    pub text: String,
    /// Tone.
    pub kind: ToastKind,
    /// When it appeared.
    pub born: Instant,
}

/// What the UI should do after a message was applied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reaction {
    /// Ask the daemon for a fresh status.
    pub refresh_status: bool,
    /// Palettes or presets changed: regenerate placeholder thumbnails.
    pub library_changed: bool,
    /// The daemon re-read its config: re-read it too.
    pub config_reloaded: bool,
}

/// Everything known about the daemon.
#[derive(Debug, Clone)]
pub struct AppState {
    /// Connection state.
    pub connection: Connection,
    /// Last status.
    pub status: Option<StatusInfo>,
    /// All presets.
    pub presets: Vec<PresetInfo>,
    /// All palettes.
    pub palettes: Vec<PaletteInfo>,
    /// Monitors.
    pub outputs: Vec<OutputInfo>,
    /// Instance picked by the user; `None` = automatic (all / the only one).
    pub selected: Option<String>,
    /// Latest audio levels.
    pub levels: Levels,
    /// When "Start Sonolux" was pressed (cleared once connected).
    pub starting: Option<Instant>,
    /// Toasts, oldest first.
    pub toasts: Vec<Toast>,
    /// The last usage report.
    pub usage: Option<UsageReport>,
    /// Why the usage report could not be had (an older visualizer).
    pub usage_problem: Option<String>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            connection: Connection::Unknown,
            status: None,
            presets: Vec::new(),
            palettes: Vec::new(),
            outputs: Vec::new(),
            selected: None,
            levels: Levels::default(),
            starting: None,
            toasts: Vec::new(),
            usage: None,
            usage_problem: None,
        }
    }
}

impl AppState {
    /// Apply one worker message.
    pub fn apply(&mut self, msg: WorkerMsg, now: Instant) -> Reaction {
        let mut reaction = Reaction::default();
        match msg {
            WorkerMsg::Connected { version } => {
                self.connection = Connection::Connected { version };
                self.starting = None;
            }
            WorkerMsg::Disconnected { reason } => {
                self.connection = Connection::Disconnected { reason };
                self.status = None;
                self.levels = Levels::default();
            }
            WorkerMsg::Status(mut status) => {
                // Keep instances in the order first seen: the daemon's listing
                // order is not guaranteed, and the UI must not jump around.
                if let Some(prev) = &self.status {
                    let rank =
                        |name: &str| prev.instances.iter().position(|i| i.name == name).unwrap_or(usize::MAX);
                    status.instances.sort_by_key(|i| rank(&i.name));
                }
                if let Some(sel) = &self.selected {
                    if !status.instances.iter().any(|i| &i.name == sel) {
                        self.selected = None;
                    }
                }
                self.status = Some(status);
            }
            WorkerMsg::Presets(presets) => {
                self.presets = presets;
                reaction.library_changed = true;
            }
            WorkerMsg::Palettes(palettes) => {
                self.palettes = palettes;
                reaction.library_changed = true;
            }
            WorkerMsg::Outputs(outputs) => self.outputs = outputs,
            WorkerMsg::Levels(levels) => self.levels = levels,
            WorkerMsg::Event(event) => self.apply_event(event, &mut reaction),
            WorkerMsg::Usage(report) => {
                self.usage = Some(*report);
                self.usage_problem = None;
            }
            // Only an older visualizer is worth a word on the page; other
            // failures (a dropped connection) leave the last report up.
            WorkerMsg::Failed { label, message } if label == USAGE_LABEL => {
                if message.contains("unknown variant") {
                    self.usage_problem = Some(message);
                }
            }
            WorkerMsg::Failed { label, .. } if label == SYNC_LABEL => {}
            WorkerMsg::Failed { label, message } => {
                self.toast(format!("Couldn't {label}. {message}"), ToastKind::Error, now);
            }
            WorkerMsg::Notice(text) => self.toast(text, ToastKind::Info, now),
            WorkerMsg::Done { .. } => {}
        }
        reaction
    }

    fn apply_event(&mut self, event: Event, reaction: &mut Reaction) {
        match event {
            Event::PresetChanged { instance, preset } => {
                if let Some(i) = self.instance_mut(&instance) {
                    i.preset = preset;
                }
                // Parameters belong to the new preset: fetch them.
                reaction.refresh_status = true;
            }
            Event::PausedChanged { instance, paused } => {
                if let Some(i) = self.instance_mut(&instance) {
                    i.paused = paused;
                }
            }
            Event::PaletteChanged { instance, palette } => {
                if let Some(i) = self.instance_mut(&instance) {
                    i.palette = palette;
                }
            }
            Event::OpacityChanged { instance, opacity } => {
                if let Some(i) = self.instance_mut(&instance) {
                    i.opacity = opacity;
                }
            }
            Event::ParamChanged { instance, name, value } => {
                if let Some(i) = self.instance_mut(&instance) {
                    match i.params.iter_mut().find(|(n, _)| *n == name) {
                        Some((_, v)) => *v = value,
                        None => i.params.push((name, value)),
                    }
                }
            }
            Event::InstanceStarted { .. } | Event::InstanceStopped { .. } => reaction.refresh_status = true,
            Event::ConfigReloaded => {
                reaction.refresh_status = true;
                reaction.config_reloaded = true;
            }
            Event::ShuttingDown => {
                self.connection = Connection::Disconnected { reason: "Sonolux stopped.".into() };
                self.status = None;
                self.levels = Levels::default();
            }
            Event::Levels { energy, bass, mid, treble, beat } => {
                self.levels = Levels { energy, bass, mid, treble, beat };
            }
        }
    }

    /// Add a toast.
    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind, now: Instant) {
        let text = text.into();
        // Repeated failures (e.g. mashing a button) show once.
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast { text, kind, born: now });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    /// Drop expired toasts; returns true while any remain.
    pub fn prune_toasts(&mut self, now: Instant) -> bool {
        self.toasts.retain(|t| now.duration_since(t.born) < TOAST_TTL);
        !self.toasts.is_empty()
    }

    /// True when talking to a daemon.
    pub fn connected(&self) -> bool {
        matches!(self.connection, Connection::Connected { .. })
    }

    /// How the visualizer draws, when the daemon reports it.
    pub fn graphics(&self) -> Option<&sonolux_core::ipc::GraphicsStatus> {
        self.status.as_ref()?.graphics.as_deref()
    }

    /// Running instances.
    pub fn instances(&self) -> &[InstanceStatus] {
        self.status.as_ref().map_or(&[], |s| &s.instances)
    }

    fn instance_mut(&mut self, name: &str) -> Option<&mut InstanceStatus> {
        self.status.as_mut()?.instances.iter_mut().find(|i| i.name == name)
    }

    /// The instance whose state the UI shows: the selected one, else the first.
    pub fn focus(&self) -> Option<&InstanceStatus> {
        let all = self.instances();
        self.selected.as_ref().and_then(|s| all.iter().find(|i| &i.name == s)).or_else(|| all.first())
    }

    /// Instance selector for transport commands: the selected instance, the
    /// only instance, or `None` (= all instances) when several run unselected.
    pub fn target(&self) -> Option<String> {
        if let Some(sel) = &self.selected {
            return Some(sel.clone());
        }
        match self.instances() {
            [only] => Some(only.name.clone()),
            _ => None,
        }
    }

    /// True when the instances a gallery click would switch are all desktop
    /// layers that refuse presets that are not desktop-ready (the daemon
    /// would answer with an error).
    pub fn refuses_opaque(&self) -> bool {
        let refuses =
            |i: &InstanceStatus| i.mode == sonolux_core::config::Mode::Desktop && !i.allow_opaque_presets;
        match self.target() {
            Some(name) => self.instances().iter().find(|i| i.name == name).is_some_and(refuses),
            None => !self.instances().is_empty() && self.instances().iter().all(refuses),
        }
    }

    /// Preset metadata by id.
    pub fn preset(&self, id: &str) -> Option<&PresetInfo> {
        self.presets.iter().find(|p| p.id == id)
    }

    /// Palette metadata by id.
    pub fn palette(&self, id: &str) -> Option<&PaletteInfo> {
        self.palettes.iter().find(|p| p.id == id)
    }

    /// Whether "Start Sonolux" is still waiting for the daemon.
    pub fn is_starting(&self, now: Instant) -> bool {
        self.starting.is_some_and(|t| now.duration_since(t) < START_TIMEOUT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::config::Mode;
    use sonolux_core::ipc::AudioState;

    fn inst(name: &str, preset: &str) -> InstanceStatus {
        InstanceStatus {
            name: name.into(),
            mode: Mode::Desktop,
            outputs: vec!["DP-1".into()],
            preset: preset.into(),
            params: vec![],
            palette: "preset".into(),
            paused: false,
            idle: false,
            fps: 60.0,
            opacity: 1.0,
            allow_opaque_presets: false,
            anchor: None,
            problem: None,
            layer: None,
            background: None,
            background_error: None,
            kept: false,
            config: None,
        }
    }

    fn status(instances: Vec<InstanceStatus>) -> StatusInfo {
        StatusInfo {
            version: "1".into(),
            pid: 1,
            uptime_secs: 3,
            audio_backend: "pulse".into(),
            audio_device: "monitor".into(),
            audio_state: AudioState::Playing,
            platform: "x11".into(),
            compositor: "kwin".into(),
            graphics: None,
            instances,
        }
    }

    #[test]
    fn usage_reports_and_their_failures_never_toast() {
        let now = Instant::now();
        let mut s = AppState::default();
        let failed = |message: &str| WorkerMsg::Failed { label: USAGE_LABEL.into(), message: message.into() };
        s.apply(failed("connection reset"), now);
        assert!(s.usage_problem.is_none() && s.toasts.is_empty());
        s.apply(failed("invalid request: unknown variant `usage`, expected one of ..."), now);
        assert!(s.usage_problem.is_some() && s.toasts.is_empty());
        let report = UsageReport { cpus: 4, ..UsageReport::default() };
        s.apply(WorkerMsg::Usage(Box::new(report.clone())), now);
        assert_eq!(s.usage, Some(report));
        assert!(s.usage_problem.is_none());
        // Other requests still toast.
        s.apply(WorkerMsg::Failed { label: "switch preset".into(), message: "no".into() }, now);
        assert_eq!(s.toasts.len(), 1);
    }

    #[test]
    fn connection_lifecycle() {
        let now = Instant::now();
        let mut s = AppState { starting: Some(now), ..AppState::default() };
        assert!(s.is_starting(now));
        s.apply(WorkerMsg::Connected { version: "0.1".into() }, now);
        assert!(s.connected());
        assert!(!s.is_starting(now));
        s.apply(WorkerMsg::Status(status(vec![inst("desktop", "bars")])), now);
        assert_eq!(s.instances().len(), 1);
        s.apply(WorkerMsg::Event(Event::ShuttingDown), now);
        assert!(!s.connected());
        assert!(s.status.is_none());
    }

    #[test]
    fn events_update_instances_and_ask_for_refresh() {
        let now = Instant::now();
        let mut s = AppState::default();
        s.apply(WorkerMsg::Status(status(vec![inst("desktop", "bars")])), now);
        let r = s.apply(
            WorkerMsg::Event(Event::PresetChanged { instance: "desktop".into(), preset: "aurora".into() }),
            now,
        );
        assert!(r.refresh_status);
        assert_eq!(s.focus().unwrap().preset, "aurora");
        let r =
            s.apply(WorkerMsg::Event(Event::PausedChanged { instance: "desktop".into(), paused: true }), now);
        assert!(!r.refresh_status);
        assert!(s.focus().unwrap().paused);
        let r = s.apply(WorkerMsg::Event(Event::ConfigReloaded), now);
        assert!(r.config_reloaded && r.refresh_status);
        // Events for unknown instances are harmless.
        s.apply(WorkerMsg::Event(Event::PausedChanged { instance: "ghost".into(), paused: true }), now);
    }

    #[test]
    fn targets_follow_selection() {
        let now = Instant::now();
        let mut s = AppState::default();
        assert_eq!(s.target(), None);
        s.apply(WorkerMsg::Status(status(vec![inst("desktop", "bars")])), now);
        assert_eq!(s.target().as_deref(), Some("desktop"));
        s.apply(WorkerMsg::Status(status(vec![inst("desktop", "bars"), inst("full", "aurora")])), now);
        assert_eq!(s.target(), None, "several instances, none selected: all");
        assert_eq!(s.focus().map(|i| i.name.as_str()), Some("desktop"));
        s.selected = Some("full".into());
        assert_eq!(s.target().as_deref(), Some("full"));
        assert_eq!(s.focus().unwrap().preset, "aurora");
        // The selected instance stops: selection falls back to automatic.
        s.apply(WorkerMsg::Status(status(vec![inst("desktop", "bars")])), now);
        assert_eq!(s.selected, None);
    }

    #[test]
    fn instance_order_is_stable() {
        let now = Instant::now();
        let mut s = AppState::default();
        s.apply(WorkerMsg::Status(status(vec![inst("b", "x"), inst("a", "y")])), now);
        s.apply(WorkerMsg::Status(status(vec![inst("a", "y"), inst("c", "z"), inst("b", "x")])), now);
        let names: Vec<&str> = s.instances().iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["b", "a", "c"]);
        assert_eq!(s.focus().unwrap().name, "b");
    }

    #[test]
    fn failures_become_deduplicated_toasts() {
        let now = Instant::now();
        let mut s = AppState::default();
        for _ in 0..3 {
            s.apply(WorkerMsg::Failed { label: "switch preset".into(), message: "Nope.".into() }, now);
        }
        assert_eq!(s.toasts.len(), 1);
        assert_eq!(s.toasts[0].text, "Couldn't switch preset. Nope.");
        assert!(s.prune_toasts(now));
        assert!(!s.prune_toasts(now + TOAST_TTL));
    }

    #[test]
    fn disconnect_clears_live_state() {
        let now = Instant::now();
        let mut s = AppState::default();
        s.apply(WorkerMsg::Status(status(vec![inst("desktop", "bars")])), now);
        s.apply(WorkerMsg::Levels(Levels { bass: 0.8, ..Levels::default() }), now);
        s.apply(WorkerMsg::Disconnected { reason: "gone".into() }, now);
        assert!(s.status.is_none());
        assert_eq!(s.levels, Levels::default());
        assert_eq!(s.connection, Connection::Disconnected { reason: "gone".into() });
    }
}
