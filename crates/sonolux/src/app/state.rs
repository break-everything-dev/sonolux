//! The application state and IPC request handling, independent of GL and
//! windowing.
//!
//! [`AppState`] owns the config, the preset library and every [`Instance`].
//! Anything that needs the windowing system goes through the small [`Host`]
//! trait, implemented by the platform glue (real surfaces) and by the
//! headless daemon (no surfaces). That keeps this layer unit-testable.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sonolux_core::audio::AudioFrame;
use sonolux_core::config::{AudioBackendKind, Config, GpuMode, InstanceConfig, Layer, Mode, RenderConfig};
use sonolux_core::ipc::{
    AudioState, ErrorKind, Event, GraphicsStatus, InstanceStatus, PaletteInfo, PresetInfo, Request, Response,
    StatusInfo,
};
use sonolux_core::output::OutputInfo;
use sonolux_core::palette::{PaletteChoice, Rgb};
use sonolux_core::preset::{ParamValue, PresetLibrary};
use sonolux_core::usage::history_file;

mod update;

use super::events::EventBus;
use super::instance::{Instance, InstanceSnapshot, TransitionKind, OSD_SECS};
use super::ipc_server::error;

/// Interval between audio level events for subscribers (~15 Hz).
const LEVELS_INTERVAL: Duration = Duration::from_millis(66);
/// Manual switches use at most this crossfade so they feel responsive.
const MANUAL_TRANSITION_MAX: f32 = 0.8;
/// Sensitivity limits for the arrow keys.
const SENSITIVITY_RANGE: (f32, f32) = (0.1, 10.0);

/// A windowing failure reported by a [`Host`].
#[derive(Debug, Clone, PartialEq)]
pub struct HostError {
    /// Category for the IPC reply.
    pub kind: ErrorKind,
    /// Human-readable message.
    pub message: String,
}

impl HostError {
    /// The session cannot do this.
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self { kind: ErrorKind::Unsupported, message: message.into() }
    }
}

/// The windowing side, as seen by [`AppState`].
pub trait Host {
    /// Monitors.
    fn outputs(&mut self) -> Result<Vec<OutputInfo>, HostError>;
    /// Create the surfaces for an instance; returns the outputs it is shown on.
    fn open(&mut self, instance: &InstanceConfig) -> Result<Vec<String>, HostError>;
    /// Destroy an instance's surfaces.
    fn close(&mut self, name: &str);
    /// Leave the event loop.
    fn quit(&mut self);
    /// `[render]` keys whose change cannot be applied to the running event
    /// loop (frame pacing and watchers are set up once).
    fn restart_needed(&self, _old: &RenderConfig, _new: &RenderConfig) -> Vec<String> {
        Vec::new()
    }
}

/// Audio engine status shown by `sonolux status`.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioReport {
    /// Backend in use.
    pub backend: String,
    /// Device/source in use.
    pub device: String,
    /// Capture state.
    pub state: AudioState,
}

impl Default for AudioReport {
    fn default() -> Self {
        Self { backend: "none".into(), device: String::new(), state: AudioState::Connecting }
    }
}

/// Settings from the command line that win over the config file, also after `reload`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfigOverrides {
    /// `--audio-backend`.
    pub audio_backend: Option<AudioBackendKind>,
    /// `--audio-file`.
    pub audio_file: Option<PathBuf>,
    /// `--gpu`.
    pub gpu: Option<GpuMode>,
}

impl ConfigOverrides {
    /// Apply to a freshly loaded config.
    pub fn apply(&self, cfg: &mut Config) {
        if let Some(file) = &self.audio_file {
            cfg.audio.file = Some(file.clone());
            cfg.audio.backend = AudioBackendKind::File;
        }
        if let Some(b) = self.audio_backend {
            cfg.audio.backend = b;
        }
        if let Some(gpu) = self.gpu {
            cfg.render.gpu = gpu;
        }
    }
}

/// How the process was started.
#[derive(Debug, Clone)]
pub struct StateOptions {
    /// Config file (for `reload`).
    pub config_path: PathBuf,
    /// User preset directories (later ones win).
    pub user_preset_dirs: Vec<PathBuf>,
    /// Daemon semantics: keep running with zero instances, manage config instances on reload.
    pub daemon: bool,
    /// Command-line overrides.
    pub overrides: ConfigOverrides,
    /// Platform backend name for `status`.
    pub platform: String,
    /// Compositor / window manager for `status`.
    pub compositor: String,
    /// Save the usage history if the config says so (`false`: in memory only).
    pub save_usage: bool,
}

/// Where an instance came from (decides what `reload` may change).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// Defined in the config file.
    Config,
    /// Started from the command line or IPC.
    AdHoc,
}

/// Keyboard actions on window/full-screen surfaces that change state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// Next preset.
    Next,
    /// Previous preset.
    Previous,
    /// Random preset.
    Random,
    /// Pause/resume.
    TogglePause,
    /// Keep the visualization, or let the playlist change it again.
    ToggleKeep,
    /// Show key help on the OSD.
    Help,
    /// More analyzer sensitivity.
    SensitivityUp,
    /// Less analyzer sensitivity.
    SensitivityDown,
}

impl KeyAction {
    /// The action of a key in a window or full-screen visualizer (the keys
    /// that act on the window itself are in `Glue::key`). A key the control
    /// panel takes too does the same there: see `SHORTCUTS` in
    /// `sonolux-gui/src/app.rs`.
    pub fn for_key(key: sonolux_platform::Key) -> Option<Self> {
        use sonolux_platform::Key;
        match key {
            Key::Left => Some(Self::Previous),
            Key::Right | Key::N => Some(Self::Next),
            Key::R => Some(Self::Random),
            Key::Space | Key::P => Some(Self::TogglePause),
            Key::K => Some(Self::ToggleKeep),
            Key::H => Some(Self::Help),
            Key::Up => Some(Self::SensitivityUp),
            Key::Down => Some(Self::SensitivityDown),
            _ => None,
        }
    }
}

/// Help text for the H key (one line per key group, see
/// [`KeyAction::for_key`]). Several lines make the renderer draw it on a
/// dark plate.
pub const KEY_HELP: &str = "\u{2190} / \u{2192}    previous / next visualization (N: next)\n\
R    random visualization\n\
Space or P    pause and resume\n\
K    keep this visualization (or let the playlist change it again)\n\
\u{2191} / \u{2193}    more / less sensitivity\n\
F or F11    toggle full screen\n\
Esc    close the full-screen visualizer\n\
Q    quit\n\
H    show this help";

/// The whole application state, minus GL and windows.
#[derive(Debug)]
pub struct AppState {
    config: Config,
    opts: StateOptions,
    library: Arc<PresetLibrary>,
    library_serial: u64,
    config_serial: u64,
    instances: Vec<(Instance, Origin)>,
    stopped_by_user: BTreeSet<String>,
    bus: EventBus,
    started: Instant,
    /// Audio engine status (updated by the audio glue).
    pub audio: AudioReport,
    /// How the visualizer draws (updated by the platform glue; `None` headless).
    pub graphics: Option<GraphicsStatus>,
    /// CPU time and frames, for the usage history (fed by the platform glue).
    pub usage: super::usage::UsageMeter,
    sensitivity: f32,
    sensitivity_serial: u64,
    last_levels: Option<Instant>,
    seed: u64,
    quit: bool,
    accent: Option<Rgb>,
}

