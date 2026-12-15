//! The visualizer with real surfaces: an [`AppHandler`] that renders.
//!
//! The [`AppState`] decides what each instance shows; this module owns one
//! [`Renderer`] per surface and reconciles it with its instance on every
//! draw (preset, parameters, palette, settings) by comparing change counters.
//! Audio is analysed at most once per frame interval and shared by every
//! surface.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use sonolux_core::config::{Config, InstanceConfig, Mode, RenderConfig};
use sonolux_core::ipc::{ErrorKind, Request, Response};
use sonolux_core::output::OutputInfo;
use sonolux_core::palette::Rgb;
use sonolux_platform::{
    detect_environment, list_outputs, AppHandler, BackendChoice, DrawResult, Key, PlatformOptions,
    PlatformProxy, Size, SurfaceContext, SurfaceId, SurfaceSpec,
};
use sonolux_render::{ErrorThrottle, FrameInfo, RenderSettings, Renderer, Transition};

use super::audio::AudioInput;
use super::events::EventBus;
use super::instance::{Serials, TransitionKind};
use super::ipc_server::error;
use super::state::{load_library, AppState, Host, HostError, KeyAction, StateOptions};
use super::{
    handle_event, palette_selector, signals, user_preset_dirs, watch, AppEvent, EventSink, LaunchOptions,
};
use crate::accent;

/// The windowing side of [`AppState`]: creates and destroys surfaces.
#[derive(Debug, Default)]
struct PlatformHost {
    proxy: Option<PlatformProxy<AppEvent>>,
    outputs: Vec<OutputInfo>,
    /// Surfaces per instance, with the output each one is on.
    surfaces: HashMap<String, Vec<(SurfaceId, Option<String>)>>,
    window_size: Option<(u32, u32)>,
    /// The `[render]` settings the event loop was started with.
    started_render: Option<RenderConfig>,
}

impl PlatformHost {
    fn create(&mut self, spec: SurfaceSpec) -> Result<(SurfaceId, Option<String>), HostError> {
        let proxy =
            self.proxy.as_ref().ok_or_else(|| HostError::unsupported("the event loop is not running"))?;
        let output = spec.output.clone();
        let instance = spec.instance.clone();
        let id = proxy.create_surface(spec).map_err(|e| HostError::unsupported(e.to_string()))?;
        self.surfaces.entry(instance).or_default().push((id, output.clone()));
        Ok((id, output))
    }

    /// Create surfaces for outputs that appeared after the instance started.
    fn add_missing_surfaces(&mut self, cfg: &InstanceConfig) -> Vec<String> {
        let have: Vec<Option<String>> = self
            .surfaces
            .get(&cfg.name)
            .map(|v| v.iter().map(|(_, o)| o.clone()).collect())
            .unwrap_or_default();
        let specs = SurfaceSpec::for_instance(cfg, &self.outputs);
        for spec in specs.into_iter().filter(|s| !have.contains(&s.output)) {
            if let Err(e) = self.create(spec) {
                tracing::warn!("instance {:?}: {}", cfg.name, e.message);
            }
        }
        self.output_names(&cfg.name)
    }

    fn output_names(&self, instance: &str) -> Vec<String> {
        self.surfaces
            .get(instance)
            .map(|v| v.iter().map(|(_, o)| o.clone().unwrap_or_else(|| "default".into())).collect())
            .unwrap_or_default()
    }

    fn instance_of(&self, id: SurfaceId) -> Option<&str> {
        self.surfaces.iter().find(|(_, v)| v.iter().any(|(s, _)| *s == id)).map(|(name, _)| name.as_str())
    }

    fn is_first_surface(&self, instance: &str, id: SurfaceId) -> bool {
        self.surfaces.get(instance).and_then(|v| v.first()).is_some_and(|(s, _)| *s == id)
    }
}

impl Host for PlatformHost {
    fn outputs(&mut self) -> Result<Vec<OutputInfo>, HostError> {
        Ok(self.outputs.clone())
    }

    fn open(&mut self, cfg: &InstanceConfig) -> Result<Vec<String>, HostError> {
        let mut specs = SurfaceSpec::for_instance(cfg, &self.outputs);
        if specs.is_empty() {
            let names: Vec<&str> = self.outputs.iter().map(|o| o.name.as_str()).collect();
            return Err(HostError {
                kind: ErrorKind::NotFound,
                message: format!("no output matches {:?} (outputs: {})", cfg.output, names.join(", ")),
            });
        }
        if let Some(size) = self.window_size {
            for s in &mut specs {
                s.window_size = size;
            }
        }
        for spec in specs {
            self.create(spec)?;
        }
        Ok(self.output_names(&cfg.name))
    }

