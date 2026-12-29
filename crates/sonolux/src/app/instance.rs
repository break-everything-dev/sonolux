//! State of one visualizer instance (GL-free).
//!
//! The instance is the source of truth for *what* should be shown: preset,
//! parameters, palette, opacity, pause and idle state. Renderers reconcile
//! against it on every draw by comparing [`Instance::serials`], so the IPC
//! dispatch layer never needs a GL context.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sonolux_core::config::{Config, InstanceConfig, Layer, Mode};
use sonolux_core::ipc::InstanceStatus;
use sonolux_core::playlist::Playlist;
use sonolux_core::preset::{ParamValue, PresetLibrary};

use super::idle::IdleMachine;
use super::scheduler::Scheduler;

/// What an in-place restart keeps of an instance (see `app::restart`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InstanceSnapshot {
    /// Its configuration.
    pub cfg: InstanceConfig,
    /// Defined in the config file (rather than started on demand).
    pub from_config: bool,
    /// Preset shown.
    pub preset: String,
    /// Palette selector.
    pub palette: String,
    /// User opacity.
    pub opacity: f32,
    /// Paused by the user.
    pub paused: bool,
    /// Parameter values set this session, per preset.
    pub session_params: HashMap<String, BTreeMap<String, ParamValue>>,
    /// Layer chosen this session (`sonolux layer`), over the config's.
    #[serde(default)]
    pub layer_override: Option<Layer>,
    /// The config file's layer when that choice was made.
    #[serde(default)]
    pub config_layer: Option<Layer>,
    /// The kept preset (`cfg.preset`) was chosen this session (see
    /// `Instance::preset_chosen`).
    #[serde(default)]
    pub preset_chosen: bool,
    /// The config file's `preset` when that choice was made.
    #[serde(default)]
    pub config_preset: Option<String>,
    /// Stream instances: the process they belong to (see `Instance::stream_owner`).
    #[serde(default)]
    pub stream_owner: Option<u32>,
    /// Stream instances: seconds without an `OpenStream` before they stop.
    #[serde(default)]
    pub stream_expire: Option<u32>,
}

/// Longest transition, seconds (the `render.transition_secs` limit).
const MAX_TRANSITION_SECS: f32 = 60.0;

/// How to move from one preset to the next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransitionKind {
    /// Switch instantly.
    Cut,
    /// Blend over this many seconds.
    Crossfade(f32),
}

impl TransitionKind {
    /// From a configured length (0 = cut), capped at a minute.
    pub fn from_secs(secs: f32) -> Self {
        if secs > 0.0 && secs.is_finite() {
            Self::Crossfade(secs.min(MAX_TRANSITION_SECS))
        } else {
            Self::Cut
        }
    }

    /// The length as a [`Duration`] (zero for a cut). Never panics, whatever
    /// the value: the config is validated, this is a second line of defence.
    pub fn duration(self) -> Duration {
        match self {
            Self::Cut => Duration::ZERO,
            Self::Crossfade(s) if s.is_nan() => Duration::ZERO,
            Self::Crossfade(s) => Duration::try_from_secs_f32(s.min(MAX_TRANSITION_SECS)).unwrap_or_default(),
        }
    }
}

/// How long preset names stay on screen.
pub const OSD_SECS: f32 = 3.0;

/// An on-screen message for window and full-screen surfaces.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OsdMessage {
    /// Large text.
    pub title: String,
    /// Smaller second line.
    pub subtitle: String,
    /// Seconds to show it.
    pub secs: f32,
}

/// Change counters; a renderer re-applies a piece of state when its counter moves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Serials {
    /// Preset (or library) changed.
    pub preset: u64,
    /// Parameter values changed.
    pub params: u64,
    /// Palette selector changed.
    pub palette: u64,
    /// A new on-screen message.
    pub osd: u64,
}

/// Measures frames per second over one-second windows.
#[derive(Debug, Clone)]
pub struct FpsMeter {
    window_start: Option<Instant>,
    frames: u32,
    fps: f32,
}

impl Default for FpsMeter {
    fn default() -> Self {
        Self { window_start: None, frames: 0, fps: 0.0 }
    }
}