impl AppState {
    /// New state with no instances yet.
    pub fn new(mut config: Config, library: Arc<PresetLibrary>, opts: StateOptions, bus: EventBus) -> Self {
        opts.overrides.apply(&mut config);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x5eed, |d| d.as_nanos() as u64);
        let usage_file = opts.save_usage.then(|| history_file(&config.usage)).flatten();
        let mut usage = super::usage::UsageMeter::new(usage_file.clone());
        usage.set_file(usage_file, !config.usage.history);
        Self {
            sensitivity: config.analysis.sensitivity,
            config,
            usage,
            opts,
            library,
            library_serial: 0,
            config_serial: 0,
            instances: Vec::new(),
            stopped_by_user: BTreeSet::new(),
            bus,
            started: Instant::now(),
            audio: AudioReport::default(),
            graphics: None,
            sensitivity_serial: 0,
            last_levels: None,
            seed,
            quit: false,
            accent: None,
        }
    }

    /// The desktop accent colour, once known.
    pub fn accent(&self) -> Option<Rgb> {
        self.accent
    }

    /// True if anything shows the accent palette (so the accent is worth watching).
    pub fn uses_accent(&self) -> bool {
        let is_accent = |p: &str| p.parse::<PaletteChoice>() == Ok(PaletteChoice::Accent);
        is_accent(&self.config.render.palette) || self.instances().any(|i| is_accent(i.palette()))
    }

    /// A new desktop accent colour: instances showing it re-apply their palette.
    pub fn set_accent(&mut self, rgb: Rgb) {
        if self.accent == Some(rgb) {
            return;
        }
        self.accent = Some(rgb);
        for (inst, _) in &mut self.instances {
            if inst.palette().parse::<PaletteChoice>() == Ok(PaletteChoice::Accent) {
                inst.set_palette("accent");
            }
        }
    }

    /// Current configuration (with command-line overrides applied).
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Bumped on every successful config reload.
    pub fn config_serial(&self) -> u64 {
        self.config_serial
    }

    /// The preset library.
    pub fn library(&self) -> &Arc<PresetLibrary> {
        &self.library
    }

    /// Bumped whenever the library is reloaded.
    pub fn library_serial(&self) -> u64 {
        self.library_serial
    }

    /// The event bus.
    #[cfg(test)]
    pub fn bus(&self) -> &EventBus {
        &self.bus
    }

    /// True in daemon mode.
    pub fn is_daemon(&self) -> bool {
        self.opts.daemon
    }

    /// Analyzer sensitivity (arrow keys) and its change counter.
    pub fn sensitivity(&self) -> (f32, u64) {
        (self.sensitivity, self.sensitivity_serial)
    }

    /// Whether anything needs audio analysis: an instance that is not
    /// paused, or a client showing a level meter. While nothing does, audio
    /// capture is stopped (a paused daemon is truly idle).
    pub fn needs_audio(&self) -> bool {
        self.bus.wants_levels() || self.instances().any(|i| !i.paused)
    }

    /// True once `quit` was requested.
    pub fn quit_requested(&self) -> bool {
        self.quit
    }

    /// Running instances.
    pub fn instances(&self) -> impl Iterator<Item = &Instance> {
        self.instances.iter().map(|(i, _)| i)
    }

    /// Instance by name.
    pub fn instance(&self, name: &str) -> Option<&Instance> {
        self.instances().find(|i| i.name() == name)
    }

    /// Mutable instance by name.
    pub fn instance_mut(&mut self, name: &str) -> Option<&mut Instance> {
        self.instances.iter_mut().map(|(i, _)| i).find(|i| i.name() == name)
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        self.instances.iter().position(|(i, _)| i.name() == name)
    }

    fn next_seed(&mut self) -> u64 {
        self.seed = self.seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.seed
    }

    fn origin_for(&self, name: &str) -> Origin {
        if self.config.effective_instances().iter().any(|c| c.name == name) {
            Origin::Config
        } else {
            Origin::AdHoc
        }
    }

    // ----- instance lifecycle -------------------------------------------------

    /// Start every configured instance with `autostart = true` (daemon start-up).
    /// Failures are logged; the daemon keeps running.
    pub fn start_configured(&mut self, host: &mut dyn Host) {
        for cfg in self.config.effective_instances() {
            if !cfg.autostart {
                continue;
            }
            let name = cfg.name.clone();
            if let Err(e) = self.start_instance(cfg, Origin::Config, host) {
                tracing::error!("cannot start instance {name:?}: {}", e.message);
            }
        }
    }

    /// `daemon --no-instances`: treat the configured instances as stopped
    /// by the user (a reload does not start them; `sonolux start` does).
    pub fn hold_configured(&mut self) {
        for cfg in self.config.effective_instances() {
            self.stopped_by_user.insert(cfg.name);
        }
    }

    /// What an in-place restart needs: the running instances (in start
    /// order) and the configured ones the user stopped.
    pub fn snapshot(&self) -> (Vec<InstanceSnapshot>, Vec<String>) {
        let instances = self.instances.iter().map(|(i, o)| i.snapshot(*o == Origin::Config)).collect();
        (instances, self.stopped_by_user.iter().cloned().collect())
    }

    /// Start the instances of a [`Self::snapshot`] taken before a restart,
    /// as they were. Failures are logged.
    pub fn restore(
        &mut self,
        instances: &[InstanceSnapshot],
        stopped_by_user: &[String],
        host: &mut dyn Host,
    ) {
        self.stopped_by_user.extend(stopped_by_user.iter().cloned());
        for snap in instances {
            let origin = if self.opts.daemon && snap.from_config { Origin::Config } else { Origin::AdHoc };
            let name = snap.cfg.name.clone();
            if let Err(e) = self.start_instance(snap.cfg.clone(), origin, host) {
                tracing::error!("cannot bring back instance {name:?}: {}", e.message);
                continue;
            }
            if let Some(idx) = self.index_of(&name) {
                self.instances[idx].0.restore(snap, &self.config, &self.library);
                let preset = self.instances[idx].0.preset().to_owned();
                self.bus.publish(Event::PresetChanged { instance: name, preset });
            }
        }
    }

    /// Start one instance (e.g. from `sonolux run`).
    pub fn start(&mut self, cfg: InstanceConfig, host: &mut dyn Host) -> Result<(), HostError> {
        let origin = if self.opts.daemon { self.origin_for(&cfg.name) } else { Origin::AdHoc };
        // `sonolux start NAME --layer ...` for a configured instance: the
        // layer asked for is a session choice, which a reload must keep.
        let file_layer =
            self.config.effective_instances().into_iter().find(|c| c.name == cfg.name).map(|c| c.layer);
        let (name, layer) = (cfg.name.clone(), cfg.layer);
        self.start_instance(cfg, origin, host)?;
        if let (Origin::Config, Some(file)) = (origin, file_layer) {
            if file != layer {
                if let Some(inst) = self.instance_mut(&name) {
                    inst.layer_override = Some(layer);
                    inst.config_layer = Some(file);
                }
            }
        }
        Ok(())
    }

    fn start_instance(
        &mut self,
        cfg: InstanceConfig,
        origin: Origin,
        host: &mut dyn Host,
    ) -> Result<(), HostError> {
        if self.index_of(&cfg.name).is_some() {
            return Err(HostError {
                kind: ErrorKind::InvalidArgument,
                message: format!("an instance named {:?} is already running", cfg.name),
            });
        }
        // The same checks as for instances in the config file.
        let problems = cfg.problems();
        if !problems.is_empty() {
            return Err(HostError { kind: ErrorKind::InvalidArgument, message: problems.join("; ") });
        }
        // A monitor that does not exist is an error, not "wherever the
        // compositor likes" (hosts without a monitor list skip this).
        if let Ok(outputs) = host.outputs() {
            let named = !matches!(cfg.output.as_str(), "all" | "primary");
            if named && !outputs.is_empty() && !outputs.iter().any(|o| o.name == cfg.output) {
                let names: Vec<&str> = outputs.iter().map(|o| o.name.as_str()).collect();
                return Err(HostError {
                    kind: ErrorKind::NotFound,
                    message: format!("no monitor named {:?} (monitors: {})", cfg.output, names.join(", ")),
                });
            }
        }
        if let Some(fixed) = cfg.preset.as_deref().and_then(|p| self.library.get(p)) {
            if cfg.mode == Mode::Desktop && !cfg.allow_opaque_presets && !fixed.manifest.transparent {
                return Err(HostError {
                    kind: ErrorKind::Unsupported,
                    message: format!(
                        "{:?} is not desktop-ready (opaque background); use it in a window or full \
                         screen, or set allow_opaque_presets = true",
                        fixed.manifest.name
                    ),
                });
            }
        }
        let seed = self.next_seed();
        let mut inst = Instance::new(cfg, &self.config, &self.library, seed);
        if inst.preset().is_empty() {
            tracing::warn!(
                "instance {:?}: no suitable preset (desktop mode needs presets with transparency)",
                inst.name()
            );
        }
        inst.outputs = host.open(&inst.cfg)?;
        let name = inst.name().to_owned();
        tracing::info!("started instance {name:?} ({:?}) with preset {:?}", inst.cfg.mode, inst.preset());
        self.stopped_by_user.remove(&name);
        self.instances.push((inst, origin));
        self.bus.publish(Event::InstanceStarted { instance: name });
        Ok(())
    }

    /// Start a stream instance, or update the running one of that name
    /// (see [`Request::OpenStream`]): its size, pinned preset, background
    /// picture and palette follow `cfg` and `palette`.
    pub fn open_stream(
        &mut self,
        mut cfg: InstanceConfig,
        palette: Option<String>,
        host: &mut dyn Host,
    ) -> Result<(), HostError> {
        cfg.mode = Mode::Stream;
        cfg.autostart = false;
        let invalid = |message: String| HostError { kind: ErrorKind::InvalidArgument, message };
        let problems = cfg.problems();
        if !problems.is_empty() {
            return Err(invalid(problems.join("; ")));
        }
        if let Some(p) = cfg.preset.as_deref().filter(|p| self.library.get(p).is_none()) {
            return Err(HostError { kind: ErrorKind::NotFound, message: format!("unknown preset {p:?}") });
        }
        // Everything is checked before anything starts.
        if let Some(palette) = &palette {
            let choice = palette.parse::<PaletteChoice>().map_err(invalid)?;
            choice
                .check(&self.library)
                .map_err(|message| HostError { kind: ErrorKind::NotFound, message })?;
        }
        let name = cfg.name.clone();
        match self.index_of(&name) {
            None => self.start_instance(cfg, Origin::AdHoc, host)?,
            Some(idx) => {
                let inst = &mut self.instances[idx].0;
                if inst.cfg.mode != Mode::Stream {
                    return Err(invalid(format!(
                        "{name:?} is already running as a {:?} instance",
                        inst.cfg.mode
                    )));
                }
                if inst.cfg.background_image != cfg.background_image {
                    inst.background_error = None;
                }
                let pinned = (inst.cfg.preset != cfg.preset).then(|| cfg.preset.clone());
                inst.cfg = cfg;
                let gone = inst.refresh_candidates(&self.config, &self.library);
                let next = match pinned {
                    Some(Some(p)) => Some(p),
                    // Unpinned: back to the rotation.
                    Some(None) => inst.playlist_current(),
                    None => gone,
                };
                if let Some(p) = next.filter(|p| *p != self.instances[idx].0.preset()) {
                    self.switch(idx, &p, TransitionKind::Cut);
                }
                if let Some(p) = self.see_through_choice(idx) {
                    self.switch(idx, &p, TransitionKind::Cut);
                    // Without the opaque preset it left.
                    self.instances[idx].0.refresh_candidates(&self.config, &self.library);
                }
            }
        }
        if let Some(palette) = palette {
            if let Response::Error { kind, message } =
                self.handle(Request::SetPalette { instance: Some(name), palette }, host)
            {
                return Err(HostError { kind, message });
            }
        }
        Ok(())
    }

    /// A see-through preset to show instead of the current one, when the
    /// instance has a picture under the visuals that an opaque preset would
    /// hide (unless the preset is pinned or opaque ones are allowed).
    fn see_through_choice(&mut self, idx: usize) -> Option<String> {
        let inst = &self.instances[idx].0;
        if inst.cfg.background_image.is_none() || inst.cfg.allow_opaque_presets || inst.cfg.preset.is_some() {
            return None;
        }
        if self.library.get(inst.preset()).is_none_or(|p| p.manifest.transparent) {
            return None;
        }
        let list = self.library.candidates(&self.config.playlist, &inst.cfg);
        let pick = (self.next_seed() >> 33) as usize;
        list.get(pick % list.len().max(1)).cloned()
    }

    /// Stop an instance. In `run` mode the process quits with its last instance.
    pub fn stop_instance(&mut self, name: &str, host: &mut dyn Host) -> bool {
        let Some(idx) = self.index_of(name) else {
            return false;
        };
        host.close(name);
        self.instances.remove(idx);
        tracing::info!("stopped instance {name:?}");
        self.bus.publish(Event::InstanceStopped { instance: name.to_owned() });
        if !self.opts.daemon && self.instances.is_empty() {
            self.request_quit(host);
        }
        true
    }

    /// An instance's surfaces went away on their own (window closed by the user).
    pub fn surfaces_closed(&mut self, name: &str, host: &mut dyn Host) {
        if self.stop_instance(name, host) {
            self.stopped_by_user.insert(name.to_owned());
        }
    }

    fn request_quit(&mut self, host: &mut dyn Host) {
        if !self.quit {
            self.quit = true;
            host.quit();
        }
    }

    /// Request shutdown (signal, Q key).
    pub fn shutdown(&mut self, host: &mut dyn Host) {
        self.request_quit(host);
    }

    // ----- per-tick logic -----------------------------------------------------

    /// Advance timers with the latest analysis. Returns `true` if any instance
    /// needs frames (not paused, occluded or idle).
    pub fn tick(&mut self, frame: &AudioFrame, dt: f32, now: Instant) -> bool {
        let f = frame.features;
        let mut active = false;
        for idx in 0..self.instances.len() {
            let inst = &mut self.instances[idx].0;
            if inst.paused || inst.occluded {
                inst.scheduler.observe(f.beat_count);
                continue;
            }
            inst.idle.update(f.silence, dt);
            if inst.idle.is_idle() {
                inst.scheduler.observe(f.beat_count);
                continue;
            }
            active = true;
            if inst.scheduler.tick(dt, f.beat_count) {
                if let Some(next) = inst.advance() {
                    let transition = TransitionKind::from_secs(self.config.render.transition_secs);
                    self.switch(idx, &next, transition);
                }
            }
        }
        if self.bus.wants_levels()
            && self.last_levels.is_none_or(|t| now.duration_since(t) >= LEVELS_INTERVAL)
        {
            self.last_levels = Some(now);
            self.bus.publish(Event::Levels {
                energy: f.energy,
                bass: f.bass,
                mid: f.mid,
                treble: f.treble,
                beat: f.beat,
            });
        }
        active
    }

    fn switch(&mut self, idx: usize, id: &str, transition: TransitionKind) {
        let inst = &mut self.instances[idx].0;
        inst.set_preset(id, transition, &self.config, &self.library);
        tracing::debug!("instance {:?}: preset {id:?}", inst.name());
        self.bus.publish(Event::PresetChanged { instance: inst.name().to_owned(), preset: id.to_owned() });
    }

    fn manual_transition(&self) -> TransitionKind {
        TransitionKind::from_secs(self.config.render.transition_secs.min(MANUAL_TRANSITION_MAX))
    }

    /// A renderer could not load `preset` for `instance` (shader error...).
    /// `showing` is what the renderer still shows (it keeps the previous
    /// preset on failure; empty if it never had one).
    ///
    /// * The previous version of the same preset is showing (a hot reload of
    ///   an edited shader failed): keep showing it; the next successful
    ///   reload picks up the fix.
    /// * Another preset is showing (`sonolux set broken`): go back to it and
    ///   drop the broken one from the rotation.
    /// * Nothing to fall back to: move on to the next preset, and come back
    ///   to a pinned one once a reload fixes it.
    pub fn preset_failed(&mut self, instance: &str, preset: &str, message: &str, showing: &str) {
        let Some(idx) = self.index_of(instance) else { return };
        if self.instances[idx].0.preset() != preset {
            return;
        }
        if showing == preset {
            tracing::error!(
                "instance {instance:?}: the new version of preset {preset:?} failed, \
                 still showing the previous one: {message}"
            );
            return;
        }
        tracing::error!("instance {instance:?}: preset {preset:?} failed: {message}");
        let library = self.library.clone();
        let inst = &mut self.instances[idx].0;
        if !showing.is_empty() && library.get(showing).is_some() {
            inst.revert_to(showing, preset, &self.config, &library);
            let name = library.get(preset).map_or(preset, |p| p.manifest.name.as_str());
            inst.show_osd(format!("Can't show {name}"), "The preset has an error; see the log", OSD_SECS);
            self.bus
                .publish(Event::PresetChanged { instance: instance.to_owned(), preset: showing.to_owned() });
        } else if let Some(next) = inst.reject_preset(preset) {
            self.switch(idx, &next, TransitionKind::Cut);
        }
    }

    /// Mark an instance as hidden behind a full-screen application.
    pub fn set_occluded(&mut self, name: &str, occluded: bool) {
        let enabled = self.config.render.pause_on_fullscreen_app;
        if let Some(inst) = self.instance_mut(name) {
            // An overlay stays visible over full-screen apps (where the
            // system allows it): pausing it would freeze the picture on screen.
            inst.occluded =
                occluded && enabled && inst.cfg.mode == Mode::Desktop && inst.cfg.layer != Layer::Overlay;
        }
    }

    /// Apply a key press on one of `name`'s surfaces.
    pub fn key_action(&mut self, name: &str, action: KeyAction) {
        let Some(idx) = self.index_of(name) else { return };
        let target = Some(name.to_owned());
        match action {
            KeyAction::Next => {
                let _ = self.handle_switch(&target, Instance::advance);
            }
            KeyAction::Previous => {
                let _ = self.handle_switch(&target, Instance::previous);
            }
            KeyAction::Random => {
                let _ = self.handle_switch(&target, Instance::random);
            }
            KeyAction::ToggleKeep => {
                let keep = !self.instances[idx].0.is_kept();
                let _ = self.keep(&target, keep);
                let inst = &mut self.instances[idx].0;
                if keep {
                    inst.show_osd("Kept", "The playlist leaves this one on (K to undo)", OSD_SECS);
                } else {
                    inst.show_osd("Playlist", "Visualizations change again", OSD_SECS);
                }
            }
            KeyAction::TogglePause => {
                let paused = !self.instances[idx].0.paused;
                self.set_paused(idx, paused);
                self.instances[idx].0.show_osd(if paused { "Paused" } else { "Playing" }, "", OSD_SECS);
            }
            KeyAction::Help => self.instances[idx].0.show_osd("Keys", KEY_HELP, 8.0),
            KeyAction::SensitivityUp | KeyAction::SensitivityDown => {
                let factor = if action == KeyAction::SensitivityUp { 1.15 } else { 1.0 / 1.15 };
                self.sensitivity =
                    (self.sensitivity * factor).clamp(SENSITIVITY_RANGE.0, SENSITIVITY_RANGE.1);
                self.sensitivity_serial += 1;
                let text = format!("Sensitivity {:.2}\u{d7}", self.sensitivity);
                self.instances[idx].0.show_osd(text, "\u{2191}/\u{2193} to adjust", OSD_SECS);
            }
        }
    }

    fn set_opacity(&mut self, idx: usize, opacity: f32) {
        let inst = &mut self.instances[idx].0;
        if inst.opacity != opacity {
            inst.opacity = opacity;
            self.bus.publish(Event::OpacityChanged { instance: inst.name().to_owned(), opacity });
        }
    }

    fn set_paused(&mut self, idx: usize, paused: bool) {
        let inst = &mut self.instances[idx].0;
        if inst.paused != paused {
            inst.paused = paused;
            if !paused {
                inst.idle.wake();
            }
            self.bus.publish(Event::PausedChanged { instance: inst.name().to_owned(), paused });
        }
    }

    // ----- reloads ------------------------------------------------------------

    /// Re-scan preset directories.
    pub fn reload_presets(&mut self) {
        let library = load_library(&self.opts.user_preset_dirs);
        for e in library.errors() {
            tracing::warn!("preset error: {e}");
        }
        self.library = Arc::new(library);
        self.library_serial += 1;
        for idx in 0..self.instances.len() {
            let inst = &mut self.instances[idx].0;
            // A pinned preset that failed earlier gets another chance.
            let retry = inst.cfg.preset.clone().filter(|p| {
                inst.preset() != p
                    && inst.failed_pinned() == Some(p.as_str())
                    && self.library.get(p).is_some()
            });
            match retry.or_else(|| inst.refresh_candidates(&self.config, &self.library)) {
                Some(next) => self.switch(idx, &next, TransitionKind::Cut),
                None => inst.reload_preset(&self.config, &self.library),
            }
        }
        tracing::info!("reloaded {} presets", self.library.len());
    }

    /// Re-read the config file and the presets, and apply them. Returns the
    /// keys whose new value needs a restart (also logged).
    pub fn reload_config(&mut self, host: &mut dyn Host) -> Result<Vec<String>, String> {
        let restart_needed = self.read_config(host)?;
        self.reload_presets();
        self.bus.publish(Event::ConfigReloaded);
        Ok(restart_needed)
    }

    /// Re-read the config file only ([`Request::SyncConfig`]): nothing that
    /// is on screen starts again.
    fn sync_config(&mut self, host: &mut dyn Host) -> Result<Vec<String>, String> {
        let restart_needed = self.read_config(host)?;
        for idx in 0..self.instances.len() {
            let inst = &mut self.instances[idx].0;
            match inst.refresh_candidates(&self.config, &self.library) {
                Some(next) => self.switch(idx, &next, TransitionKind::Cut),
                None => inst.refresh_params(&self.config, &self.library),
            }
        }
        self.bus.publish(Event::ConfigReloaded);
        Ok(restart_needed)
    }

    fn read_config(&mut self, host: &mut dyn Host) -> Result<Vec<String>, String> {
        let mut cfg = Config::load(&self.opts.config_path).map_err(|e| e.to_string())?;
        self.opts.overrides.apply(&mut cfg);
        let old = std::mem::replace(&mut self.config, cfg);
        self.config_serial += 1;
        let restart_needed = host.restart_needed(&old.render, &self.config.render);
        if !restart_needed.is_empty() {
            tracing::warn!(
                "config reloaded; {} take effect after a restart of the daemon",
                restart_needed.join(", ")
            );
        }
        if !self.config.render.pause_on_fullscreen_app {
            for (inst, _) in &mut self.instances {
                inst.occluded = false;
            }
        }
        if old.analysis.sensitivity != self.config.analysis.sensitivity {
            self.sensitivity = self.config.analysis.sensitivity;
            self.sensitivity_serial += 1;
        }
        if old.usage != self.config.usage {
            let file = self.opts.save_usage.then(|| history_file(&self.config.usage)).flatten();
            self.usage.set_file(file, !self.config.usage.history);
        }
        if old.render.palette != self.config.render.palette {
            let palette = self.config.render.palette.clone();
            for (inst, _) in self.instances.iter_mut().filter(|(i, _)| i.cfg.palette.is_none()) {
                inst.set_palette(&palette);
                let instance = inst.name().to_owned();
                self.bus.publish(Event::PaletteChanged { instance, palette: palette.clone() });
            }
        }
        if self.opts.daemon {
            self.sync_config_instances(host);
        }
        Ok(restart_needed)
    }

    /// Daemon: make running config instances match the new config.
    fn sync_config_instances(&mut self, host: &mut dyn Host) {
        let wanted = self.config.effective_instances();
        let running: Vec<(String, Origin)> =
            self.instances.iter().map(|(i, o)| (i.name().to_owned(), *o)).collect();
        for (name, origin) in running {
            if origin != Origin::Config {
                continue;
            }
            match wanted.iter().find(|w| w.name == name) {
                None => {
                    self.stop_instance(&name, host);
                }
                Some(new_cfg) => {
                    let Some(idx) = self.index_of(&name) else { continue };
                    let old = self.instances[idx].0.cfg.clone();
                    // A layer chosen this session wins over the file, unless
                    // the file's layer was edited since.
                    let mut new_cfg = new_cfg.clone();
                    new_cfg.layer = self.instances[idx].0.layer_after_reload(new_cfg.layer);
                    new_cfg.preset = self.instances[idx].0.preset_after_reload(new_cfg.preset.take());
                    if let Err(e) = self.reopen_if_needed(idx, &old, &new_cfg, host) {
                        tracing::error!("instance {name:?}: {}", e.message);
                    }
                    self.apply_settings(idx, &old, &new_cfg);
                }
            }
        }
        for cfg in wanted {
            if cfg.autostart
                && self.index_of(&cfg.name).is_none()
                && !self.stopped_by_user.contains(&cfg.name)
            {
                let name = cfg.name.clone();
                if let Err(e) = self.start_instance(cfg, Origin::Config, host) {
                    tracing::error!("cannot start instance {name:?}: {}", e.message);
                }
            }
        }
    }

    // ----- IPC ----------------------------------------------------------------

    /// Indices of the instances a request targets.
    fn targets(&self, instance: &Option<String>) -> Result<Vec<usize>, HostError> {
        let not_found = |message: String| HostError { kind: ErrorKind::NotFound, message };
        match instance {
            Some(name) => self.index_of(name).map(|i| vec![i]).ok_or_else(|| {
                let running: Vec<&str> = self.instances().map(Instance::name).collect();
                not_found(if running.is_empty() {
                    format!("no instance named {name:?} (none are running)")
                } else {
                    format!("no instance named {name:?} (running: {})", running.join(", "))
                })
            }),
            None if self.instances.is_empty() => Err(not_found(
                "no visualizer is running; start one with `sonolux start desktop` or `sonolux fullscreen`"
                    .into(),
            )),
            None => Ok((0..self.instances.len()).collect()),
        }
    }

    fn handle_switch(
        &mut self,
        instance: &Option<String>,
        pick: fn(&mut Instance) -> Option<String>,
    ) -> Response {
        let targets = match self.targets(instance) {
            Ok(t) => t,
            Err(e) => return error(e.kind, e.message),
        };
        let transition = self.manual_transition();
        let mut switched = false;
        for idx in targets {
            if let Some(next) = pick(&mut self.instances[idx].0) {
                self.instances[idx].0.idle.wake();
                self.instances[idx].0.keep_choice(&next, &self.config);
                self.switch(idx, &next, transition);
                switched = true;
            }
        }
        if switched {
            Response::Ok
        } else {
            error(ErrorKind::NotFound, "no presets available for this instance")
        }
    }

    /// `sonolux keep`: keep the visualization each target shows now, or
    /// let the playlist rotate again.
    fn keep(&mut self, instance: &Option<String>, keep: bool) -> Response {
        let targets = match self.targets(instance) {
            Ok(t) => t,
            Err(e) => return error(e.kind, e.message),
        };
        for idx in targets {
            let inst = &mut self.instances[idx].0;
            let id = keep.then(|| inst.preset().to_owned()).filter(|p| !p.is_empty());
            if keep && id.is_none() {
                continue; // nothing shown yet (no presets): nothing to keep
            }
            if !inst.set_kept(id, &self.config) {
                continue;
            }
            tracing::debug!("instance {:?}: {}", inst.name(), if keep { "kept" } else { "rotates again" });
            // Rotating again over a picture: an opaque preset gives way.
            if !keep {
                if let Some(p) = self.see_through_choice(idx) {
                    self.switch(idx, &p, TransitionKind::Cut);
                }
            }
        }
        Response::Ok
    }

    fn unique_name(&self, base: &str) -> String {
        if self.index_of(base).is_none() {
            return base.to_owned();
        }
        (2..).map(|n| format!("{base}-{n}")).find(|n| self.index_of(n).is_none()).unwrap_or_default()
    }

    /// Answer one IPC request.
    pub fn handle(&mut self, request: Request, host: &mut dyn Host) -> Response {
        match request {
            Request::Ping => Response::Pong { version: sonolux_core::VERSION.into() },
            Request::Status => Response::Status(self.status()),
            Request::Usage => {
                let software = self.graphics.as_ref().is_some_and(|g| g.software);
                Response::Usage(Box::new(self.usage.report(software)))
            }
            Request::ListPresets => Response::Presets(PresetInfo::list(&self.library)),
            Request::ListPalettes => Response::Palettes(self.palettes()),
            Request::ListInstances => Response::Instances(self.instance_statuses()),
            Request::ListOutputs => match host.outputs() {
                Ok(outputs) => Response::Outputs(outputs),
                Err(e) => error(e.kind, e.message),
            },
            Request::SetPreset { instance, preset } => {
                let Some(found) = self.library.get(&preset).cloned() else {
                    let hint = self
                        .library
                        .ids()
                        .find(|id| id.eq_ignore_ascii_case(&preset))
                        .map_or_else(String::new, |id| format!("; did you mean {id:?}?"));
                    return error(
                        ErrorKind::NotFound,
                        format!("unknown preset {preset:?}{hint}; see `sonolux list presets`"),
                    );
                };
                let targets = match self.targets(&instance) {
                    Ok(t) => t,
                    Err(e) => return error(e.kind, e.message),
                };
                // Desktop layers refuse presets that are not desktop-ready;
                // without --instance, the other instances still switch.
                let (allowed, refused): (Vec<usize>, Vec<usize>) =
                    targets.into_iter().partition(|&i| self.instances[i].0.accepts(&found));
                if allowed.is_empty() {
                    let names: Vec<&str> = refused.iter().map(|&i| self.instances[i].0.name()).collect();
                    return error(
                        ErrorKind::Unsupported,
                        format!(
                            "{:?} is not desktop-ready: it has an opaque background and would cover the \
                             desktop of {}. Open it with `sonolux fullscreen --preset {preset}`, or set \
                             allow_opaque_presets = true for that instance",
                            found.manifest.name,
                            names.join(", ")
                        ),
                    );
                }
                let transition = self.manual_transition();
                for idx in allowed {
                    self.instances[idx].0.idle.wake();
                    self.instances[idx].0.keep_choice(&preset, &self.config);
                    self.switch(idx, &preset, transition);
                }
                Response::Ok
            }
            Request::Keep { instance, keep } => self.keep(&instance, keep),
            Request::Next { instance } => self.handle_switch(&instance, Instance::advance),
            Request::Previous { instance } => self.handle_switch(&instance, Instance::previous),
            Request::Random { instance } => self.handle_switch(&instance, Instance::random),
            Request::SetParam { instance, name, value } => self.set_param(&instance, &name, &value),
            Request::SetPalette { instance, palette } => {
                let choice = match palette.parse::<PaletteChoice>() {
                    Ok(c) => c,
                    Err(e) => return error(ErrorKind::InvalidArgument, e),
                };
                if let Err(e) = choice.check(&self.library) {
                    return error(ErrorKind::NotFound, e);
                }
                let targets = match self.targets(&instance) {
                    Ok(t) => t,
                    Err(e) => return error(e.kind, e.message),
                };
                // Store the canonical spelling ("#FF8800 " becomes "#ff8800").
                let palette = choice.to_string();
                for idx in targets {
                    let inst = &mut self.instances[idx].0;
                    inst.set_palette(&palette);
                    let instance = inst.name().to_owned();
                    self.bus.publish(Event::PaletteChanged { instance, palette: palette.clone() });
                }
                Response::Ok
            }
            Request::Pause { instance } => self.pause_request(&instance, Some(true)),
            Request::Resume { instance } => self.pause_request(&instance, Some(false)),
            Request::TogglePause { instance } => self.pause_request(&instance, None),
            Request::SetOpacity { instance, opacity } => {
                if !(0.0..=1.0).contains(&opacity) {
                    return error(ErrorKind::InvalidArgument, "opacity must be between 0 and 1");
                }
                let targets = match self.targets(&instance) {
                    Ok(t) => t,
                    Err(e) => return error(e.kind, e.message),
                };
                for idx in targets {
                    self.set_opacity(idx, opacity);
                }
                Response::Ok
            }
            Request::SetLayer { instance, layer } => self.set_layer(&instance, layer, host),
            Request::SetBackground { instance, image, fit } => self.set_background(&instance, image, fit),
            // Streams are rendered by the platform glue, which handles this
            // request itself; without it there is nothing to stream with.
            Request::OpenStream { .. } => {
                error(ErrorKind::Unsupported, "this visualizer cannot stream (it has no display)")
            }
            Request::StartInstance { instance } => match self.start(instance, host) {
                Ok(()) => Response::Ok,
                Err(e) => error(e.kind, e.message),
            },
            Request::UpdateInstance { instance, saved } => self.update_instance(instance, saved, host),
            Request::StopInstance { name } => {
                if self.stop_instance(&name, host) {
                    self.stopped_by_user.insert(name);
                    Response::Ok
                } else {
                    error(ErrorKind::NotFound, format!("no instance named {name:?}"))
                }
            }
            Request::OpenFullscreen { output, preset } => {
                if let Some(p) = preset.as_deref().filter(|p| self.library.get(p).is_none()) {
                    return error(ErrorKind::NotFound, format!("unknown preset {p:?}"));
                }
                let cfg = InstanceConfig {
                    name: self.unique_name("fullscreen"),
                    mode: Mode::Fullscreen,
                    output: output.unwrap_or_else(|| "primary".into()),
                    preset,
                    autostart: false,
                    ..InstanceConfig::default()
                };
                match self.start_instance(cfg, Origin::AdHoc, host) {
                    Ok(()) => Response::Ok,
                    Err(e) => error(e.kind, e.message),
                }
            }
            Request::ReloadConfig => match self.reload_config(host) {
                Ok(restart_needed) => Response::Reloaded { restart_needed },
                Err(e) => error(ErrorKind::InvalidArgument, e),
            },
            Request::SyncConfig => match self.sync_config(host) {
                Ok(restart_needed) => Response::Reloaded { restart_needed },
                Err(e) => error(ErrorKind::InvalidArgument, e),
            },
            Request::ReloadPresets => {
                self.reload_presets();
                Response::Ok
            }
            // Subscriptions are handled by the IPC server itself.
            Request::Subscribe { .. } => Response::Ok,
            Request::Quit => {
                tracing::info!("quit requested over IPC");
                self.request_quit(host);
                Response::Ok
            }
        }
    }

    fn set_param(&mut self, instance: &Option<String>, name: &str, value: &ParamValue) -> Response {
        let targets = match self.targets(instance) {
            Ok(t) => t,
            Err(e) => return error(e.kind, e.message),
        };
        let mut applied = 0;
        let mut last_err = None;
        for idx in targets {
            let inst = &mut self.instances[idx].0;
            let Some(preset) = self.library.get(inst.preset()) else { continue };
            let Some(spec) = preset.param(name) else {
                let known: Vec<&str> = preset.manifest.params.iter().map(|p| p.id.as_str()).collect();
                last_err = Some(error(
                    ErrorKind::NotFound,
                    if known.is_empty() {
                        format!("preset {:?} has no parameters", preset.id())
                    } else {
                        format!(
                            "preset {:?} has no parameter {name:?} (has: {})",
                            preset.id(),
                            known.join(", ")
                        )
                    },
                ));
                continue;
            };
            match spec.coerce(value) {
                Ok(v) => {
                    inst.set_param(name, v.clone());
                    let instance = inst.name().to_owned();
                    self.bus.publish(Event::ParamChanged { instance, name: name.to_owned(), value: v });
                    applied += 1;
                }
                Err(e) => last_err = Some(error(ErrorKind::InvalidArgument, e)),
            }
        }
        match (applied, last_err) {
            (0, Some(e)) => e,
            (0, None) => error(ErrorKind::NotFound, "no preset is active"),
            _ => Response::Ok,
        }
    }

    fn pause_request(&mut self, instance: &Option<String>, paused: Option<bool>) -> Response {
        let targets = match self.targets(instance) {
            Ok(t) => t,
            Err(e) => return error(e.kind, e.message),
        };
        // Toggling several instances in different states: pause all if any runs.
        let new = paused.unwrap_or_else(|| targets.iter().any(|&i| !self.instances[i].0.paused));
        for idx in targets {
            self.set_paused(idx, new);
        }
        Response::Ok
    }

    fn palettes(&self) -> Vec<PaletteInfo> {
        self.library.palettes().map(PaletteInfo::from_palette).collect()
    }

    fn instance_statuses(&self) -> Vec<InstanceStatus> {
        let now = Instant::now();
        self.instances().map(|i| i.status(&self.library, now)).collect()
    }

    /// Set or remove instances' background image (this session only; the
    /// renderers load it on their next frame).
    fn set_background(
        &mut self,
        instance: &Option<String>,
        image: Option<String>,
        fit: Option<sonolux_core::config::BackgroundFit>,
    ) -> Response {
        if image.as_deref().is_some_and(|i| i.trim().is_empty()) {
            return error(ErrorKind::InvalidArgument, "the image path is empty");
        }
        let targets = match self.targets(instance) {
            Ok(t) => t,
            Err(e) => return error(e.kind, e.message),
        };
        for idx in targets {
            let inst = &mut self.instances[idx].0;
            inst.background_error = None;
            let had_picture = inst.cfg.background_image.is_some();
            inst.cfg.background_image.clone_from(&image);
            if let Some(fit) = fit {
                inst.cfg.background_fit = fit;
            }
            // With a picture the rotation keeps to see-through presets.
            if had_picture != image.is_some() {
                let gone = inst.refresh_candidates(&self.config, &self.library);
                if let Some(p) = gone.or_else(|| self.see_through_choice(idx)) {
                    self.switch(idx, &p, TransitionKind::Cut);
                    // Without the opaque preset it left.
                    self.instances[idx].0.refresh_candidates(&self.config, &self.library);
                }
            }
        }
        Response::Ok
    }

    /// Move desktop-mode instances to `layer`: recreate their surfaces
    /// there and remember the choice over the config's.
    fn set_layer(&mut self, instance: &Option<String>, layer: Layer, host: &mut dyn Host) -> Response {
        let targets = match self.targets(instance) {
            Ok(t) => t,
            Err(e) => return error(e.kind, e.message),
        };
        let desktop: Vec<usize> =
            targets.into_iter().filter(|i| self.instances[*i].0.cfg.mode == Mode::Desktop).collect();
        if desktop.is_empty() {
            let message = match instance {
                Some(name) => format!("{name:?} is a window: windows and full screen stack like any window"),
                None => {
                    "no desktop visualizer is running (windows and full screen stack like any window)".into()
                }
            };
            return error(ErrorKind::Unsupported, message);
        }
        let file_layers: Vec<(String, Layer)> =
            self.config.effective_instances().into_iter().map(|c| (c.name, c.layer)).collect();
        let mut failures = Vec::new();
        for idx in desktop {
            let inst = &mut self.instances[idx].0;
            let file = file_layers.iter().find(|(n, _)| n == inst.name()).map(|(_, l)| *l);
            // Remember the choice over the file's (for a reload), unless it
            // is what the file says anyway.
            if inst.layer_override.is_none() {
                inst.config_layer = file;
            }
            inst.layer_override = if inst.config_layer == Some(layer) { None } else { Some(layer) };
            if inst.layer_override.is_none() {
                inst.config_layer = None;
            }
            if inst.cfg.layer == layer {
                continue;
            }
            inst.cfg.layer = layer;
            let (name, cfg) = (inst.name().to_owned(), inst.cfg.clone());
            tracing::info!("instance {name:?}: now {}", layer.describe());
            host.close(&name);
            // Keep going through the other instances whatever happens here.
            let outputs = match host.open(&cfg) {
                Ok(outputs) => outputs,
                // Its monitor is unplugged: it comes back there with it.
                Err(e) if e.kind == ErrorKind::NotFound => Vec::new(),
                Err(e) => {
                    tracing::error!("instance {name:?}: {}", e.message);
                    failures.push(format!("{name}: {}", e.message));
                    Vec::new()
                }
            };
            self.instances[idx].0.outputs = outputs;
        }
        if failures.is_empty() {
            Response::Ok
        } else {
            error(ErrorKind::Internal, failures.join("; "))
        }
    }

    /// Full status report.
    pub fn status(&self) -> StatusInfo {
        StatusInfo {
            version: sonolux_core::VERSION.into(),
            pid: std::process::id(),
            uptime_secs: self.started.elapsed().as_secs(),
            audio_backend: self.audio.backend.clone(),
            audio_device: self.audio.device.clone(),
            audio_state: self.audio.state.clone(),
            platform: self.opts.platform.clone(),
            compositor: self.opts.compositor.clone(),
            graphics: self.graphics.clone().map(Box::new),
            instances: self.instance_statuses(),
        }
    }
}