    fn close(&mut self, name: &str) {
        let Some(list) = self.surfaces.remove(name) else { return };
        if let Some(proxy) = &self.proxy {
            for (id, _) in list {
                let _ = proxy.destroy_surface(id);
            }
        }
    }

    fn quit(&mut self) {
        if let Some(proxy) = &self.proxy {
            let _ = proxy.quit();
        }
    }

    fn restart_needed(&self, _old: &RenderConfig, new: &RenderConfig) -> Vec<String> {
        // The platform's frame pacing, vsync, idle polling and X11
        // full-screen watcher are set up once, from the config the event
        // loop started with.
        let Some(started) = &self.started_render else { return Vec::new() };
        let mut keys = Vec::new();
        if new.fps != started.fps {
            keys.push("render.fps".to_owned());
        }
        if new.desktop_fps != started.desktop_fps {
            keys.push("render.desktop_fps".to_owned());
        }
        if new.vsync != started.vsync {
            keys.push("render.vsync".to_owned());
        }
        if new.idle_poll_hz != started.idle_poll_hz {
            keys.push("render.idle_poll_hz".to_owned());
        }
        // Turning it off applies at once; turning it on needs the watcher.
        if new.pause_on_fullscreen_app && !started.pause_on_fullscreen_app {
            keys.push("render.pause_on_fullscreen_app".to_owned());
        }
        keys
    }
}

/// Per-surface rendering state.
struct Surface {
    instance: String,
    renderer: Renderer,
    size: Size,
    transparent: bool,
    fullscreen: bool,
    mode: Mode,
    applied: Serials,
    library_serial: u64,
    config_serial: u64,
    last_draw: Option<Instant>,
    /// Rate limit for render errors that repeat every frame.
    render_errors: ErrorThrottle,
}

/// The application handler.
struct Glue {
    state: AppState,
    host: PlatformHost,
    surfaces: HashMap<SurfaceId, Surface>,
    audio: AudioInput,
    relay: Arc<signals::Relay>,
    opts: LaunchOptions,
    watcher: Option<watch::Watcher>,
    accent: Option<accent::Watcher>,
    epoch: Instant,
    last_analysis: Option<Instant>,
    min_analysis_interval: f32,
    audio_config_serial: u64,
    sensitivity_serial: u64,
    /// Why the requested instance could not start (`sonolux run`).
    start_error: Rc<RefCell<Option<String>>>,
    /// `set` requests waiting until the renderers tried the new preset.
    pending: Vec<PendingSwitch>,
    /// Per instance: the last preset serial a renderer applied, and the
    /// error if loading that preset failed.
    applied_presets: HashMap<String, (u64, Option<String>)>,
}

/// How long a `set` reply waits for a renderer to try the new preset (it
/// may be hidden and not drawing); after that the switch is reported as done.
const SWITCH_REPLY_TIMEOUT: Duration = Duration::from_secs(3);

/// A `set` request whose reply waits for the renderers: a preset that fails
/// to compile must be reported to the user, not swallowed.
struct PendingSwitch {
    reply: std::sync::mpsc::Sender<Response>,
    preset: String,
    /// (instance, preset serial to wait for).
    waits: Vec<(String, u64)>,
    deadline: Instant,
}

/// Log a render failure once, then at most once a minute with a repeat
/// count (a persistent failure would otherwise log every frame).
fn log_render_result(
    name: &str,
    errors: &mut ErrorThrottle,
    result: Result<(), sonolux_render::RenderError>,
    now: Instant,
) {
    match result {
        Ok(()) => {
            let missed = errors.success();
            if missed > 0 {
                tracing::info!("{name:?}: rendering recovered ({missed} more failures not logged)");
            }
        }
        Err(e) => match errors.report(&e, now) {
            Some(0) => tracing::warn!("{name:?}: {e}"),
            Some(n) => tracing::warn!("{name:?}: {e} (failed {n} more times since the last report)"),
            None => {}
        },
    }
}

fn settings_for(config: &Config, palette: &str, accent: Option<Rgb>) -> RenderSettings {
    let mut s = RenderSettings::from_config(config);
    s.palette = palette_selector(palette, accent);
    s
}