impl FpsMeter {
    /// Count a frame drawn at `now`.
    pub fn frame(&mut self, now: Instant) {
        let start = *self.window_start.get_or_insert(now);
        self.frames += 1;
        let elapsed = now.saturating_duration_since(start).as_secs_f32();
        if elapsed >= 1.0 {
            self.fps = self.frames as f32 / elapsed;
            self.frames = 0;
            self.window_start = Some(now);
        }
    }

    /// Latest measurement; 0 if no frame for over two seconds.
    pub fn fps(&self, now: Instant) -> f32 {
        match self.window_start {
            Some(s) if now.saturating_duration_since(s) < Duration::from_secs(2) => self.fps,
            _ => 0.0,
        }
    }
}

/// One running visualizer instance.
#[derive(Debug)]
pub struct Instance {
    /// Its configuration.
    pub cfg: InstanceConfig,
    /// Outputs (monitors) its surfaces are on.
    pub outputs: Vec<String>,
    playlist: Playlist,
    /// Automatic switching.
    pub scheduler: Scheduler,
    preset: String,
    /// Transition to use for the pending preset change.
    pub transition: TransitionKind,
    params: BTreeMap<String, ParamValue>,
    /// Values set over IPC this session, per preset, so they survive switching away and back.
    session_params: HashMap<String, BTreeMap<String, ParamValue>>,
    palette: String,
    /// User opacity 0..1.
    pub opacity: f32,
    /// Paused by the user.
    pub paused: bool,
    /// Hidden behind a full-screen application (pause_on_fullscreen_app).
    pub occluded: bool,
    /// Silence handling.
    pub idle: IdleMachine,
    /// Frame-rate measurement.
    pub fps: FpsMeter,
    osd: OsdMessage,
    serials: Serials,
    /// The preset serial of a fall-back to what the renderers still show
    /// (see [`Instance::revert_to`]): they need not reload it.
    reverted_serial: Option<u64>,
    /// The pinned preset (`cfg.preset`) failed to load and was replaced.
    failed_pinned: Option<String>,
    /// Why its surfaces cannot draw (a graphics error), shown by `status`.
    pub problem: Option<String>,
    /// Why its background image cannot be shown, shown by `status`.
    pub background_error: Option<String>,
    /// Stream instances: the process they belong to; they stop a little
    /// after it ends (`sonolux wallpaper open --owner`).
    pub stream_owner: Option<u32>,
    /// Stream instances: they stop when no `OpenStream` came for this many
    /// seconds (`sonolux wallpaper open --expire`).
    pub stream_expire: Option<u32>,
    /// Layer chosen this session (`sonolux layer`, `start --layer`); it
    /// wins over the config file's until the instance stops or the file's
    /// layer is edited. `cfg.layer` always holds the layer in effect.
    pub layer_override: Option<Layer>,
    /// The config file's layer when the override was chosen: a different
    /// value on reload means the file was edited since, and the file wins.
    pub config_layer: Option<Layer>,
    /// Whether the kept preset (`cfg.preset`, `None` when the playlist
    /// rotates) was chosen this session: `sonolux keep`, or a switch by
    /// hand while kept. Like a layer choice, it wins over the config file's
    /// until the file's `preset` is edited.
    pub preset_chosen: bool,
    /// The config file's `preset` when that choice was first made.
    pub config_preset: Option<String>,
}

impl Instance {
    /// Create an instance and pick its first preset.
    pub fn new(cfg: InstanceConfig, config: &Config, library: &PresetLibrary, seed: u64) -> Self {
        let candidates = library.candidates(&config.playlist, &cfg);
        let playlist = Playlist::new(candidates, config.playlist.shuffle, seed);
        let scheduler =
            if cfg.preset.is_some() { Scheduler::manual() } else { Scheduler::new(&config.playlist) };
        let mut inst = Self {
            opacity: cfg.opacity,
            outputs: Vec::new(),
            playlist,
            scheduler,
            preset: String::new(),
            transition: TransitionKind::Cut,
            params: BTreeMap::new(),
            session_params: HashMap::new(),
            palette: cfg.palette_or(&config.render).to_owned(),
            paused: false,
            occluded: false,
            idle: IdleMachine::new(config.render.silence_timeout),
            fps: FpsMeter::default(),
            osd: OsdMessage::default(),
            serials: Serials::default(),
            reverted_serial: None,
            failed_pinned: None,
            problem: None,
            background_error: None,
            stream_owner: None,
            stream_expire: None,
            layer_override: None,
            config_layer: None,
            preset_chosen: false,
            config_preset: None,
            cfg,
        };
        let first = match inst.cfg.preset.clone() {
            Some(fixed) if library.get(&fixed).is_some() => Some(fixed),
            Some(fixed) => {
                tracing::warn!("instance {:?}: unknown preset {fixed:?}; using the playlist", inst.cfg.name);
                inst.playlist.current().map(str::to_owned)
            }
            None => inst.playlist.current().map(str::to_owned),
        };
        if let Some(id) = first {
            inst.set_preset(&id, TransitionKind::Cut, config, library);
        }
        inst
    }

