//! A fake Sonolux daemon for developing and testing the control panel.
//!
//! It speaks the real IPC protocol (`sonolux_core::ipc`) on the usual socket
//! (or `SONOLUX_SOCKET`), serves the built-in preset metadata plus a set of
//! plausible fakes, keeps instance state, pushes events, and streams animated
//! audio levels that follow a 120 BPM song with a quiet break.
//!
//! ```sh
//! SONOLUX_SOCKET=/tmp/sonolux-mock.sock cargo run -p sonolux-gui --example mock_daemon
//! SONOLUX_SOCKET=/tmp/sonolux-mock.sock cargo run -p sonolux-gui
//! ```
//!
//! Flags: `--no-instances`, `--two` (a second instance), `--rotate SECS`
//! (auto-advance the playlist), `--silent` (no music).

// Handlers return the daemon's own `Response` as the error type: that is what
// goes on the wire, and this is a test tool, not a hot path.
#![allow(clippy::result_large_err)]

use std::io::BufReader;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use sonolux_core::config::{InstanceConfig, Layer, Mode};
use sonolux_core::ipc::{
    read_message, write_message, AudioState, ClientMessage, ErrorKind, Event, InstanceStatus, PaletteInfo,
    PresetInfo, Request, Response, ServerMessage, StatusInfo,
};
use sonolux_core::output::OutputInfo;
use sonolux_core::preset::{Category, Cost, ParamKind, ParamSpec, ParamValue, PresetLibrary};

struct Subscriber {
    stream: UnixStream,
    levels: bool,
}

struct Mock {
    presets: Vec<PresetInfo>,
    palettes: Vec<PaletteInfo>,
    outputs: Vec<OutputInfo>,
    instances: Vec<InstanceStatus>,
    subscribers: Vec<Subscriber>,
    started: Instant,
    silent: bool,
}

type Shared = Arc<Mutex<Mock>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Mock> {
    // A panicking client thread must not take the whole mock down.
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let rotate = args
        .iter()
        .position(|a| a == "--rotate")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse::<f32>().ok());

    let library = PresetLibrary::builtin();
    let palettes: Vec<PaletteInfo> = library.palettes().map(PaletteInfo::from_palette).collect();
    let mut presets: Vec<PresetInfo> = PresetInfo::list(&library);
    // The fakes only stand in when there are no real presets, so screenshots
    // show the real gallery (and its real count).
    let fakes = if presets.is_empty() { fake_presets() } else { Vec::new() };
    for fake in fakes {
        if !presets.iter().any(|p| p.id == fake.id) {
            presets.push(fake);
        }
    }
    let outputs = vec![
        output("DP-1", "Dell U2723QE", 0, 2560, 1440, true),
        output("HDMI-A-1", "LG 27GL850", 2560, 1920, 1080, false),
    ];
    let mut mock = Mock {
        presets,
        palettes,
        outputs,
        instances: Vec::new(),
        subscribers: Vec::new(),
        started: Instant::now(),
        silent: flag("--silent"),
    };
    if !flag("--no-instances") {
        let first = mock.pick_transparent(0);
        let mut desktop = mock.new_instance("desktop", Mode::Desktop, "all", &first);
        desktop.opacity = 0.9;
        mock.instances.push(desktop);
        if flag("--two") {
            let p = mock.pick_transparent(3);
            let mut corner = mock.new_instance("corner", Mode::Desktop, "DP-1", &p);
            corner.paused = true;
            mock.instances.push(corner);
        }
    }
    let shared: Shared = Arc::new(Mutex::new(mock));

    let path = sonolux_core::paths::socket_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    eprintln!("mock daemon listening on {}", path.display());

    {
        let shared = shared.clone();
        std::thread::spawn(move || levels_loop(&shared));
    }
    if let Some(secs) = rotate {
        let shared = shared.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs_f32(secs.max(1.0)));
            let mut m = lock(&shared);
            let names: Vec<String> = m.instances.iter().map(|i| i.name.clone()).collect();
            for name in names {
                let _ = m.step_preset(&name, 1);
            }
        });
    }
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let shared = shared.clone();
        let path = path.clone();
        std::thread::spawn(move || {
            if let Err(e) = serve(stream, &shared, &path) {
                eprintln!("client error: {e}");
            }
        });
    }
    Ok(())
}