fn render_transition(t: TransitionKind) -> Transition {
    match t {
        TransitionKind::Cut => Transition::Cut,
        TransitionKind::Crossfade(_) => Transition::Crossfade(t.duration()),
    }
}

impl Glue {
    /// Analyse audio if enough time has passed; returns whether anything needs frames.
    fn analyse(&mut self, now: Instant) -> bool {
        let dt = self.last_analysis.map_or(0.0, |t| now.saturating_duration_since(t).as_secs_f32());
        if self.last_analysis.is_some() && dt < self.min_analysis_interval {
            return true;
        }
        self.last_analysis = Some(now);
        self.sync_config();
        self.audio.set_active(self.state.needs_audio());
        let frame = self.audio.update(dt);
        let active = self.state.tick(frame, dt, now);
        if self.state.audio != *self.audio.report() {
            self.state.audio = self.audio.report().clone();
        }
        active
    }

    /// Watch the desktop accent colour once something uses it.
    fn ensure_accent_watcher(&mut self) {
        if self.accent.is_some() || !self.state.uses_accent() {
            return;
        }
        let Some(proxy) = self.host.proxy.clone() else { return };
        match accent::Watcher::spawn(move |rgb| proxy.send_event(AppEvent::AccentChanged(rgb)).is_ok()) {
            Ok(w) => self.accent = Some(w),
            Err(e) => tracing::warn!("cannot watch the desktop accent colour: {e}"),
        }
    }

    fn sync_config(&mut self) {
        if self.state.config_serial() != self.audio_config_serial {
            self.audio_config_serial = self.state.config_serial();
            // `reload` re-reads the accent colour too.
            if let Some(w) = &self.accent {
                w.refresh();
            }
            self.audio.apply_config(self.state.config());
            let r = &self.state.config().render;
            self.min_analysis_interval = 0.5 / r.fps.max(r.desktop_fps).max(1) as f32;
        }
        let (sensitivity, serial) = self.state.sensitivity();
        if serial != self.sensitivity_serial {
            self.sensitivity_serial = serial;
            self.audio.set_sensitivity(sensitivity);
        }
    }

    /// Bring a surface's renderer in line with its instance.
    fn reconcile(&mut self, id: SurfaceId) {
        let Some(surface) = self.surfaces.get_mut(&id) else { return };
        let Some(inst) = self.state.instance(&surface.instance) else { return };
        let serials = inst.serials();
        let r = &mut surface.renderer;
        if surface.library_serial != self.state.library_serial() {
            surface.library_serial = self.state.library_serial();
            r.set_library(self.state.library().clone());
        }
        if surface.config_serial != self.state.config_serial() {
            surface.config_serial = self.state.config_serial();
            r.set_settings(settings_for(self.state.config(), inst.palette(), self.state.accent()));
        }
        let mut failure = None;
        if surface.applied.preset != serials.preset {
            surface.applied.preset = serials.preset;
            surface.applied.params = 0;
            let preset = inst.preset();
            // After a fall-back the renderer already shows this preset.
            let already = inst.reverted_serial() == Some(serials.preset) && r.current_preset() == preset;
            if !preset.is_empty() && !already {
                let result = r.set_preset(preset, render_transition(inst.transition));
                let error = result.err().map(|e| e.to_string());
                self.applied_presets.insert(surface.instance.clone(), (serials.preset, error));
                if let Some(e) = self.applied_presets.get(&surface.instance).and_then(|(_, e)| e.clone()) {
                    failure = Some((preset.to_owned(), e, r.current_preset().to_owned()));
                }
            }
        }
        if surface.applied.params != serials.params {
            surface.applied.params = serials.params;
            for (name, value) in inst.param_overrides() {
                if let Err(e) = r.set_param(name, value.clone()) {
                    tracing::debug!("{}: {e}", inst.name());
                }
            }
        }
        if surface.applied.palette != serials.palette {
            surface.applied.palette = serials.palette;
            r.set_palette(palette_selector(inst.palette(), self.state.accent()));
        }
        if surface.applied.osd != serials.osd {
            surface.applied.osd = serials.osd;
            // Desktop overlays stay clean: messages only on windows.
            if !surface.transparent && serials.osd > 0 {
                let osd = inst.osd();
                r.show_osd(&osd.title, &osd.subtitle, Duration::from_secs_f32(osd.secs));
            }
        }
        // Each preset change is tried once per surface, so this cannot spam.
        if let Some((preset, message, showing)) = failure {
            let name = surface.instance.clone();
            self.state.preset_failed(&name, &preset, &message, &showing);
        }
    }