    /// Instance name.
    pub fn name(&self) -> &str {
        &self.cfg.name
    }

    /// Current preset id (empty when no preset is available).
    pub fn preset(&self) -> &str {
        &self.preset
    }

    /// Parameter overrides in effect for the current preset (config file +
    /// this session's IPC changes). Parameters not listed use the preset default.
    pub fn param_overrides(&self) -> &BTreeMap<String, ParamValue> {
        &self.params
    }

    /// Palette selector in effect.
    pub fn palette(&self) -> &str {
        &self.palette
    }

    /// Message to show on the OSD (when [`Serials::osd`] changes).
    pub fn osd(&self) -> &OsdMessage {
        &self.osd
    }

    /// Change counters for renderer reconciliation.
    pub fn serials(&self) -> Serials {
        self.serials
    }

    /// Ids this instance rotates through.
    #[cfg(test)]
    pub fn rotation(&self) -> &[String] {
        self.playlist.ids()
    }

    /// Whether `preset` may be shown: desktop layers only take desktop-ready
    /// (transparent) presets unless `allow_opaque_presets` is set, because
    /// an opaque one would paint a solid rectangle over the wallpaper.
    pub fn accepts(&self, preset: &sonolux_core::preset::Preset) -> bool {
        self.cfg.mode != Mode::Desktop || self.cfg.allow_opaque_presets || preset.manifest.transparent
    }

    /// Whether the user's opacity applies (desktop overlays only; windows are opaque).
    pub fn uses_opacity(&self) -> bool {
        self.cfg.mode == Mode::Desktop
    }

    /// Opacity to render with right now (user opacity x idle fade).
    pub fn effective_opacity(&self) -> f32 {
        let base = if self.uses_opacity() { self.opacity } else { 1.0 };
        base * self.idle.visibility()
    }

    /// Opacity of the background image: the user's opacity, without the
    /// idle fade (the image stays while the visuals fade out over silence).
    pub fn background_opacity(&self) -> f32 {
        if self.uses_opacity() {
            self.opacity
        } else {
            1.0
        }
    }

    /// True when the instance needs no frames (paused, occluded or idle).
    pub fn is_resting(&self) -> bool {
        self.paused || self.occluded || self.idle.is_idle()
    }

    /// Show `id` (which must exist in `library`) and load its parameter overrides.
    pub fn set_preset(
        &mut self,
        id: &str,
        transition: TransitionKind,
        config: &Config,
        library: &PresetLibrary,
    ) {
        if !self.playlist.ids().iter().any(|x| x == id) || self.playlist.current() != Some(id) {
            self.playlist.set_current(id);
        }
        self.preset = id.to_owned();
        self.transition = transition;
        self.params = self.overrides_for(id, config, library);
        self.serials.preset += 1;
        self.serials.params += 1;
        self.reverted_serial = None;
        if self.cfg.preset.as_deref() == Some(id) {
            self.failed_pinned = None;
        }
        self.scheduler.reset();
        if config.render.osd {
            if let Some(p) = library.get(id) {
                self.show_osd(p.manifest.name.clone(), p.manifest.description.clone(), OSD_SECS);
            }
        }
    }