fn output(name: &str, desc: &str, x: i32, w: u32, h: u32, primary: bool) -> OutputInfo {
    OutputInfo {
        name: name.into(),
        description: desc.into(),
        x,
        y: 0,
        width: w,
        height: h,
        scale: 1.0,
        refresh_mhz: 60_000,
        primary,
    }
}

fn serve(
    stream: UnixStream,
    shared: &Shared,
    path: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream.try_clone()?;
    while let Some(msg) = read_message::<_, ClientMessage>(&mut reader)? {
        let quit = matches!(msg.request, Request::Quit);
        let subscribe = match msg.request {
            Request::Subscribe { levels } => Some(levels),
            _ => None,
        };
        let response = {
            let mut m = lock(shared);
            m.handle(msg.request)
        };
        write_message(&mut writer, &ServerMessage::response(msg.id, response))?;
        if let Some(levels) = subscribe {
            lock(shared).subscribers.push(Subscriber { stream: stream.try_clone()?, levels });
        }
        if quit {
            lock(shared).broadcast(Event::ShuttingDown);
            let _ = std::fs::remove_file(path);
            std::thread::sleep(Duration::from_millis(100));
            std::process::exit(0);
        }
    }
    Ok(())
}

fn not_found(message: String) -> Response {
    Response::Error { kind: ErrorKind::NotFound, message }
}

fn invalid(message: String) -> Response {
    Response::Error { kind: ErrorKind::InvalidArgument, message }
}

impl Mock {
    fn status(&self) -> StatusInfo {
        let silent = self.silent || section(self.started.elapsed().as_secs_f32()) == Section::Silence;
        StatusInfo {
            version: "0.1.0-mock".into(),
            pid: std::process::id(),
            uptime_secs: self.started.elapsed().as_secs(),
            audio_backend: "pulse".into(),
            audio_device: "Monitor of Built-in Audio Analog Stereo".into(),
            audio_state: if silent { AudioState::Silent } else { AudioState::Playing },
            platform: "x11".into(),
            compositor: "mock".into(),
            graphics: None,
            instances: self
                .instances
                .iter()
                .map(|i| {
                    let mut i = i.clone();
                    if silent && !i.paused {
                        i.idle = true;
                        i.fps = 0.0;
                    } else if i.paused {
                        i.fps = 0.0;
                    }
                    i
                })
                .collect(),
        }
    }

    fn preset(&self, id: &str) -> Option<&PresetInfo> {
        self.presets.iter().find(|p| p.id == id)
    }

    fn pick_transparent(&self, nth: usize) -> String {
        let mut ids: Vec<&PresetInfo> = self.presets.iter().filter(|p| p.transparent).collect();
        ids.sort_by_key(|p| p.name.clone());
        ids.get(nth % ids.len().max(1)).map_or_else(|| "aurora-ribbons".into(), |p| p.id.clone())
    }

    fn new_instance(&self, name: &str, mode: Mode, output: &str, preset: &str) -> InstanceStatus {
        let outputs = match output {
            "all" | "*" => self.outputs.iter().map(|o| o.name.clone()).collect(),
            "primary" => self.outputs.iter().filter(|o| o.primary).map(|o| o.name.clone()).collect(),
            other => vec![other.to_owned()],
        };
        InstanceStatus {
            name: name.into(),
            mode,
            outputs,
            preset: preset.into(),
            params: self.defaults(preset),
            palette: "preset".into(),
            paused: false,
            idle: false,
            fps: if mode == Mode::Fullscreen { 59.9 } else { 60.0 },
            opacity: 1.0,
            allow_opaque_presets: false,
            anchor: None,
            problem: None,
            layer: (mode == Mode::Desktop).then_some(Layer::Top),
            background: None,
            background_error: None,
            kept: false,
            config: (mode == Mode::Desktop).then(|| {
                Box::new(InstanceConfig {
                    name: name.into(),
                    mode,
                    output: output.into(),
                    ..InstanceConfig::default()
                })
            }),
        }
    }