    /// Handle a `set` request: switch, then answer once every renderer of the
    /// targeted instances tried the preset (or after a timeout).
    fn set_preset_request(&mut self, request: Request, reply: std::sync::mpsc::Sender<Response>) {
        let Request::SetPreset { instance, preset } = &request else { return };
        let (instance, preset) = (instance.clone(), preset.clone());
        let response = self.state.handle(request, &mut self.host);
        if response != Response::Ok {
            let _ = reply.send(response);
            return;
        }
        let rendered: Vec<&str> = self.surfaces.values().map(|s| s.instance.as_str()).collect();
        let waits: Vec<(String, u64)> = self
            .state
            .instances()
            .filter(|i| instance.as_deref().is_none_or(|n| i.name() == n))
            .filter(|i| rendered.contains(&i.name()))
            .map(|i| (i.name().to_owned(), i.serials().preset))
            .collect();
        if waits.is_empty() {
            let _ = reply.send(Response::Ok);
            return;
        }
        self.pending.push(PendingSwitch {
            reply,
            preset,
            waits,
            deadline: Instant::now() + SWITCH_REPLY_TIMEOUT,
        });
    }

    /// Answer the `set` requests whose renderers have tried the new preset.
    fn resolve_pending(&mut self, now: Instant) {
        if self.pending.is_empty() {
            return;
        }
        let state = &self.state;
        let applied = &self.applied_presets;
        self.pending.retain(|p| {
            let done = p.waits.iter().all(|(name, serial)| {
                state.instance(name).is_none() || applied.get(name).is_some_and(|(s, _)| s >= serial)
            });
            if !done && now < p.deadline {
                return true;
            }
            let errors: Vec<String> = p
                .waits
                .iter()
                .filter_map(|(name, serial)| match applied.get(name) {
                    Some((s, Some(e))) if s == serial => Some(e.clone()),
                    _ => None,
                })
                .collect();
            let response = match errors.first() {
                None => Response::Ok,
                Some(e) => {
                    let showing: Vec<String> = p
                        .waits
                        .iter()
                        .filter_map(|(n, _)| state.instance(n))
                        .map(|i| {
                            format!(
                                "{} keeps {}",
                                i.name(),
                                if i.preset().is_empty() { "nothing" } else { i.preset() }
                            )
                        })
                        .collect();
                    error(
                        ErrorKind::InvalidArgument,
                        format!("preset {:?} could not be loaded ({}): {e}", p.preset, showing.join(", ")),
                    )
                }
            };
            let _ = p.reply.send(response);
            false
        });
    }

    fn start_instances(&mut self) {
        if let Some(inst) = self.opts.instance.clone() {
            if let Err(e) = self.state.start(inst, &mut self.host) {
                *self.start_error.borrow_mut() = Some(e.message);
                self.host.quit();
            }
        } else if self.opts.daemon {
            self.state.start_configured(&mut self.host);
        }
    }

    fn wake(&self) {
        if let Some(p) = &self.host.proxy {
            let _ = p.wake();
        }
    }

    fn escape(&mut self, id: SurfaceId, name: &str) {
        let Some(surface) = self.surfaces.get(&id) else { return };
        let proxy = self.host.proxy.clone();
        match (surface.mode, surface.fullscreen) {
            // A window the user made full screen goes back to a window.
            (Mode::Window, true) => {
                if let Some(p) = proxy {
                    let _ = p.set_fullscreen(id, false);
                }
            }
            // A full-screen instance closes (and a standalone one quits).
            (Mode::Fullscreen, _) => {
                self.state.stop_instance(name, &mut self.host);
            }
            // A standalone window quits; daemon windows stay.
            _ if !self.state.is_daemon() => self.state.shutdown(&mut self.host),
            _ => {}
        }
    }
}

impl AppHandler<AppEvent> for Glue {
    fn started(&mut self, proxy: &PlatformProxy<AppEvent>) {
        self.host.proxy = Some(proxy.clone());
        let p = proxy.clone();
        let sink: EventSink = Arc::new(move |ev| p.send_event(ev).is_ok());
        if self.opts.watch {
            match watch::spawn(user_preset_dirs(), sink.clone()) {
                Ok(w) => self.watcher = Some(w),
                Err(e) => tracing::warn!("cannot watch preset directories: {e}"),
            }
        }
        self.start_instances();
        self.ensure_accent_watcher();
        self.relay.connect(sink);
    }