    /// Config-file overrides merged with this session's values, coerced to the
    /// preset's parameter kinds (invalid values are logged and skipped).
    fn overrides_for(
        &self,
        id: &str,
        config: &Config,
        library: &PresetLibrary,
    ) -> BTreeMap<String, ParamValue> {
        let Some(preset) = library.get(id) else {
            return BTreeMap::new();
        };
        let from_config = config.presets.get(id).into_iter().flatten();
        let from_session = self.session_params.get(id).into_iter().flatten();
        let mut out = BTreeMap::new();
        for (name, value) in from_config.chain(from_session) {
            match preset.param(name).map(|spec| spec.coerce(value)) {
                Some(Ok(v)) => {
                    out.insert(name.clone(), v);
                }
                Some(Err(e)) => tracing::warn!("[presets.{id}] {e}"),
                None => tracing::warn!("[presets.{id}] preset has no parameter {name:?}"),
            }
        }
        out
    }

    /// Set a parameter of the current preset (already coerced by the caller).
    pub fn set_param(&mut self, name: &str, value: ParamValue) {
        self.session_params.entry(self.preset.clone()).or_default().insert(name.to_owned(), value.clone());
        self.params.insert(name.to_owned(), value);
        self.serials.params += 1;
    }

    /// Change the palette selector.
    pub fn set_palette(&mut self, palette: &str) {
        self.palette = palette.to_owned();
        self.serials.palette += 1;
    }

    /// Show a short message on window/full-screen surfaces.
    pub fn show_osd(&mut self, title: impl Into<String>, subtitle: impl Into<String>, secs: f32) {
        self.osd = OsdMessage { title: title.into(), subtitle: subtitle.into(), secs };
        self.serials.osd += 1;
    }

    /// Next playlist entry, if any.
    pub fn advance(&mut self) -> Option<String> {
        self.playlist.advance().map(str::to_owned)
    }

    /// The rotation's current entry, if any.
    pub fn playlist_current(&self) -> Option<String> {
        self.playlist.current().map(str::to_owned)
    }

    /// Previous playlist entry, if any.
    pub fn previous(&mut self) -> Option<String> {
        self.playlist.previous().map(str::to_owned)
    }

    /// Random playlist entry, if any.
    pub fn random(&mut self) -> Option<String> {
        self.playlist.random().map(str::to_owned)
    }

    /// Recompute the rotation after the config or library changed. Returns
    /// the preset to switch to if the current one is gone.
    pub fn refresh_candidates(&mut self, config: &Config, library: &PresetLibrary) -> Option<String> {
        let mut candidates = library.candidates(&config.playlist, &self.cfg);
        // Keep an explicitly chosen preset that is still installed.
        if !self.preset.is_empty()
            && library.get(&self.preset).is_some()
            && !candidates.contains(&self.preset)
        {
            candidates.push(self.preset.clone());
        }
        self.playlist.set_candidates(candidates);
        if self.cfg.preset.is_some() {
            self.scheduler = Scheduler::manual();
        } else {
            self.scheduler.reconfigure(&config.playlist);
        }
        self.idle.set_timeout(config.render.silence_timeout);
        if library.get(&self.preset).is_none() {
            return self.playlist.current().map(str::to_owned);
        }
        None
    }

    /// Re-read parameter overrides and force renderers to reload the preset
    /// (after a library reload, shaders may have changed).
    pub fn reload_preset(&mut self, config: &Config, library: &PresetLibrary) {
        self.params = self.overrides_for(&self.preset.clone(), config, library);
        self.transition = TransitionKind::Cut;
        self.serials.preset += 1;
        self.serials.params += 1;
    }

    /// Re-read parameter overrides without reloading the preset.
    pub fn refresh_params(&mut self, config: &Config, library: &PresetLibrary) {
        let mut params = self.overrides_for(&self.preset.clone(), config, library);
        // Renderers only hear about values that are set: one that is no
        // longer in the file goes back to its default by name.
        if let Some(preset) = library.get(&self.preset) {
            for spec in &preset.manifest.params {
                if self.params.contains_key(&spec.id) {
                    params.entry(spec.id.clone()).or_insert_with(|| spec.default_value());
                }
            }
        }
        if params != self.params {
            self.params = params;
            self.serials.params += 1;
        }
    }