    fn defaults(&self, preset: &str) -> Vec<(String, ParamValue)> {
        self.preset(preset)
            .map_or_else(Vec::new, |p| p.params.iter().map(|s| (s.id.clone(), s.default.clone())).collect())
    }

    /// Names of the targeted instances, or an error response.
    fn targets(&self, instance: &Option<String>) -> Result<Vec<String>, Response> {
        match instance {
            None => Ok(self.instances.iter().map(|i| i.name.clone()).collect()),
            Some(name) if self.instances.iter().any(|i| &i.name == name) => Ok(vec![name.clone()]),
            Some(name) => Err(not_found(format!("No instance called \u{201c}{name}\u{201d} is running."))),
        }
    }

    fn set_preset(&mut self, name: &str, preset: &str) {
        let params = self.defaults(preset);
        if let Some(i) = self.instances.iter_mut().find(|i| i.name == name) {
            i.preset = preset.to_owned();
            i.params = params;
        }
        self.broadcast(Event::PresetChanged { instance: name.into(), preset: preset.into() });
    }

    fn step_preset(&mut self, name: &str, delta: isize) -> Result<(), Response> {
        let inst =
            self.instances.iter().find(|i| i.name == name).cloned().ok_or_else(|| not_found(name.into()))?;
        let mut ids: Vec<&PresetInfo> =
            self.presets.iter().filter(|p| inst.mode != Mode::Desktop || p.transparent).collect();
        ids.sort_by_key(|p| p.name.clone());
        let pos = ids.iter().position(|p| p.id == inst.preset).unwrap_or(0) as isize;
        let next = ids[((pos + delta).rem_euclid(ids.len() as isize)) as usize].id.clone();
        self.set_preset(name, &next);
        Ok(())
    }

    fn handle(&mut self, request: Request) -> Response {
        match self.try_handle(request) {
            Ok(r) | Err(r) => r,
        }
    }