    fn surface_ready(&mut self, ctx: &mut SurfaceContext<'_>) {
        let id = ctx.id();
        let instance = ctx.instance().to_owned();
        let Some(inst) = self.state.instance(&instance) else {
            // The instance was stopped before its surface appeared.
            if let Some(p) = &self.host.proxy {
                let _ = p.destroy_surface(id);
            }
            return;
        };
        let settings = settings_for(self.state.config(), inst.palette(), self.state.accent());
        match Renderer::new(ctx.gl().clone(), self.state.library().clone(), settings) {
            Ok(renderer) => {
                tracing::debug!("{id} ready for {instance:?} ({}, {:?})", ctx.size(), ctx.mode());
                self.surfaces.insert(
                    id,
                    Surface {
                        instance,
                        renderer,
                        size: ctx.size(),
                        transparent: ctx.transparent(),
                        fullscreen: ctx.mode() == Mode::Fullscreen,
                        mode: inst.cfg.mode,
                        applied: Serials::default(),
                        library_serial: self.state.library_serial(),
                        config_serial: self.state.config_serial(),
                        last_draw: None,
                        render_errors: ErrorThrottle::default(),
                    },
                );
            }
            Err(e) => {
                // Close the surface rather than leave a blank one mapped.
                tracing::error!("{instance:?}: cannot create a renderer, closing {id}: {e}");
                if let Some(p) = &self.host.proxy {
                    let _ = p.destroy_surface(id);
                }
            }
        }
    }