/// Fields whose change requires recreating an instance's surfaces.
fn needs_new_surfaces(old: &InstanceConfig, new: &InstanceConfig) -> bool {
    old.mode != new.mode
        || old.output != new.output
        || old.layer != new.layer
        || old.anchor != new.anchor
        || old.width != new.width
        || old.height != new.height
        || old.margin != new.margin
        || old.click_through != new.click_through
        || old.x11_window_type != new.x11_window_type
}

/// Built-in presets plus user directories.
pub fn load_library(user_dirs: &[PathBuf]) -> PresetLibrary {
    PresetLibrary::load(user_dirs)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sonolux_core::config::PlaylistConfig;
    use sonolux_core::preset::{Preset, PresetOrigin};
    use std::collections::BTreeMap;

    /// A host that records calls.
    #[derive(Debug, Default)]
    pub struct FakeHost {
        pub opened: Vec<String>,
        pub closed: Vec<String>,
        pub quit: bool,
        pub fail_open: bool,
    }

    impl Host for FakeHost {
        fn outputs(&mut self) -> Result<Vec<OutputInfo>, HostError> {
            Ok(vec![OutputInfo {
                name: "TEST-1".into(),
                description: "Test".into(),
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                scale: 1.0,
                refresh_mhz: 60_000,
                primary: true,
            }])
        }
        fn open(&mut self, instance: &InstanceConfig) -> Result<Vec<String>, HostError> {
            if self.fail_open {
                return Err(HostError::unsupported("no layer-shell"));
            }
            self.opened.push(instance.name.clone());
            Ok(vec!["TEST-1".into()])
        }
        fn close(&mut self, name: &str) {
            self.closed.push(name.to_owned());
        }
        fn quit(&mut self) {
            self.quit = true;
        }
        fn restart_needed(&self, old: &RenderConfig, new: &RenderConfig) -> Vec<String> {
            if old.vsync == new.vsync {
                Vec::new()
            } else {
                vec!["render.vsync".into()]
            }
        }
    }

    fn preset(id: &str, transparent: bool) -> Preset {
        let manifest = format!(
            r#"
            id = "{id}"
            name = "{id} name"
            description = "test"
            transparent = {transparent}
            [[param]]
            id = "speed"
            label = "Speed"
            kind = "float"
            default = 1.0
            min = 0.0
            max = 2.0
            [[pass]]
            fragment = "main.frag"
            "#
        );
        let files = BTreeMap::from([("main.frag".to_owned(), "void main(){}".to_owned())]);
        Preset::from_parts(id, &manifest, files, PresetOrigin::Builtin).unwrap()
    }

    pub fn library() -> Arc<PresetLibrary> {
        let mut lib = PresetLibrary::empty();
        for (id, t) in [("bars", true), ("wave", true), ("radial", true), ("tunnel", false)] {
            lib.insert(preset(id, t));
        }
        lib.insert_palette(sonolux_core::palette::Palette::even(
            "fire",
            "Fire",
            &[sonolux_core::palette::Rgb([0.0; 3]), sonolux_core::palette::Rgb([1.0; 3])],
        ));
        Arc::new(lib)
    }

    pub(crate) fn state_with(config: Config, daemon: bool) -> AppState {
        let opts = StateOptions {
            config_path: PathBuf::from("/nonexistent/sonolux-test.toml"),
            user_preset_dirs: vec![],
            daemon,
            overrides: ConfigOverrides::default(),
            platform: "test".into(),
            compositor: "none".into(),
            save_usage: false,
        };
        AppState::new(config, library(), opts, EventBus::new())
    }

    pub(crate) fn config() -> Config {
        Config {
            playlist: PlaylistConfig {
                shuffle: false,
                duration_secs: 10.0,
                switch_on_beat: false,
                ..Default::default()
            },
            ..Config::default()
        }
    }

    fn daemon() -> (AppState, FakeHost) {
        let mut host = FakeHost::default();
        let mut state = state_with(config(), true);
        state.start_configured(&mut host);
        (state, host)
    }

    fn preset_of(state: &AppState, name: &str) -> String {
        state.instance(name).unwrap().preset().to_owned()
    }

    #[test]
    fn a_restart_brings_instances_back_as_they_were() {
        let (mut state, mut host) = daemon();
        let window = InstanceConfig { name: "win".into(), mode: Mode::Window, ..InstanceConfig::default() };
        state.start(window, &mut host).unwrap();
        let desktop = || Some("desktop".to_owned());
        for request in [
            Request::SetPreset { instance: desktop(), preset: "wave".into() },
            Request::SetParam { instance: desktop(), name: "speed".into(), value: ParamValue::Float(1.5) },
            Request::SetPalette { instance: desktop(), palette: "fire".into() },
            Request::SetOpacity { instance: desktop(), opacity: 0.4 },
            Request::Pause { instance: Some("win".into()) },
        ] {
            assert_eq!(state.handle(request, &mut host), Response::Ok);
        }
        let (snapshots, stopped) = state.snapshot();

        // A fresh process, as after the restart.
        let mut host = FakeHost::default();
        let mut fresh = state_with(config(), true);
        fresh.restore(&snapshots, &stopped, &mut host);
        assert_eq!(host.opened, vec!["desktop", "win"]);
        let d = fresh.instance("desktop").unwrap();
        assert_eq!((d.preset(), d.palette(), d.opacity), ("wave", "fire", 0.4));
        assert_eq!(d.param_overrides().get("speed"), Some(&ParamValue::Float(1.5)));
        assert!(!d.paused);
        assert!(fresh.instance("win").unwrap().paused);
        // The desktop layer is still the configured one, the window ad hoc.
        let (again, _) = fresh.snapshot();
        assert!(again[0].from_config && !again[1].from_config);
    }

    #[test]
    fn daemon_starts_default_desktop_instance_with_transparent_presets() {
        let (state, host) = daemon();
        assert_eq!(host.opened, vec!["desktop"]);
        let inst = state.instance("desktop").unwrap();
        assert_eq!(inst.rotation(), ["bars", "radial", "wave"]);
        assert_eq!(inst.preset(), "bars");
    }

    #[test]
    fn next_prev_random_and_set() {
        let (mut state, mut host) = daemon();
        assert_eq!(state.handle(Request::Next { instance: None }, &mut host), Response::Ok);
        assert_eq!(preset_of(&state, "desktop"), "radial");
        state.handle(Request::Previous { instance: None }, &mut host);
        assert_eq!(preset_of(&state, "desktop"), "bars");
        state.handle(Request::Random { instance: None }, &mut host);
        assert_ne!(preset_of(&state, "desktop"), "bars");
        // "tunnel" is opaque: the desktop layer refuses it (QA 8)...
        let before = preset_of(&state, "desktop");
        let r = state.handle(Request::SetPreset { instance: None, preset: "tunnel".into() }, &mut host);
        assert!(
            matches!(&r, Response::Error { kind: ErrorKind::Unsupported, message } if message.contains("desktop-ready")),
            "{r:?}"
        );
        assert_eq!(preset_of(&state, "desktop"), before);
        // ...unless the instance allows opaque presets.
        state.instance_mut("desktop").unwrap().cfg.allow_opaque_presets = true;
        let r = state.handle(Request::SetPreset { instance: None, preset: "tunnel".into() }, &mut host);
        assert_eq!(r, Response::Ok);
        assert_eq!(preset_of(&state, "desktop"), "tunnel");
        let r = state.handle(Request::SetPreset { instance: None, preset: "nope".into() }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::NotFound, .. }));
        let r = state.handle(Request::Next { instance: Some("ghost".into()) }, &mut host);
        assert!(
            matches!(r, Response::Error { kind: ErrorKind::NotFound, ref message } if message.contains("desktop"))
        );
    }

    #[test]
    fn switches_publish_events() {
        let (mut state, mut host) = daemon();
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        state.bus().subscribe(1, tx, false);
        state.handle(Request::Next { instance: None }, &mut host);
        let line = rx.try_recv().unwrap();
        let text = std::str::from_utf8(&line).unwrap();
        assert!(text.contains("preset_changed") && text.contains("radial"), "{text}");
    }

    #[test]
    fn palette_opacity_and_param_changes_are_published() {
        let (mut state, mut host) = daemon();
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        state.bus().subscribe(1, tx, false);
        state.handle(Request::SetPalette { instance: None, palette: "fire".into() }, &mut host);
        state.handle(Request::SetOpacity { instance: None, opacity: 0.5 }, &mut host);
        state.handle(Request::SetOpacity { instance: None, opacity: 0.5 }, &mut host); // unchanged
        state.handle(
            Request::SetParam { instance: None, name: "speed".into(), value: ParamValue::Int(9) },
            &mut host,
        );
        let events: Vec<Event> = rx
            .try_iter()
            .map(|line| {
                serde_json::from_slice::<sonolux_core::ipc::ServerMessage>(&line).unwrap().event.unwrap()
            })
            .collect();
        assert_eq!(
            events,
            [
                Event::PaletteChanged { instance: "desktop".into(), palette: "fire".into() },
                Event::OpacityChanged { instance: "desktop".into(), opacity: 0.5 },
                Event::ParamChanged {
                    instance: "desktop".into(),
                    name: "speed".into(),
                    value: ParamValue::Float(2.0)
                },
            ]
        );
    }

    #[test]
    fn params_are_validated_coerced_and_kept_per_preset() {
        let (mut state, mut host) = daemon();
        let r = state.handle(
            Request::SetParam { instance: None, name: "speed".into(), value: ParamValue::Int(5) },
            &mut host,
        );
        assert_eq!(r, Response::Ok);
        let inst = state.instance("desktop").unwrap();
        assert_eq!(inst.param_overrides()["speed"], ParamValue::Float(2.0));
        let r = state.handle(
            Request::SetParam { instance: None, name: "warp".into(), value: ParamValue::Int(1) },
            &mut host,
        );
        assert!(
            matches!(r, Response::Error { kind: ErrorKind::NotFound, ref message } if message.contains("speed"))
        );
        let r = state.handle(
            Request::SetParam { instance: None, name: "speed".into(), value: ParamValue::Text("x".into()) },
            &mut host,
        );
        assert!(matches!(r, Response::Error { kind: ErrorKind::InvalidArgument, .. }));
        // Switching away and back keeps the session value.
        state.handle(Request::Next { instance: None }, &mut host);
        assert!(state.instance("desktop").unwrap().param_overrides().is_empty());
        state.handle(Request::Previous { instance: None }, &mut host);
        assert_eq!(state.instance("desktop").unwrap().param_overrides()["speed"], ParamValue::Float(2.0));
    }

    #[test]
    fn config_param_overrides_apply() {
        let mut cfg = config();
        cfg.presets.insert("bars".into(), BTreeMap::from([("speed".to_owned(), ParamValue::Float(0.5))]));
        let mut state = state_with(cfg, true);
        let mut host = FakeHost::default();
        state.start_configured(&mut host);
        let st = state.status();
        assert_eq!(st.instances[0].params, vec![("speed".to_owned(), ParamValue::Float(0.5))]);
    }

    #[test]
    fn palette_opacity_pause() {
        let (mut state, mut host) = daemon();
        assert_eq!(
            state.handle(Request::SetPalette { instance: None, palette: "fire".into() }, &mut host),
            Response::Ok
        );
        assert_eq!(state.instance("desktop").unwrap().palette(), "fire");
        assert!(matches!(
            state.handle(Request::SetPalette { instance: None, palette: "nope".into() }, &mut host),
            Response::Error { kind: ErrorKind::NotFound, .. }
        ));
        // Colours work over IPC exactly as in the config and `render --palette`.
        assert_eq!(
            state.handle(Request::SetPalette { instance: None, palette: "#FF8800".into() }, &mut host),
            Response::Ok
        );
        assert_eq!(state.instance("desktop").unwrap().palette(), "#ff8800");
        assert!(matches!(
            state.handle(Request::SetPalette { instance: None, palette: "#ff88".into() }, &mut host),
            Response::Error { kind: ErrorKind::InvalidArgument, .. }
        ));
        assert!(matches!(
            state.handle(Request::SetOpacity { instance: None, opacity: 2.0 }, &mut host),
            Response::Error { kind: ErrorKind::InvalidArgument, .. }
        ));
        state.handle(Request::SetOpacity { instance: None, opacity: 0.5 }, &mut host);
        assert_eq!(state.instance("desktop").unwrap().effective_opacity(), 0.5);
        state.handle(Request::TogglePause { instance: None }, &mut host);
        assert!(state.instance("desktop").unwrap().paused);
        state.handle(Request::TogglePause { instance: None }, &mut host);
        assert!(!state.instance("desktop").unwrap().paused);
        state.handle(Request::Pause { instance: Some("desktop".into()) }, &mut host);
        assert!(state.status().instances[0].paused);
    }

    #[test]
    fn instances_start_and_stop() {
        let (mut state, mut host) = daemon();
        let r =
            state.handle(Request::OpenFullscreen { output: None, preset: Some("tunnel".into()) }, &mut host);
        assert_eq!(r, Response::Ok);
        let fs = state.instance("fullscreen").unwrap();
        assert_eq!(fs.preset(), "tunnel");
        assert_eq!(fs.cfg.output, "primary");
        // Opaque presets are allowed outside desktop mode.
        assert!(fs.rotation().contains(&"tunnel".to_owned()));
        state.handle(Request::OpenFullscreen { output: None, preset: None }, &mut host);
        assert!(state.instance("fullscreen-2").is_some());
        let dup = state.handle(Request::StartInstance { instance: InstanceConfig::default() }, &mut host);
        assert!(matches!(dup, Response::Error { kind: ErrorKind::InvalidArgument, .. }));
        assert_eq!(
            state.handle(Request::StopInstance { name: "fullscreen".into() }, &mut host),
            Response::Ok
        );
        assert_eq!(host.closed, vec!["fullscreen"]);
        assert!(matches!(
            state.handle(Request::StopInstance { name: "fullscreen".into() }, &mut host),
            Response::Error { kind: ErrorKind::NotFound, .. }
        ));
        // Daemons survive with zero instances.
        state.handle(Request::StopInstance { name: "desktop".into() }, &mut host);
        state.handle(Request::StopInstance { name: "fullscreen-2".into() }, &mut host);
        assert!(!host.quit);
        assert!(matches!(state.handle(Request::Next { instance: None }, &mut host), Response::Error { .. }));
    }

    #[test]
    fn started_instances_are_validated_like_config_ones() {
        let (mut state, mut host) = daemon();
        for bad in [
            InstanceConfig { name: "\u{1b}[31mred".into(), ..InstanceConfig::default() },
            InstanceConfig { name: "two words".into(), ..InstanceConfig::default() },
            InstanceConfig { name: "x".into(), opacity: f32::NAN, ..InstanceConfig::default() },
            InstanceConfig { name: "y".into(), margin: [0, 0, i32::MAX, 0], ..InstanceConfig::default() },
        ] {
            let r = state.handle(Request::StartInstance { instance: bad }, &mut host);
            assert!(matches!(r, Response::Error { kind: ErrorKind::InvalidArgument, .. }), "{r:?}");
        }
        assert_eq!(host.opened, vec!["desktop"], "nothing else was opened");
    }

    /// Run `secs` of loud audio through the playlist clock.
    fn play(state: &mut AppState, secs: f32) {
        let mut frame = AudioFrame::silent();
        frame.features.silence = 0.0;
        let t0 = Instant::now();
        let dt = 1.0 / 30.0;
        for i in 0..(secs / dt) as usize {
            state.tick(&frame, dt, t0 + Duration::from_secs_f32(i as f32 * dt));
        }
    }

    fn kept(state: &AppState, name: &str) -> bool {
        state.instance(name).unwrap().status(state.library(), Instant::now()).kept
    }

    #[test]
    fn keys_do_what_the_help_and_the_manual_say() {
        use sonolux_platform::Key;
        for (keys, action, help, manual) in [
            (&[Key::Left][..], KeyAction::Previous, "previous", "`Left`"),
            (&[Key::Right, Key::N], KeyAction::Next, "(N: next)", "`N`"),
            (&[Key::R], KeyAction::Random, "R    random", "`R`"),
            (&[Key::Space, Key::P], KeyAction::TogglePause, "Space or P    pause", "`Space` or `P`"),
            (&[Key::K], KeyAction::ToggleKeep, "K    keep", "`K`"),
            (&[Key::H], KeyAction::Help, "H    show", "`H`"),
            (&[Key::Up], KeyAction::SensitivityUp, "sensitivity", "`Up`"),
            (&[Key::Down], KeyAction::SensitivityDown, "sensitivity", "`Down`"),
        ] {
            for &key in keys {
                assert_eq!(KeyAction::for_key(key), Some(action), "{key:?}");
            }
            assert!(KEY_HELP.contains(help), "the H help lacks {help:?}");
            let page = include_str!("../../../../docs/fullscreen-mode.md");
            assert!(page.contains(manual), "docs/fullscreen-mode.md lacks {manual}");
        }
        assert_eq!(KeyAction::for_key(Key::Other), None);
    }

    #[test]
    fn keep_stops_the_rotation_and_follows_switches_by_hand() {
        let (mut state, mut host) = daemon();
        assert_eq!(preset_of(&state, "desktop"), "bars");
        assert!(!kept(&state, "desktop"));
        let keep = |keep: bool| Request::Keep { instance: Some("desktop".into()), keep };

        assert_eq!(state.handle(keep(true), &mut host), Response::Ok);
        assert!(kept(&state, "desktop"));
        play(&mut state, 25.0);
        assert_eq!(preset_of(&state, "desktop"), "bars", "kept: no rotation (10 s playlist)");

        // Switching by hand while kept keeps the new one.
        assert_eq!(state.handle(Request::Next { instance: None }, &mut host), Response::Ok);
        assert_eq!(preset_of(&state, "desktop"), "radial");
        let r = state.handle(Request::SetPreset { instance: None, preset: "wave".into() }, &mut host);
        assert_eq!(r, Response::Ok);
        play(&mut state, 25.0);
        assert_eq!(preset_of(&state, "desktop"), "wave");
        assert!(kept(&state, "desktop"));
        assert_eq!(state.instance("desktop").unwrap().cfg.preset.as_deref(), Some("wave"));

        // Rotating again: the playlist moves on after its 10 s.
        assert_eq!(state.handle(keep(false), &mut host), Response::Ok);
        assert!(!kept(&state, "desktop"));
        play(&mut state, 12.0);
        assert_ne!(preset_of(&state, "desktop"), "wave");

        // Not kept: a preset picked by hand is only shown until the next turn
        // (as before), and keeping twice or rotating twice is harmless.
        state.handle(Request::SetPreset { instance: None, preset: "bars".into() }, &mut host);
        play(&mut state, 12.0);
        assert_ne!(preset_of(&state, "desktop"), "bars");
        assert_eq!(state.handle(keep(false), &mut host), Response::Ok);
        assert_eq!(state.handle(keep(true), &mut host), Response::Ok);
        assert_eq!(state.handle(keep(true), &mut host), Response::Ok);
        assert!(kept(&state, "desktop"));
        let r = state.handle(Request::Keep { instance: Some("nope".into()), keep: true }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::NotFound, .. }), "{r:?}");

        // K in a visualizer window toggles it, and says so.
        state.key_action("desktop", KeyAction::ToggleKeep);
        assert!(!kept(&state, "desktop"));
        assert_eq!(state.instance("desktop").unwrap().osd().title, "Playlist");
        state.key_action("desktop", KeyAction::ToggleKeep);
        assert!(kept(&state, "desktop"));
        assert_eq!(state.instance("desktop").unwrap().osd().title, "Kept");
    }

    #[test]
    fn a_kept_choice_outlasts_a_reload_until_the_file_says_otherwise() {
        let dir = std::env::temp_dir().join(format!("sonolux-keep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let file = |extra: &str| {
            format!("[playlist]\nduration_secs = 10\nshuffle = false\nswitch_on_beat = false\n[[instance]]\nname = \"desktop\"\n{extra}")
        };
        std::fs::write(&path, file("")).unwrap();
        let mut cfg = config();
        cfg.instances = vec![InstanceConfig::default()];
        let mut state = state_with(cfg, true);
        state.opts.config_path = path.clone();
        let mut host = FakeHost::default();
        state.start_configured(&mut host);
        state.handle(Request::Keep { instance: None, keep: true }, &mut host);
        state.handle(Request::Next { instance: None }, &mut host);
        assert_eq!(preset_of(&state, "desktop"), "radial");

        // Another setting saved (a reload): the choice stays.
        std::fs::write(&path, file("opacity = 0.8\n")).unwrap();
        state.handle(Request::ReloadConfig, &mut host);
        assert!(kept(&state, "desktop"));
        play(&mut state, 25.0);
        assert_eq!(preset_of(&state, "desktop"), "radial");

        // It survives an in-place restart.
        let (snapshots, stopped) = state.snapshot();
        let mut fresh = state_with(config(), true);
        fresh.restore(&snapshots, &stopped, &mut FakeHost::default());
        assert!(kept(&fresh, "desktop"));
        assert_eq!(preset_of(&fresh, "desktop"), "radial");
        assert!(fresh.instance("desktop").unwrap().preset_chosen);

        // The clients' way: keep, then save the same in the file.
        std::fs::write(&path, file("preset = \"radial\"\n")).unwrap();
        state.handle(Request::ReloadConfig, &mut host);
        assert!(kept(&state, "desktop"));
        assert!(!state.instance("desktop").unwrap().preset_chosen, "the file says so now");

        // Editing the file's preset afterwards wins: another one, then none.
        std::fs::write(&path, file("preset = \"wave\"\n")).unwrap();
        state.handle(Request::ReloadConfig, &mut host);
        assert_eq!(preset_of(&state, "desktop"), "wave");
        std::fs::write(&path, file("")).unwrap();
        state.handle(Request::ReloadConfig, &mut host);
        assert!(!kept(&state, "desktop"));
        play(&mut state, 12.0);
        assert_ne!(preset_of(&state, "desktop"), "wave", "rotates again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotating_again_over_a_picture_leaves_an_opaque_preset() {
        let (mut state, mut host) = daemon();
        let window = InstanceConfig {
            name: "win".into(),
            mode: Mode::Window,
            background_image: Some("/nonexistent/picture.png".into()),
            ..InstanceConfig::default()
        };
        state.start(window, &mut host).unwrap();
        let win = || Some("win".to_owned());
        state.handle(Request::SetPreset { instance: win(), preset: "tunnel".into() }, &mut host);
        state.handle(Request::Keep { instance: win(), keep: true }, &mut host);
        assert_eq!(preset_of(&state, "win"), "tunnel", "kept, even over the picture");
        state.handle(Request::Keep { instance: win(), keep: false }, &mut host);
        assert_ne!(preset_of(&state, "win"), "tunnel", "the picture shows again");
    }

    #[test]
    fn layer_switches_live_and_outlasts_a_reload() {
        let dir = std::env::temp_dir().join(format!("sonolux-layer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "[[instance]]\nname = \"desktop\"\n").unwrap();
        let mut cfg = config();
        cfg.instances = vec![InstanceConfig::default()];
        let mut state = state_with(cfg, true);
        state.opts.config_path = path.clone();
        let mut host = FakeHost::default();
        state.start_configured(&mut host);
        let window = InstanceConfig { name: "win".into(), mode: Mode::Window, ..InstanceConfig::default() };
        state.start(window, &mut host).unwrap();
        let layer_of =
            |s: &AppState| s.instance("desktop").unwrap().status(s.library(), Instant::now()).layer;
        assert_eq!(layer_of(&state), Some(Layer::Top), "on top by default");

        // All instances: the desktop one moves (its surfaces are recreated),
        // the window is left alone.
        let r = state.handle(Request::SetLayer { instance: None, layer: Layer::Bottom }, &mut host);
        assert_eq!(r, Response::Ok);
        assert_eq!(layer_of(&state), Some(Layer::Bottom));
        assert_eq!(host.closed, vec!["desktop"]);
        assert_eq!(host.opened, vec!["desktop", "win", "desktop"]);
        assert_eq!(state.instance("win").unwrap().status(state.library(), Instant::now()).layer, None);

        // A reload (the control panel saving any setting) keeps the choice.
        std::fs::write(&path, "[[instance]]\nname = \"desktop\"\nopacity = 0.8\n").unwrap();
        state.handle(Request::ReloadConfig, &mut host);
        assert_eq!(layer_of(&state), Some(Layer::Bottom));
        assert_eq!(host.closed, vec!["desktop"], "not reopened");

        // Same layer again: nothing to do. A window cannot be moved.
        assert_eq!(
            state.handle(Request::SetLayer { instance: None, layer: Layer::Bottom }, &mut host),
            Response::Ok
        );
        assert_eq!(host.closed.len(), 1);
        let r =
            state.handle(Request::SetLayer { instance: Some("win".into()), layer: Layer::Top }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::Unsupported, .. }), "{r:?}");

        // Editing the file's layer afterwards wins (and ends the choice).
        std::fs::write(&path, "[[instance]]\nname = \"desktop\"\nlayer = \"overlay\"\n").unwrap();
        state.handle(Request::ReloadConfig, &mut host);
        assert_eq!(layer_of(&state), Some(Layer::Overlay));
        assert_eq!(state.instance("desktop").unwrap().layer_override, None);
        // The control panel's way: choose, then save the same in the file.
        state.handle(Request::SetLayer { instance: None, layer: Layer::Bottom }, &mut host);
        std::fs::write(&path, "[[instance]]\nname = \"desktop\"\nlayer = \"desktop\"\n").unwrap();
        state.handle(Request::ReloadConfig, &mut host);
        assert_eq!(layer_of(&state), Some(Layer::Bottom));
        assert_eq!(state.instance("desktop").unwrap().layer_override, None, "the file says so now");
        state.handle(Request::SetLayer { instance: None, layer: Layer::Top }, &mut host);

        // It survives an in-place restart too.
        let (snapshots, stopped) = state.snapshot();
        let mut fresh = state_with(config(), true);
        fresh.restore(&snapshots, &stopped, &mut FakeHost::default());
        assert_eq!(layer_of(&fresh), Some(Layer::Top));
        assert_eq!(fresh.instance("desktop").unwrap().layer_override, Some(Layer::Top));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layer_choices_from_start_and_failures_elsewhere() {
        let mut cfg = config();
        cfg.instances = vec![
            InstanceConfig::default(),
            InstanceConfig { name: "side".into(), autostart: false, ..InstanceConfig::default() },
        ];
        let mut state = state_with(cfg, true);
        let mut host = FakeHost::default();
        state.start_configured(&mut host);
        // `sonolux start side --layer desktop`: a choice over the file's.
        let side = InstanceConfig { name: "side".into(), layer: Layer::Bottom, ..InstanceConfig::default() };
        state.start(side, &mut host).unwrap();
        let inst = state.instance("side").unwrap();
        assert_eq!((inst.cfg.layer, inst.layer_override), (Layer::Bottom, Some(Layer::Bottom)));

        // One instance cannot be reopened: the others still move, and the
        // reply says what failed.
        host.fail_open = true;
        let r = state.handle(Request::SetLayer { instance: None, layer: Layer::Overlay }, &mut host);
        assert!(
            matches!(&r, Response::Error { message, .. } if message.contains("desktop") && message.contains("side")),
            "{r:?}"
        );
        assert_eq!(host.closed, vec!["desktop", "side"], "both were tried");
        assert!(state.instances().all(|i| i.cfg.layer == Layer::Overlay && i.outputs.is_empty()));
    }

    #[test]
    fn reload_reports_settings_that_need_a_restart() {
        let dir = std::env::temp_dir().join(format!("sonolux-reload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let mut state = state_with(config(), true);
        state.opts.config_path = path.clone();
        let mut host = FakeHost::default();
        state.start_configured(&mut host);
        state.instance_mut("desktop").unwrap().occluded = true;

        std::fs::write(&path, "[render]\nfps = 30\n").unwrap();
        let r = state.handle(Request::ReloadConfig, &mut host);
        assert_eq!(r, Response::Reloaded { restart_needed: vec![] });
        assert_eq!(state.config().render.fps, 30);

        std::fs::write(&path, "[render]\nvsync = false\npause_on_fullscreen_app = false\n").unwrap();
        let r = state.handle(Request::ReloadConfig, &mut host);
        assert_eq!(r, Response::Reloaded { restart_needed: vec!["render.vsync".into()] });
        assert!(!state.instance("desktop").unwrap().occluded, "un-paused right away");

        std::fs::write(&path, "[render]\nfps = 0\n").unwrap();
        assert!(matches!(state.handle(Request::ReloadConfig, &mut host), Response::Error { .. }));
        assert!(!state.config().render.vsync, "a bad file keeps the old config");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opaque_presets_go_only_where_they_fit() {
        let (mut state, mut host) = daemon();
        state.handle(Request::OpenFullscreen { output: None, preset: None }, &mut host);
        // Without --instance: the full-screen instance switches, the desktop keeps its preset.
        let r = state.handle(Request::SetPreset { instance: None, preset: "tunnel".into() }, &mut host);
        assert_eq!(r, Response::Ok);
        assert_eq!(preset_of(&state, "fullscreen"), "tunnel");
        assert_eq!(preset_of(&state, "desktop"), "bars");
        // A desktop instance pinned to an opaque preset is refused at start.
        let pinned =
            InstanceConfig { name: "pinned".into(), preset: Some("tunnel".into()), ..Default::default() };
        let r = state.handle(Request::StartInstance { instance: pinned }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::Unsupported, .. }), "{r:?}");
        assert!(!state.status().instances[0].allow_opaque_presets);
    }

    #[test]
    fn unknown_monitors_are_refused() {
        let (mut state, mut host) = daemon();
        let r =
            state.handle(Request::OpenFullscreen { output: Some("nope".into()), preset: None }, &mut host);
        assert!(
            matches!(&r, Response::Error { kind: ErrorKind::NotFound, message } if message.contains("TEST-1"))
        );
        let r =
            state.handle(Request::OpenFullscreen { output: Some("TEST-1".into()), preset: None }, &mut host);
        assert_eq!(r, Response::Ok);
    }

    #[test]
    fn run_mode_quits_with_its_last_instance() {
        let mut state = state_with(config(), false);
        let mut host = FakeHost::default();
        state
            .start(InstanceConfig { name: "run".into(), mode: Mode::Window, ..Default::default() }, &mut host)
            .unwrap();
        state.surfaces_closed("run", &mut host);
        assert!(host.quit);
        assert!(state.quit_requested());
    }

    #[test]
    fn host_failures_are_reported() {
        let mut state = state_with(config(), true);
        let mut host = FakeHost { fail_open: true, ..Default::default() };
        state.start_configured(&mut host); // logged, not fatal
        assert_eq!(state.instances().count(), 0);
        let r = state.handle(Request::OpenFullscreen { output: None, preset: None }, &mut host);
        assert!(matches!(r, Response::Error { kind: ErrorKind::Unsupported, .. }));
    }

    #[test]
    fn playlist_advances_on_schedule_and_idles_in_silence() {
        let (mut state, _host) = daemon();
        let mut frame = AudioFrame::silent();
        frame.features.silence = 0.0;
        let t0 = Instant::now();
        let dt = 1.0 / 30.0;
        let mut seen = vec![preset_of(&state, "desktop")];
        for i in 0..(30 * 25) {
            assert!(state.tick(&frame, dt, t0 + Duration::from_secs_f32(i as f32 * dt)));
            let p = preset_of(&state, "desktop");
            if seen.last() != Some(&p) {
                seen.push(p);
            }
        }
        assert_eq!(seen, ["bars", "radial", "wave"]);

        // Silence: fade out and idle after the timeout; the playlist stops.
        frame.features.silence = 1.0;
        let mut active = true;
        for _ in 0..(30 * 12) {
            active = state.tick(&frame, dt, t0);
        }
        assert!(!active);
        assert!(state.status().instances[0].idle);
        let resting = preset_of(&state, "desktop");
        for _ in 0..(30 * 60) {
            assert!(!state.tick(&frame, dt, t0));
        }
        assert_eq!(preset_of(&state, "desktop"), resting);
        frame.features.silence = 0.0;
        assert!(state.tick(&frame, dt, t0));
    }

    #[test]
    fn paused_instances_do_not_advance() {
        let (mut state, mut host) = daemon();
        assert!(state.needs_audio());
        state.handle(Request::Pause { instance: None }, &mut host);
        assert!(!state.needs_audio(), "nothing to analyse audio for");
        let (tx, _rx) = std::sync::mpsc::sync_channel(4);
        state.bus().subscribe(9, tx, true);
        assert!(state.needs_audio(), "a level meter still needs it");
        state.bus().unsubscribe(9);
        let mut frame = AudioFrame::silent();
        frame.features.silence = 0.0;
        for _ in 0..(30 * 30) {
            assert!(!state.tick(&frame, 1.0 / 30.0, Instant::now()));
        }
        assert_eq!(preset_of(&state, "desktop"), "bars");
    }

    #[test]
    fn levels_are_published_only_when_asked() {
        let (mut state, _host) = daemon();
        let (tx, rx) = std::sync::mpsc::sync_channel(64);
        state.bus().subscribe(1, tx, true);
        let frame = AudioFrame::silent();
        let t0 = Instant::now();
        for i in 0..30 {
            state.tick(&frame, 1.0 / 30.0, t0 + Duration::from_millis(i * 33));
        }
        let n = rx.try_iter().count();
        assert!((14..=16).contains(&n), "{n} level events in 1 s");
    }

    #[test]
    fn failed_presets_are_skipped() {
        let (mut state, _host) = daemon();
        // Nothing showing yet (first preset of a new surface): move on.
        state.preset_failed("desktop", "bars", "syntax error", "");
        assert_eq!(preset_of(&state, "desktop"), "radial");
        assert!(!state.instance("desktop").unwrap().rotation().contains(&"bars".to_owned()));
        // A stale failure report for a preset no longer shown is ignored.
        state.preset_failed("desktop", "wave", "late", "");
        assert_eq!(preset_of(&state, "desktop"), "radial");
    }

    #[test]
    fn a_broken_preset_keeps_the_current_one() {
        let (mut state, mut host) = daemon();
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        state.bus().subscribe(1, tx, false);
        assert_eq!(preset_of(&state, "desktop"), "bars");
        state.handle(Request::SetPreset { instance: None, preset: "wave".into() }, &mut host);
        let switched = state.instance("desktop").unwrap().serials().preset;
        // The renderer could not compile "wave" and still shows "bars".
        state.preset_failed("desktop", "wave", "syntax error", "bars");
        let inst = state.instance("desktop").unwrap();
        assert_eq!(inst.preset(), "bars", "back to what is on screen, not a random preset");
        assert!(!inst.rotation().contains(&"wave".to_owned()));
        assert_eq!(inst.reverted_serial(), Some(inst.serials().preset), "renderers need not reload");
        assert!(inst.serials().preset > switched);
        let events: Vec<String> = rx.try_iter().map(|l| String::from_utf8_lossy(&l).into_owned()).collect();
        assert!(events.last().is_some_and(|e| e.contains("\"bars\"")), "{events:?}");
    }

    #[test]
    fn a_broken_edit_keeps_the_old_version_and_a_fix_is_picked_up() {
        let (mut state, _host) = daemon();
        let before = state.instance("desktop").unwrap().serials().preset;
        // Hot reload: the edited "bars" fails while the old "bars" still runs.
        state.preset_failed("desktop", "bars", "syntax error", "bars");
        let inst = state.instance("desktop").unwrap();
        assert_eq!(inst.preset(), "bars");
        assert!(inst.rotation().contains(&"bars".to_owned()));
        assert_eq!(inst.serials().preset, before, "nothing to re-apply");
        // The next library reload asks the renderers to load it again.
        state.reload_presets();
        assert!(state.instance("desktop").unwrap().serials().preset > before);
    }

    #[test]
    fn a_pinned_preset_that_failed_returns_after_a_reload() {
        let mut state = state_with(config(), false);
        let mut host = FakeHost::default();
        let cfg = InstanceConfig {
            name: "w".into(),
            mode: Mode::Window,
            preset: Some("radial".into()),
            ..Default::default()
        };
        state.start(cfg, &mut host).unwrap();
        assert_eq!(preset_of(&state, "w"), "radial");
        // Broken at start: nothing to fall back to, so it moves on...
        // (reload_presets loads the real built-in library, which has "radial".)
        state.preset_failed("w", "radial", "syntax error", "");
        assert_ne!(preset_of(&state, "w"), "radial");
        // ...and comes back once the files are fixed and reloaded.
        state.reload_presets();
        assert_eq!(preset_of(&state, "w"), "radial");
    }

    #[test]
    fn a_saved_look_is_taken_over_without_starting_the_picture_again() {
        let path = std::env::temp_dir().join(format!("sonolux-sync-{}.toml", std::process::id()));
        let instances = "[[instance]]\nname = \"desktop\"\n{}[[instance]]\nname = \"side\"\n";
        let write = |own: &str, rest: &str| {
            std::fs::write(&path, format!("{}{rest}", instances.replace("{}", own))).unwrap();
        };
        write("", "");
        let mut state = state_with(Config::load(&path).unwrap(), true);
        state.opts.config_path = path.clone();
        let mut host = FakeHost::default();
        state.start_configured(&mut host);
        for name in ["desktop", "side"] {
            let r = Request::SetPreset { instance: Some(name.into()), preset: "bars".into() };
            state.handle(r, &mut host);
        }
        let shows = |state: &AppState, name: &str| {
            let i = state.instance(name).unwrap();
            (i.palette().to_owned(), i.param_overrides().get("speed").cloned(), i.serials().preset)
        };
        let (_, _, picture) = shows(&state, "side");
        let (_, _, first) = shows(&state, "desktop");

        // One is changed on screen, then saved.
        let one = Some("desktop".to_owned());
        let speed = ParamValue::Float(1.5);
        let r = Request::SetParam { instance: one.clone(), name: "speed".into(), value: speed.clone() };
        assert_eq!(state.handle(r, &mut host), Response::Ok);
        state.handle(Request::SetPalette { instance: one, palette: "fire".into() }, &mut host);
        write("palette = \"fire\"\n", "[presets.bars]\nspeed = 1.5\n");
        assert!(matches!(state.handle(Request::SyncConfig, &mut host), Response::Reloaded { .. }));
        assert_eq!(shows(&state, "desktop"), ("fire".into(), Some(speed.clone()), first));
        // The other one shows the same visualization: with the same values,
        // in its own colours.
        assert_eq!(shows(&state, "side"), ("preset".into(), Some(speed), picture));

        // Changing the palette for all leaves the one with its own alone.
        write("palette = \"fire\"\n", "[render]\npalette = \"auto\"\n[presets.bars]\nspeed = 1.5\n");
        state.handle(Request::SyncConfig, &mut host);
        assert_eq!(shows(&state, "desktop").0, "fire");
        assert_eq!(shows(&state, "side").0, "auto");

        // Nothing saved any more: back to the visualization's own value, and
        // to the palette for all.
        let (_, _, picture) = shows(&state, "side");
        write("", "[render]\npalette = \"auto\"\n");
        state.handle(Request::SyncConfig, &mut host);
        assert_eq!(shows(&state, "side"), ("auto".into(), Some(ParamValue::Float(1.0)), picture));
        assert_eq!(shows(&state, "desktop").0, "auto");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_saved_palette_is_there_from_the_start() {
        let mut cfg = config();
        let own = InstanceConfig { palette: Some("fire".into()), ..InstanceConfig::default() };
        cfg.instances = vec![own, InstanceConfig { name: "side".into(), ..InstanceConfig::default() }];
        let mut state = state_with(cfg, true);
        state.start_configured(&mut FakeHost::default());
        assert_eq!(state.instance("desktop").unwrap().palette(), "fire");
        assert_eq!(state.instance("side").unwrap().palette(), "preset");
    }

    #[test]
    fn accent_changes_reach_accent_instances_only() {
        let (mut state, mut host) = daemon();
        assert!(!state.uses_accent());
        let before = state.instance("desktop").unwrap().serials().palette;
        state.set_accent(Rgb([0.1, 0.2, 0.3]));
        assert_eq!(state.instance("desktop").unwrap().serials().palette, before);
        state.handle(Request::SetPalette { instance: None, palette: "accent".into() }, &mut host);
        assert!(state.uses_accent());
        let applied = state.instance("desktop").unwrap().serials().palette;
        state.set_accent(Rgb([0.1, 0.2, 0.3]));
        assert_eq!(state.instance("desktop").unwrap().serials().palette, applied, "unchanged colour");
        state.set_accent(Rgb([0.9, 0.2, 0.3]));
        assert!(state.instance("desktop").unwrap().serials().palette > applied);
        assert_eq!(state.accent(), Some(Rgb([0.9, 0.2, 0.3])));
    }

    #[test]
    fn keys_change_state() {
        let (mut state, _host) = daemon();
        let before = state.instance("desktop").unwrap().serials();
        state.key_action("desktop", KeyAction::Next);
        assert_eq!(preset_of(&state, "desktop"), "radial");
        state.key_action("desktop", KeyAction::TogglePause);
        assert!(state.instance("desktop").unwrap().paused);
        state.key_action("desktop", KeyAction::SensitivityUp);
        assert!(state.sensitivity().0 > 1.0);
        state.key_action("desktop", KeyAction::Help);
        let after = state.instance("desktop").unwrap().serials();
        assert!(after.osd > before.osd);
        assert_eq!(state.instance("desktop").unwrap().osd().subtitle, KEY_HELP);
    }

    #[test]
    fn status_and_listings() {
        let (mut state, mut host) = daemon();
        let Response::Status(st) = state.handle(Request::Status, &mut host) else { panic!() };
        assert_eq!(st.instances.len(), 1);
        assert_eq!(st.platform, "test");
        let Response::Presets(p) = state.handle(Request::ListPresets, &mut host) else { panic!() };
        assert_eq!(p.len(), 4);
        let Response::Palettes(p) = state.handle(Request::ListPalettes, &mut host) else { panic!() };
        assert_eq!(p[0].swatch.len(), 8);
        let Response::Outputs(o) = state.handle(Request::ListOutputs, &mut host) else { panic!() };
        assert_eq!(o[0].name, "TEST-1");
        assert_eq!(state.handle(Request::Quit, &mut host), Response::Ok);
        assert!(host.quit);
    }

    fn stream(name: &str) -> InstanceConfig {
        InstanceConfig {
            name: name.into(),
            width: sonolux_core::config::Dimension::Px(640),
            height: sonolux_core::config::Dimension::Px(360),
            ..InstanceConfig::default()
        }
    }

    #[test]
    fn streams_start_and_update_in_place() {
        let (mut state, mut host) = daemon();
        state.open_stream(stream("wall"), Some("fire".into()), &mut host).unwrap();
        let inst = state.instance("wall").unwrap();
        assert_eq!(inst.cfg.mode, Mode::Stream, "the mode is set whatever was asked");
        assert!(!inst.cfg.autostart);
        assert_eq!(inst.cfg.stream_size(), (640, 360));
        assert_eq!(inst.palette(), "fire");
        assert_eq!(host.opened.last().map(String::as_str), Some("wall"));

        // The same name again: updated, not restarted.
        let opened = host.opened.len();
        let pinned = InstanceConfig { preset: Some("tunnel".into()), ..stream("wall") };
        state.open_stream(pinned, None, &mut host).unwrap();
        assert_eq!(host.opened.len(), opened, "no second start");
        assert_eq!(preset_of(&state, "wall"), "tunnel", "a pinned preset switches at once");
        assert_eq!(state.instance("wall").unwrap().palette(), "fire", "no palette: kept");

        // A picture: an opaque pinned preset stays (it was asked for), an
        // unpinned rotation moves to a see-through one.
        let pictured = InstanceConfig { background_image: Some("/x.png".into()), ..stream("wall") };
        state.open_stream(pictured, None, &mut host).unwrap();
        let shown = preset_of(&state, "wall");
        assert_ne!(shown, "tunnel", "the opaque preset would hide the picture");
        assert!(state.library().get(&shown).unwrap().manifest.transparent);
    }

    #[test]
    fn streams_are_checked_like_other_instances() {
        let (mut state, mut host) = daemon();
        let bad = InstanceConfig { preset: Some("nope".into()), ..stream("wall") };
        let e = state.open_stream(bad, None, &mut host).unwrap_err();
        assert_eq!(e.kind, ErrorKind::NotFound);
        let e = state.open_stream(stream("desktop"), None, &mut host).unwrap_err();
        assert!(e.message.contains("already running"), "{}", e.message);
        let e = state.open_stream(stream("wall"), Some("no-such-palette".into()), &mut host).unwrap_err();
        assert_eq!(e.kind, ErrorKind::NotFound);
        // Without a platform glue there is nothing to stream with.
        let request =
            Request::OpenStream { instance: Box::new(stream("x")), palette: None, owner: None, expire: None };
        assert!(matches!(
            state.handle(request, &mut host),
            Response::Error { kind: ErrorKind::Unsupported, .. }
        ));
    }

    #[test]
    fn a_picture_moves_the_rotation_to_see_through_presets() {
        let (mut state, mut host) = daemon();
        let full =
            InstanceConfig { name: "full".into(), mode: Mode::Fullscreen, ..InstanceConfig::default() };
        state.start(full, &mut host).unwrap();
        state
            .handle(Request::SetPreset { instance: Some("full".into()), preset: "tunnel".into() }, &mut host);
        let request =
            Request::SetBackground { instance: Some("full".into()), image: Some("/x.png".into()), fit: None };
        assert_eq!(state.handle(request, &mut host), Response::Ok);
        assert!(state.library().get(&preset_of(&state, "full")).unwrap().manifest.transparent);
    }

    #[test]
    fn no_instances_leaves_the_config_alone_until_asked() {
        let mut host = FakeHost::default();
        let mut state = state_with(config(), true);
        state.hold_configured();
        assert!(state.instances().next().is_none());
        state.reload_config(&mut host).unwrap();
        assert!(state.instances().next().is_none(), "a reload does not start them either");
        let desktop = state.config().effective_instances().remove(0);
        state.start(desktop, &mut host).unwrap();
        assert!(state.instance("desktop").is_some(), "but `start` does");
    }

    #[test]
    fn a_rejected_stream_starts_nothing() {
        let (mut state, mut host) = daemon();
        let before = host.opened.len();
        assert!(state.open_stream(stream("wall"), Some("no-such-palette".into()), &mut host).is_err());
        assert!(state.instance("wall").is_none(), "a bad palette is refused before anything starts");
        assert_eq!(host.opened.len(), before);
    }
}