    fn try_handle(&mut self, request: Request) -> Result<Response, Response> {
        Ok(match request {
            Request::Ping => Response::Pong { version: "0.1.0-mock".into() },
            Request::Status => Response::Status(self.status()),
            Request::ListPresets => Response::Presets(self.presets.clone()),
            Request::ListPalettes => Response::Palettes(self.palettes.clone()),
            Request::ListInstances => Response::Instances(self.status().instances),
            Request::ListOutputs => Response::Outputs(self.outputs.clone()),
            Request::SetPreset { instance, preset } => {
                let Some(info) = self.preset(&preset).cloned() else {
                    return Err(not_found(format!("No preset called \u{201c}{preset}\u{201d}.")));
                };
                for name in self.targets(&instance)? {
                    let desktop = self.instances.iter().any(|i| i.name == name && i.mode == Mode::Desktop);
                    if desktop && !info.transparent && instance.is_some() {
                        return Err(Response::Error {
                            kind: ErrorKind::Unsupported,
                            message: format!(
                                "{} has no transparent background, so it can't run as a desktop layer. Open it full screen instead.",
                                info.name
                            ),
                        });
                    }
                    if !desktop || info.transparent {
                        self.set_preset(&name, &preset);
                    }
                }
                Response::Ok
            }
            Request::Keep { instance, keep } => {
                for name in self.targets(&instance)? {
                    if let Some(i) = self.instances.iter_mut().find(|i| i.name == name) {
                        i.kept = keep;
                    }
                }
                Response::Ok
            }
            Request::Next { instance } => self.step_all(&instance, 1)?,
            Request::Previous { instance } => self.step_all(&instance, -1)?,
            Request::Random { instance } => {
                let jump = 2 + (self.started.elapsed().as_millis() % 7) as isize;
                self.step_all(&instance, jump)?
            }
            Request::SetParam { instance, name, value } => {
                for target in self.targets(&instance)? {
                    let inst = self
                        .instances
                        .iter()
                        .find(|i| i.name == target)
                        .cloned()
                        .ok_or_else(|| not_found(target.clone()))?;
                    let spec = self
                        .preset(&inst.preset)
                        .and_then(|p| p.params.iter().find(|s| s.id == name))
                        .cloned()
                        .ok_or_else(|| {
                            not_found(format!("{} has no parameter \u{201c}{name}\u{201d}.", inst.preset))
                        })?;
                    let value = spec.coerce(&value).map_err(invalid)?;
                    if let Some(i) = self.instances.iter_mut().find(|i| i.name == target) {
                        match i.params.iter_mut().find(|(k, _)| *k == name) {
                            Some(slot) => slot.1 = value.clone(),
                            None => i.params.push((name.clone(), value.clone())),
                        }
                    }
                }
                Response::Ok
            }
            Request::SetPalette { instance, palette } => {
                let known = matches!(palette.as_str(), "preset" | "auto" | "accent")
                    || palette
                        .parse::<sonolux_core::palette::PaletteChoice>()
                        .is_ok_and(|_| palette.starts_with('#'))
                    || self.palettes.iter().any(|p| p.id == palette);
                if !known {
                    return Err(not_found(format!("No palette called \u{201c}{palette}\u{201d}.")));
                }
                for name in self.targets(&instance)? {
                    if let Some(i) = self.instances.iter_mut().find(|i| i.name == name) {
                        i.palette = palette.clone();
                    }
                }
                Response::Ok
            }
            Request::Pause { instance } => self.pause_all(&instance, Some(true))?,
            Request::Resume { instance } => self.pause_all(&instance, Some(false))?,
            Request::TogglePause { instance } => self.pause_all(&instance, None)?,
            Request::SetOpacity { instance, opacity } => {
                if !(0.0..=1.0).contains(&opacity) {
                    return Err(invalid("Opacity must be between 0 and 1.".into()));
                }
                for name in self.targets(&instance)? {
                    if let Some(i) = self.instances.iter_mut().find(|i| i.name == name) {
                        i.opacity = opacity;
                    }
                }
                Response::Ok
            }
            Request::OpenStream { .. } => {
                return Err(Response::Error {
                    kind: ErrorKind::Unsupported,
                    message: "the mock daemon does not stream".into(),
                })
            }
            Request::SetBackground { instance, image, fit } => {
                for name in self.targets(&instance)? {
                    if let Some(i) = self.instances.iter_mut().find(|i| i.name == name) {
                        let fit = fit.or(i.background.as_ref().map(|(_, f)| *f)).unwrap_or_default();
                        i.background = image.clone().map(|img| (img, fit));
                    }
                }
                Response::Ok
            }
            Request::SetLayer { instance, layer } => {
                for name in self.targets(&instance)? {
                    if let Some(i) =
                        self.instances.iter_mut().find(|i| i.name == name && i.mode == Mode::Desktop)
                    {
                        i.layer = Some(layer);
                        if let Some(c) = i.config.as_deref_mut() {
                            c.layer = layer;
                        }
                    }
                }
                Response::Ok
            }
            Request::StartInstance { instance } => {
                self.start(&instance)?;
                Response::Ok
            }
            Request::UpdateInstance { instance, saved: _ } => {
                let outputs =
                    self.new_instance(&instance.name, instance.mode, &instance.output, "bars").outputs;
                let Some(i) = self.instances.iter_mut().find(|i| i.name == instance.name) else {
                    return Err(not_found(format!(
                        "No instance called \u{201c}{}\u{201d} is running.",
                        instance.name
                    )));
                };
                if i.mode != instance.mode {
                    return Err(invalid("Only the settings can change, not the mode.".into()));
                }
                i.outputs = outputs;
                i.opacity = instance.opacity;
                i.layer = Some(instance.layer);
                i.anchor = Some(instance.anchor);
                i.config = Some(Box::new(instance));
                Response::Ok
            }
            Request::StopInstance { name } => {
                let before = self.instances.len();
                self.instances.retain(|i| i.name != name);
                if self.instances.len() == before {
                    return Err(not_found(format!("No instance called \u{201c}{name}\u{201d} is running.")));
                }
                self.broadcast(Event::InstanceStopped { instance: name });
                Response::Ok
            }
            Request::OpenFullscreen { output, preset } => {
                let output = output.unwrap_or_else(|| "primary".into());
                let name = format!("fullscreen-{}", output.to_lowercase());
                if self.instances.iter().any(|i| i.name == name) {
                    return Err(invalid(format!("Full screen is already open on {output}.")));
                }
                let preset = preset.unwrap_or_else(|| self.pick_transparent(5));
                let inst = self.new_instance(&name, Mode::Fullscreen, &output, &preset);
                self.instances.push(inst);
                self.broadcast(Event::InstanceStarted { instance: name });
                Response::Ok
            }
            Request::ReloadConfig | Request::SyncConfig => {
                self.broadcast(Event::ConfigReloaded);
                Response::Ok
            }
            Request::Usage => Response::Usage(Box::new(fake_usage())),
            Request::ReloadPresets | Request::Subscribe { .. } | Request::Quit => Response::Ok,
        })
    }