    fn surface_resized(&mut self, id: SurfaceId, size: Size) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.size = size;
        }
    }

    fn surface_closed(&mut self, id: SurfaceId) {
        if let Some(mut s) = self.surfaces.remove(&id) {
            s.renderer.destroy();
        }
        let Some(name) = self.host.instance_of(id).map(str::to_owned) else {
            return; // closed on purpose through Host::close
        };
        if let Some(list) = self.host.surfaces.get_mut(&name) {
            list.retain(|(s, _)| *s != id);
        }
        let outputs = self.host.output_names(&name);
        let desktop = self.state.instance(&name).is_some_and(|i| i.cfg.mode == Mode::Desktop);
        if let Some(inst) = self.state.instance_mut(&name) {
            inst.outputs = outputs.clone();
        }
        // A closed window ends its instance; desktop surfaces vanish with
        // unplugged monitors and come back with them.
        if outputs.is_empty() && !desktop {
            self.host.surfaces.remove(&name);
            self.state.surfaces_closed(&name, &mut self.host);
        }
    }

    fn draw(&mut self, ctx: &mut SurfaceContext<'_>, now: Instant) -> DrawResult {
        let id = ctx.id();
        self.analyse(now);
        // The platform presents after every draw (see `AppHandler::draw`):
        // every path below leaves a complete frame.
        let Some(name) = self.surfaces.get(&id).map(|s| s.instance.clone()) else {
            ctx.clear(); // no renderer (yet): a defined, empty frame
            return DrawResult::Idle;
        };
        let (resting, paused, opacity, backdrop) = match self.state.instance(&name) {
            Some(i) => (i.is_resting(), i.paused || i.occluded, i.effective_opacity(), i.cfg.backdrop),
            None => {
                ctx.clear();
                return DrawResult::Idle;
            }
        };
        // Paused/occluded: keep the last picture without advancing it (but
        // render one frame for a new on-screen message, e.g. "Paused"). The
        // platform only asks while idle when it must present (configure,
        // resize, expose, a new surface...), so re-present the frozen frame.
        let serials = self.state.instance(&name).map(|i| i.serials());
        let applied = self.surfaces.get(&id).map(|s| s.applied);
        let osd_pending = serials.map(|s| s.osd) != applied.map(|s| s.osd);
        // A preset chosen while paused is loaded (and shown) right away, so
        // a broken one is reported to whoever asked for it.
        let preset_pending = serials.map(|s| s.preset) != applied.map(|s| s.preset);
        if paused && !osd_pending && !preset_pending {
            if let Some(surface) = self.surfaces.get_mut(&id) {
                let size = ctx.size();
                let info = FrameInfo {
                    time: now.saturating_duration_since(self.epoch).as_secs_f64(),
                    delta: 0.0,
                    width: size.width,
                    height: size.height,
                    opacity,
                    transparent: surface.transparent,
                    backdrop,
                };
                let result = surface.renderer.present(self.audio.frame(), &info, None);
                if result.is_err() {
                    ctx.clear();
                }
                log_render_result(&name, &mut surface.render_errors, result, now);
            }
            return DrawResult::Idle;
        }
        self.reconcile(id);
        self.resolve_pending(now);
        let first = self.host.is_first_surface(&name, id);
        let Some(inst) = self.state.instance_mut(&name) else { return DrawResult::Idle };
        if first {
            inst.fps.frame(now);
        }
        let opacity = inst.effective_opacity();
        let backdrop = inst.cfg.backdrop;
        let Some(surface) = self.surfaces.get_mut(&id) else { return DrawResult::Idle };
        let delta = surface.last_draw.map_or(1.0 / 60.0, |t| now.saturating_duration_since(t).as_secs_f32());
        surface.last_draw = Some(now);
        let size = ctx.size();
        surface.size = size;
        let info = FrameInfo {
            time: now.saturating_duration_since(self.epoch).as_secs_f64(),
            delta,
            width: size.width,
            height: size.height,
            opacity,
            transparent: surface.transparent,
            backdrop,
        };
        let result = surface.renderer.render(self.audio.frame(), &info, None);
        log_render_result(&name, &mut surface.render_errors, result, now);
        // The last (fully faded) frame has been drawn: rest until sound
        // returns, unless a message is still fading out.
        if paused || (resting && !surface.renderer.osd_visible()) {
            DrawResult::Idle
        } else {
            DrawResult::Continue
        }
    }

    fn key(&mut self, id: SurfaceId, key: Key, proxy: &PlatformProxy<AppEvent>) {
        let Some(name) = self.surfaces.get(&id).map(|s| s.instance.clone()) else { return };
        let action = match key {
            Key::Left => Some(KeyAction::Previous),
            Key::Right => Some(KeyAction::Next),
            Key::Space => Some(KeyAction::Random),
            Key::P => Some(KeyAction::TogglePause),
            Key::H => Some(KeyAction::Help),
            Key::Up => Some(KeyAction::SensitivityUp),
            Key::Down => Some(KeyAction::SensitivityDown),
            Key::F | Key::F11 => {
                if let Some(s) = self.surfaces.get(&id) {
                    let _ = proxy.set_fullscreen(id, !s.fullscreen);
                }
                None
            }
            Key::Escape => {
                self.escape(id, &name);
                None
            }
            Key::Q => {
                if self.state.is_daemon() {
                    self.state.stop_instance(&name, &mut self.host);
                } else {
                    self.state.shutdown(&mut self.host);
                }
                None
            }
            _ => None,
        };
        if let Some(action) = action {
            self.state.key_action(&name, action);
        }
        let _ = proxy.wake();
    }

    fn user_event(&mut self, event: AppEvent, proxy: &PlatformProxy<AppEvent>) {
        match event {
            AppEvent::Request(request @ Request::SetPreset { .. }, reply) => {
                self.set_preset_request(request, reply);
            }
            event => handle_event(&mut self.state, &mut self.host, event),
        }
        self.ensure_accent_watcher();
        let _ = proxy.wake();
    }

    fn idle_tick(&mut self, now: Instant) -> DrawResult {
        self.resolve_pending(now);
        if !self.pending.is_empty() {
            // Renderers still have to try a preset someone asked for.
            return DrawResult::Continue;
        }
        if self.analyse(now) {
            DrawResult::Continue
        } else {
            DrawResult::Idle
        }
    }

    fn occlusion_changed(&mut self, id: SurfaceId, occluded: bool) {
        let Some(name) = self.surfaces.get(&id).map(|s| s.instance.clone()) else { return };
        tracing::debug!(
            "{name:?} {}",
            if occluded { "hidden by a full-screen app" } else { "visible again" }
        );
        self.state.set_occluded(&name, occluded);
        if !occluded {
            self.wake();
        }
    }

    fn outputs_changed(&mut self, outputs: &[OutputInfo], _proxy: &PlatformProxy<AppEvent>) {
        self.host.outputs = outputs.to_vec();
        let desktop: Vec<InstanceConfig> =
            self.state.instances().filter(|i| i.cfg.mode == Mode::Desktop).map(|i| i.cfg.clone()).collect();
        for cfg in desktop {
            let names = self.host.add_missing_surfaces(&cfg);
            if let Some(inst) = self.state.instance_mut(&cfg.name) {
                inst.outputs = names;
            }
        }
    }

    fn fullscreen_changed(&mut self, id: SurfaceId, fullscreen: bool) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.fullscreen = fullscreen;
        }
    }
}