    /// `failed` could not be loaded while the renderers still show `showing`:
    /// make `showing` current again (without asking renderers to reload it,
    /// see [`Instance::reverted_serial`]) and drop `failed` from the rotation.
    pub fn revert_to(&mut self, showing: &str, failed: &str, config: &Config, library: &PresetLibrary) {
        let remaining: Vec<String> = self.playlist.ids().iter().filter(|x| *x != failed).cloned().collect();
        self.playlist.set_candidates(remaining);
        self.playlist.set_current(showing);
        self.preset = showing.to_owned();
        self.transition = TransitionKind::Cut;
        self.params = self.overrides_for(showing, config, library);
        self.serials.preset += 1;
        self.serials.params += 1;
        self.reverted_serial = Some(self.serials.preset);
    }

    /// The preset serial at which this instance fell back to what its
    /// renderers already show: a renderer showing [`Instance::preset`] at
    /// this serial keeps its running preset instead of restarting it.
    pub fn reverted_serial(&self) -> Option<u64> {
        self.reverted_serial
    }

    /// The pinned preset, if it failed to load and was replaced.
    pub fn failed_pinned(&self) -> Option<&str> {
        self.failed_pinned.as_deref()
    }

    /// Drop a preset that failed to compile from this instance's rotation.
    /// Returns the next preset to try, if any.
    pub fn reject_preset(&mut self, id: &str) -> Option<String> {
        if self.cfg.preset.as_deref() == Some(id) {
            self.failed_pinned = Some(id.to_owned());
        }
        let remaining: Vec<String> = self.playlist.ids().iter().filter(|x| *x != id).cloned().collect();
        self.playlist.set_candidates(remaining);
        let next = self.playlist.current().map(str::to_owned);
        if next.is_none() {
            self.preset.clear();
            self.serials.preset += 1;
        }
        next
    }

    /// What an in-place restart needs to bring this instance back.
    pub fn snapshot(&self, from_config: bool) -> InstanceSnapshot {
        InstanceSnapshot {
            cfg: self.cfg.clone(),
            from_config,
            preset: self.preset.clone(),
            palette: self.palette.clone(),
            opacity: self.opacity,
            paused: self.paused,
            session_params: self.session_params.clone(),
            layer_override: self.layer_override,
            config_layer: self.config_layer,
            preset_chosen: self.preset_chosen,
            config_preset: self.config_preset.clone(),
            stream_owner: self.stream_owner,
            stream_expire: self.stream_expire,
        }
    }

    /// Bring back what [`Self::snapshot`] kept (on a freshly started
    /// instance). A preset that no longer exists or no longer suits the
    /// instance is skipped.
    pub fn restore(&mut self, snap: &InstanceSnapshot, config: &Config, library: &PresetLibrary) {
        self.session_params.clone_from(&snap.session_params);
        let suitable = library.get(&snap.preset).is_some_and(|p| self.accepts(p));
        if suitable {
            self.set_preset(&snap.preset, TransitionKind::Cut, config, library);
        } else if !self.preset.is_empty() {
            // Re-read this session's parameters for the preset it started with.
            let id = self.preset.clone();
            self.set_preset(&id, TransitionKind::Cut, config, library);
        }
        if snap.palette != self.palette {
            self.set_palette(&snap.palette);
        }
        self.opacity = snap.opacity;
        self.paused = snap.paused;
        self.layer_override = snap.layer_override;
        self.config_layer = snap.config_layer;
        self.preset_chosen = snap.preset_chosen;
        self.config_preset.clone_from(&snap.config_preset);
        self.stream_owner = snap.stream_owner;
        self.stream_expire = snap.stream_expire;
    }

    /// The layer to use after the config file was (re)read with `file`
    /// as this instance's layer: a session choice stays unless the file's
    /// layer was edited since it was made.
    pub fn layer_after_reload(&mut self, file: Layer) -> Layer {
        match self.layer_override {
            Some(chosen) if self.config_layer == Some(file) && chosen != file => chosen,
            _ => {
                self.layer_override = None;
                self.config_layer = None;
                file
            }
        }
    }

    /// Kept: the playlist does not change the visualization. That is the
    /// case when `cfg.preset` holds one (from the config file, `sonolux
    /// keep`, the control panel or the Plasma wallpaper's settings).
    pub fn is_kept(&self) -> bool {
        self.cfg.preset.is_some()
    }