    fn step_all(&mut self, instance: &Option<String>, delta: isize) -> Result<Response, Response> {
        for name in self.targets(instance)? {
            self.step_preset(&name, delta)?;
        }
        Ok(Response::Ok)
    }

    /// `Some(state)` sets pause, `None` toggles.
    fn pause_all(&mut self, instance: &Option<String>, state: Option<bool>) -> Result<Response, Response> {
        for name in self.targets(instance)? {
            let Some(i) = self.instances.iter_mut().find(|i| i.name == name) else { continue };
            i.paused = state.unwrap_or(!i.paused);
            let paused = i.paused;
            self.broadcast(Event::PausedChanged { instance: name, paused });
        }
        Ok(Response::Ok)
    }

    fn start(&mut self, cfg: &InstanceConfig) -> Result<(), Response> {
        if self.instances.iter().any(|i| i.name == cfg.name) {
            return Err(invalid(format!(
                "An instance called \u{201c}{}\u{201d} is already running.",
                cfg.name
            )));
        }
        let preset = cfg.preset.clone().unwrap_or_else(|| self.pick_transparent(self.instances.len() + 2));
        let mut inst = self.new_instance(&cfg.name, cfg.mode, &cfg.output, &preset);
        inst.opacity = cfg.opacity;
        if cfg.mode == Mode::Desktop {
            inst.layer = Some(cfg.layer);
            inst.anchor = Some(cfg.anchor);
            inst.config = Some(Box::new(cfg.clone()));
        }
        self.instances.push(inst);
        self.broadcast(Event::InstanceStarted { instance: cfg.name.clone() });
        Ok(())
    }