/// A lost connection to the compositor or X server (killed, crashed,
/// session over) becomes one clear message with its own exit status.
fn explain_platform_error(e: sonolux_platform::PlatformError) -> anyhow::Error {
    use sonolux_platform::PlatformError as P;
    let detail = match &e {
        P::Wayland(m) | P::X11(m) | P::EventLoop(m) => m.to_ascii_lowercase(),
        _ => return anyhow!("{e}"),
    };
    let lost =
        ["broken pipe", "connection reset", "io error", "i/o error", "connection closed", "connection lost"]
            .iter()
            .any(|needle| detail.contains(needle));
    if lost {
        crate::commands::ExitError::new(
            crate::commands::EXIT_DISPLAY_GONE,
            format!("the display server went away ({e}); stopping"),
        )
        .into()
    } else {
        anyhow!("{e}")
    }
}

/// Run the visualizer with real surfaces until quit.
pub fn run(opts: &LaunchOptions, bus: &EventBus, relay: &Arc<signals::Relay>) -> Result<()> {
    let user_dirs = user_preset_dirs();
    let library = Arc::new(load_library(&user_dirs));
    for e in library.errors() {
        tracing::warn!("preset error: {e}");
    }
    let env = detect_environment();
    let wants_desktop = match &opts.instance {
        Some(inst) => inst.mode == Mode::Desktop,
        None => opts.daemon,
    };
    let mut platform_opts = PlatformOptions::from_render_config(&opts.config.render);
    platform_opts.expect_desktop = wants_desktop;
    platform_opts.exit_when_no_surfaces = false;
    if let Some(b) = std::env::var("SONOLUX_BACKEND").ok().filter(|b| !b.is_empty()) {
        platform_opts.backend = b.parse::<BackendChoice>().map_err(|e| anyhow!("SONOLUX_BACKEND: {e}"))?;
    }
    let backend = match platform_opts.backend {
        BackendChoice::Auto if wants_desktop => env.recommended,
        BackendChoice::Auto => env.recommended_window,
        other => Some(other),
    };
    let compositor = env
        .compositor
        .clone()
        .or(env.x11_wm.clone())
        .or(env.desktop.clone())
        .unwrap_or_else(|| "unknown".into());
    let state = AppState::new(
        opts.config.clone(),
        library,
        StateOptions {
            config_path: opts.config_path.clone(),
            user_preset_dirs: user_dirs,
            daemon: opts.daemon,
            overrides: opts.overrides.clone(),
            platform: backend.map_or_else(|| "none".to_owned(), |b| b.to_string()),
            compositor,
        },
        bus.clone(),
    );
    let host = PlatformHost {
        proxy: None,
        outputs: list_outputs().unwrap_or_else(|e| {
            tracing::warn!("cannot list outputs: {e}");
            Vec::new()
        }),
        surfaces: HashMap::new(),
        window_size: opts.window_size,
        started_render: Some(opts.config.render.clone()),
    };
    let audio = AudioInput::start(state.config());
    let mut state = state;
    state.audio = audio.report().clone();
    let fps = state.config().render.fps.max(state.config().render.desktop_fps).max(1);
    let start_error = Rc::new(RefCell::new(None));
    let glue = Glue {
        audio_config_serial: state.config_serial(),
        sensitivity_serial: state.sensitivity().1,
        state,
        host,
        surfaces: HashMap::new(),
        audio,
        relay: relay.clone(),
        opts: opts.clone(),
        watcher: None,
        accent: None,
        epoch: Instant::now(),
        last_analysis: None,
        min_analysis_interval: 0.5 / fps as f32,
        start_error: start_error.clone(),
        pending: Vec::new(),
        applied_presets: HashMap::new(),
    };
    sonolux_platform::run(Vec::new(), platform_opts, glue).map_err(explain_platform_error)?;
    match start_error.take() {
        Some(e) => Err(anyhow!(e)),
        None => Ok(()),
    }
}