    /// Keep `id`, or with `None` let the playlist rotate again. Returns
    /// whether that changed anything.
    pub fn set_kept(&mut self, id: Option<String>, config: &Config) -> bool {
        if self.cfg.preset == id {
            return false;
        }
        if !self.preset_chosen {
            self.preset_chosen = true;
            self.config_preset.clone_from(&self.cfg.preset);
        }
        self.cfg.preset = id;
        self.failed_pinned = None;
        self.scheduler =
            if self.cfg.preset.is_some() { Scheduler::manual() } else { Scheduler::new(&config.playlist) };
        true
    }

    /// A switch by hand to `id`: while kept, the new one is the one kept.
    pub fn keep_choice(&mut self, id: &str, config: &Config) {
        if self.is_kept() {
            self.set_kept(Some(id.to_owned()), config);
        }
    }

    /// The kept preset to use after the config file was (re)read with
    /// `file` as this instance's `preset`: a choice made this session stays
    /// unless the file's `preset` was edited since it was made.
    pub fn preset_after_reload(&mut self, file: Option<String>) -> Option<String> {
        if self.preset_chosen && self.config_preset == file {
            return self.cfg.preset.clone();
        }
        self.preset_chosen = false;
        self.config_preset = None;
        file
    }

    /// Effective parameter values (defaults + overrides) for status reports.
    pub fn effective_params(&self, library: &PresetLibrary) -> Vec<(String, ParamValue)> {
        let Some(preset) = library.get(&self.preset) else {
            return Vec::new();
        };
        preset
            .manifest
            .params
            .iter()
            .map(|spec| {
                let value = self.params.get(&spec.id).cloned().unwrap_or_else(|| spec.default.clone());
                (spec.id.clone(), value)
            })
            .collect()
    }

    /// Status for IPC.
    pub fn status(&self, library: &PresetLibrary, now: Instant) -> InstanceStatus {
        InstanceStatus {
            name: self.cfg.name.clone(),
            mode: self.cfg.mode,
            outputs: self.outputs.clone(),
            preset: self.preset.clone(),
            params: self.effective_params(library),
            palette: self.palette.clone(),
            paused: self.paused,
            idle: !self.paused && (self.occluded || self.idle.is_idle()),
            fps: if self.is_resting() { 0.0 } else { self.fps.fps(now) },
            opacity: self.opacity,
            allow_opaque_presets: self.cfg.allow_opaque_presets,
            anchor: (self.cfg.mode == Mode::Desktop).then_some(self.cfg.anchor),
            problem: self.problem.clone(),
            layer: (self.cfg.mode == Mode::Desktop).then_some(self.cfg.layer),
            background: self.cfg.background_image.clone().map(|i| (i, self.cfg.background_fit)),
            background_error: self.cfg.background_image.as_ref().and(self.background_error.clone()),
            kept: self.is_kept(),
            config: (self.cfg.mode == Mode::Desktop)
                .then(|| Box::new(InstanceConfig { opacity: self.opacity, ..self.cfg.clone() })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_meter_measures() {
        let mut m = FpsMeter::default();
        let t0 = Instant::now();
        for i in 0..=60 {
            m.frame(t0 + Duration::from_secs_f32(i as f32 / 60.0));
        }
        let fps = m.fps(t0 + Duration::from_secs(1));
        assert!((59.0..=61.5).contains(&fps), "{fps}");
        assert_eq!(m.fps(t0 + Duration::from_secs(10)), 0.0);
    }

    #[test]
    fn transition_from_secs() {
        assert_eq!(TransitionKind::from_secs(0.0), TransitionKind::Cut);
        assert_eq!(TransitionKind::from_secs(2.0), TransitionKind::Crossfade(2.0));
        assert_eq!(TransitionKind::from_secs(f32::NAN), TransitionKind::Cut);
        assert_eq!(TransitionKind::from_secs(1e20).duration(), Duration::from_secs(60));
        assert_eq!(TransitionKind::Crossfade(f32::NAN).duration(), Duration::ZERO);
        assert_eq!(TransitionKind::Crossfade(f32::INFINITY).duration(), Duration::from_secs(60));
    }
}