    fn broadcast(&mut self, event: Event) {
        let msg = ServerMessage::event(event);
        let is_levels = matches!(msg.event, Some(Event::Levels { .. }));
        self.subscribers.retain_mut(|s| {
            if is_levels && !s.levels {
                return true;
            }
            write_message(&mut s.stream, &msg).is_ok()
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Intro,
    Groove,
    Breakdown,
    Drop,
    Silence,
}

/// Song structure, looping every 50 s (like tools/gen_test_song.py).
/// A plausible week: music most evenings, a long Saturday, Bars on the
/// desktop and Edge Glow on top, with software rendering since Thursday.
fn fake_usage() -> sonolux_core::usage::UsageReport {
    use sonolux_core::usage::{PresetShare, Sample, UsageHistory, UsageReport, SLOT_SECS};
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let offset = sonolux_core::usage::view::local_offset(now);
    let mut h = UsageHistory::default();
    let start = now - 7 * 86_400;
    let mut t = start - start.rem_euclid(SLOT_SECS);
    while t < now {
        let local = t + offset;
        let hour = local.rem_euclid(86_400) / 3600;
        let days_ago = (now - t) / 86_400;
        let weekend = matches!((local.div_euclid(86_400) + 3).rem_euclid(7), 5 | 6);
        let playing = (18..23).contains(&hour)
            || (weekend && (11..17).contains(&hour))
            || ((9..11).contains(&hour) && days_ago % 2 == 0);
        let software = days_ago < 3;
        let wobble = 0.8 + 0.4 * ((t / SLOT_SECS) % 7) as f64 / 6.0;
        let end = (t + SLOT_SECS).min(now);
        let secs = (end - t) as f64;
        if playing {
            let cores = if software { 1.2 } else { 0.12 } * wobble;
            let presets = [
                PresetShare { preset: "bars".into(), weight: 3.0, frames: 13_500 },
                PresetShare { preset: "edge-glow".into(), weight: 2.0, frames: 13_500 },
                PresetShare {
                    preset: if hour % 2 == 0 { "aurora" } else { "nebula" }.into(),
                    weight: 0.6,
                    frames: 4_000,
                },
            ];
            h.record(&Sample {
                end: end as f64,
                secs,
                cpu_secs: cores * secs,
                frames: 31_000,
                software,
                presets: &presets,
            });
        } else if hour >= 8 {
            h.record(&Sample { end: end as f64, secs, cpu_secs: 0.004 * secs, ..Sample::default() });
        }
        t += SLOT_SECS;
    }
    h.sort_presets();
    UsageReport {
        slots: h.slots,
        now_cores: Some(1.62),
        cpus: 8,
        software: true,
        drawing: true,
        saved: true,
        switched_off: false,
        at: now,
    }
}

fn section(t: f32) -> Section {
    match t % 50.0 {
        x if x < 6.0 => Section::Intro,
        x if x < 22.0 => Section::Groove,
        x if x < 30.0 => Section::Breakdown,
        x if x < 42.0 => Section::Drop,
        x if x < 45.0 => Section::Silence,
        _ => Section::Intro,
    }
}

/// Stream plausible levels at ~15 Hz: a 120 BPM kick, swelling mids, hats.
fn levels_loop(shared: &Shared) {
    let mut noise = 0x2545_f491_4f6c_dd1du64;
    let mut rand = move || {
        noise ^= noise << 13;
        noise ^= noise >> 7;
        noise ^= noise << 17;
        (noise >> 40) as f32 / (1u64 << 24) as f32
    };
    loop {
        std::thread::sleep(Duration::from_millis(66));
        let mut m = lock(shared);
        let t = m.started.elapsed().as_secs_f32();
        let sec = if m.silent { Section::Silence } else { section(t) };
        let beat_phase = (t * 2.0).fract(); // 120 BPM
        let kick = (-beat_phase * 9.0).exp();
        let (gain, has_kick) = match sec {
            Section::Intro => (0.45, false),
            Section::Groove => (0.75, true),
            Section::Breakdown => (0.5, false),
            Section::Drop => (1.0, true),
            Section::Silence => (0.0, false),
        };
        let swell = 0.6 + 0.4 * (t * 0.7).sin();
        let bass = gain * if has_kick { 0.25 + 0.75 * kick } else { 0.35 + 0.1 * (t * 3.0).sin() };
        let mid = gain * (0.35 + 0.35 * swell + 0.15 * rand());
        let treble = gain * (0.2 + 0.35 * ((t * 8.0).fract() < 0.5) as u8 as f32 + 0.2 * rand());
        let energy = gain * (0.45 + 0.35 * kick * has_kick as u8 as f32 + 0.1 * swell);
        let beat = if has_kick && beat_phase < 0.12 { 1.0 - beat_phase * 4.0 } else { 0.0 };
        m.broadcast(Event::Levels {
            energy: energy.min(1.0),
            bass: bass.min(1.0),
            mid: mid.min(1.0),
            treble: treble.min(1.0),
            beat: beat.max(0.0),
        });
    }
}

fn param(
    id: &str,
    label: &str,
    kind: ParamKind,
    default: ParamValue,
    range: Option<(f32, f32, f32)>,
    help: &str,
) -> ParamSpec {
    ParamSpec {
        id: id.into(),
        label: label.into(),
        kind,
        default,
        min: range.map(|r| r.0),
        max: range.map(|r| r.1),
        step: range.map(|r| r.2),
        description: (!help.is_empty()).then(|| help.to_owned()),
    }
}

/// Stand-ins until the real presets land.
fn fake_presets() -> Vec<PresetInfo> {
    use ParamKind::*;
    let speed = || {
        param("speed", "Speed", Float, ParamValue::Float(1.0), Some((0.1, 3.0, 0.05)), "How fast it moves.")
    };
    let mirror = || param("mirror", "Mirror", Bool, ParamValue::Bool(true), None, "Mirror left and right.");
    let bars = || param("bars", "Bars", Int, ParamValue::Int(64), Some((8.0, 256.0, 1.0)), "Number of bars.");
    let glow = || param("glow", "Glow", Float, ParamValue::Float(0.6), Some((0.0, 2.0, 0.05)), "");
    let tint = || {
        param(
            "tint",
            "Tint",
            Color,
            ParamValue::Text("#8b6cff".into()),
            None,
            "Accent colour mixed into highlights.",
        )
    };
    let p = |id: &str,
             name: &str,
             cat: Category,
             transparent: bool,
             cost: Cost,
             palette: &str,
             desc: &str,
             tags: &[&str],
             params: Vec<ParamSpec>| PresetInfo {
        id: id.into(),
        name: name.into(),
        description: desc.into(),
        author: "Sonolux contributors".into(),
        category: cat,
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        transparent,
        cost,
        params,
        origin: "builtin".into(),
        palette: Some(palette.into()),
        curated: true,
    };
    use Category::*;
    vec![
        p(
            "spectrum-bars",
            "Spectrum Bars",
            Classic,
            true,
            Cost::Low,
            "aurora",
            "Crisp frequency bars with falling peak caps.",
            &["bars", "calm"],
            vec![bars(), mirror(), glow()],
        ),
        p(
            "radial",
            "Radial",
            Classic,
            true,
            Cost::Low,
            "synthwave",
            "The spectrum wrapped into a ring that breathes with the bass.",
            &["circle"],
            vec![bars(), speed()],
        ),
        p(
            "oscilloscope",
            "Oscilloscope",
            Classic,
            true,
            Cost::Low,
            "ice",
            "The raw waveform, drawn as a glowing phosphor trace.",
            &["wave"],
            vec![glow(), tint()],
        ),
        p(
            "mountain-graph",
            "Mountain Graph",
            Classic,
            true,
            Cost::Low,
            "forest",
            "A smooth filled spectrum, like a mountain range at dusk.",
            &["graph", "calm"],
            vec![mirror(), glow()],
        ),
        p(
            "peak-meter",
            "Peak Meter",
            Classic,
            true,
            Cost::Low,
            "molten",
            "Studio-style stereo meters with hold lights.",
            &["meter"],
            vec![],
        ),
        p(
            "plasma-tunnel",
            "Plasma Tunnel",
            Retro,
            false,
            Cost::Medium,
            "vapor",
            "A swirling plasma corridor that speeds up with the beat.",
            &["tunnel", "energetic"],
            vec![speed(), tint()],
        ),
        p(
            "feedback-bloom",
            "Feedback Bloom",
            Retro,
            false,
            Cost::Medium,
            "nebula",
            "Echoing feedback trails that bloom on every kick.",
            &["feedback"],
            vec![speed(), glow()],
        ),
        p(
            "kaleido-warp",
            "Kaleido Warp",
            Retro,
            false,
            Cost::Medium,
            "spectrum",
            "A kaleidoscope folding the spectrum into mandalas.",
            &["kaleidoscope"],
            vec![
                speed(),
                param("folds", "Folds", Int, ParamValue::Int(6), Some((2.0, 16.0, 1.0)), "Mirror segments."),
            ],
        ),
        p(
            "starfield",
            "Starfield",
            Retro,
            false,
            Cost::Low,
            "ice",
            "Warp-speed stars that jump forward on beats.",
            &["space"],
            vec![speed()],
        ),
        p(
            "milky-swirl",
            "Milky Swirl",
            Retro,
            false,
            Cost::High,
            "magma",
            "Liquid colour swirls in the spirit of old media players.",
            &["warp"],
            vec![speed(), glow()],
        ),
        p(
            "aurora-ribbons",
            "Aurora Ribbons",
            Modern,
            true,
            Cost::Medium,
            "aurora",
            "Flowing ribbons of light that drift and flare with the music.",
            &["calm", "ribbons"],
            vec![
                speed(),
                glow(),
                param(
                    "ribbons",
                    "Ribbons",
                    Int,
                    ParamValue::Int(5),
                    Some((1.0, 12.0, 1.0)),
                    "How many ribbons.",
                ),
            ],
        ),
        p(
            "ink-in-water",
            "Ink in Water",
            Modern,
            false,
            Cost::High,
            "ocean",
            "Clouds of ink bloom and curl on each beat.",
            &["fluid"],
            vec![speed(), tint()],
        ),
        p(
            "liquid-chrome",
            "Liquid Chrome",
            Modern,
            false,
            Cost::High,
            "gold",
            "A mirror-bright surface rippled by the bass.",
            &["metal"],
            vec![speed(), glow()],
        ),
        p(
            "neon-rain",
            "Neon Rain",
            Modern,
            true,
            Cost::Low,
            "neon-noir",
            "Streaks of neon falling faster as the music builds.",
            &["rain", "energetic"],
            vec![
                speed(),
                param("density", "Density", Float, ParamValue::Float(0.5), Some((0.0, 1.0, 0.01)), ""),
            ],
        ),
        p(
            "glass-petals",
            "Glass Petals",
            Modern,
            true,
            Cost::Medium,
            "pastel",
            "Translucent petals unfolding around the beat.",
            &["flower", "calm"],
            vec![speed(), mirror()],
        ),
        p(
            "particle-nebula",
            "Particle Nebula",
            Modern,
            true,
            Cost::High,
            "nebula",
            "Thousands of particles pulled by the bass into nebulae.",
            &["particles"],
            vec![
                speed(),
                glow(),
                param(
                    "particles",
                    "Particles",
                    Int,
                    ParamValue::Int(20000),
                    Some((1000.0, 100000.0, 1000.0)),
                    "",
                ),
            ],
        ),
        p(
            "silk-threads",
            "Silk Threads",
            Modern,
            true,
            Cost::Low,
            "miami",
            "Fine threads vibrating like strings.",
            &["lines"],
            vec![speed(), tint()],
        ),
        p(
            "sonar",
            "Sonar",
            Modern,
            true,
            Cost::Low,
            "viridis",
            "Rings that ping outward on every beat.",
            &["circle", "minimal"],
            vec![speed()],
        ),
        p(
            "prism-rings",
            "Prism Rings",
            Modern,
            true,
            Cost::Medium,
            "spectrum",
            "Concentric rings split into rainbows by the treble.",
            &["circle"],
            vec![speed(), glow(), mirror()],
        ),
    ]
}
