//! The control panel: window shell, navigation, shortcuts and message plumbing.
//!
//! Pages live in [`crate::pages`]; each is an `impl SonoluxApp` block.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Area, Color32, CornerRadius, Frame, Id, Key, Layout, Margin, Modifiers,
    Order, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Theme, Ui,
};
use sonolux_core::config::{InstanceConfig, Mode};
use sonolux_core::config_edit::ConfigEditor;
use sonolux_core::ipc::Request;
use sonolux_core::paths;

use crate::meter::{self, Meter};
use crate::pages::{GalleryUi, InstancesUi, TuneUi};
use crate::paint::{self, Icon};
use crate::state::{AppState, Connection, ToastKind, TOAST_TTL};
use crate::system::{self, GuiPrefs, Task, TaskResult};
use crate::theme::{self, fade, font, space, Appearance, Tokens};
use crate::thumbs::Thumbnails;
use crate::widgets;
use crate::worker::{Command, Worker, WorkerMsg};

/// Width of the navigation rail.
const RAIL_WIDE: f32 = 212.0;
const RAIL_COMPACT: f32 = 68.0;
/// Below this window width the rail shows icons only.
const COMPACT_BELOW: f32 = 860.0;
/// While a page shows live state, refresh it this often (only when focused).
const STATUS_POLL: Duration = Duration::from_secs(2);
/// How often the Usage page asks for a fresh report.
const USAGE_POLL: Duration = Duration::from_secs(5);
/// Settings are written this long after the last change.
const SAVE_DELAY: Duration = Duration::from_millis(600);

/// A top-level page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Current preset, transport, live meter.
    Now,
    /// All presets.
    Gallery,
    /// Running and saved instances.
    Instances,
    /// The current preset's parameters and palette.
    Tune,
    /// How much CPU time the visualizer used.
    Usage,
    /// Global settings.
    Settings,
}

/// Keyboard shortcuts of the control panel, as shown on the Settings page.
/// A key that a visualizer's own window takes too does the same there
/// (`KeyAction::for_key` in the `sonolux` crate).
pub const SHORTCUTS: [(&str, &str); 9] = [
    ("N or \u{2192}", "next"),
    ("\u{2190}", "previous"),
    ("R", "random"),
    ("Space or P", "pause"),
    ("K", "keep"),
    ("F", "full screen"),
    ("Ctrl+1\u{2013}6", "pages"),
    ("Ctrl+F", "search"),
    ("Tab", "move between controls"),
];

impl Page {
    /// All pages in navigation order.
    pub const ALL: [Page; 6] =
        [Page::Now, Page::Gallery, Page::Instances, Page::Tune, Page::Usage, Page::Settings];

    fn label(self) -> &'static str {
        match self {
            Page::Now => "Now playing",
            Page::Gallery => "Gallery",
            Page::Instances => "Instances",
            Page::Tune => "Tune",
            Page::Usage => "Usage",
            Page::Settings => "Settings",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Page::Now => Icon::NowPlaying,
            Page::Gallery => Icon::Gallery,
            Page::Instances => Icon::Screens,
            Page::Tune => Icon::Tune,
            Page::Usage => Icon::Usage,
            Page::Settings => Icon::Settings,
        }
    }

    /// Parse a page name from the command line.
    pub fn parse(name: &str) -> Option<Page> {
        match name.to_ascii_lowercase().as_str() {
            "now" | "now-playing" | "home" => Some(Page::Now),
            "gallery" | "presets" => Some(Page::Gallery),
            "instances" => Some(Page::Instances),
            "tune" | "preset" => Some(Page::Tune),
            "usage" | "cpu" => Some(Page::Usage),
            "settings" => Some(Page::Settings),
            _ => None,
        }
    }
}

/// Start-up options from the command line.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Page to open.
    pub page: Option<Page>,
    /// Appearance override for this run.
    pub appearance: Option<Appearance>,
    /// Daemon socket from `--socket` (default: the per-user runtime socket).
    /// Passed on to the `sonolux` commands the panel runs.
    pub socket: Option<PathBuf>,
}

/// The application.
pub struct SonoluxApp {
    pub(crate) state: AppState,
    pub(crate) worker: Worker,
    messages: Receiver<WorkerMsg>,
    tasks_tx: Sender<TaskResult>,
    tasks_rx: Receiver<TaskResult>,
    /// `--socket`, passed on to the `sonolux` commands the panel runs.
    socket_override: Option<PathBuf>,
    pub(crate) page: Page,
    pub(crate) thumbs: Thumbnails,
    pub(crate) meter: Meter,
    last_meter_step: Option<Instant>,
    /// Success messages for requests in flight, by label.
    acks: HashMap<String, String>,
    pub(crate) config: Result<ConfigEditor, String>,
    pub(crate) config_dirty_at: Option<Instant>,
    pub(crate) config_saved_at: Option<Instant>,
    pub(crate) prefs: GuiPrefs,
    appearance_override: Option<Appearance>,
    system_theme: Option<Theme>,
    theme_rx: Option<Receiver<Option<Theme>>>,
    applied_theme: Option<Theme>,
    was_focused: bool,
    pub(crate) autostart: bool,
    pub(crate) gallery: GalleryUi,
    pub(crate) instances_ui: InstancesUi,
    pub(crate) tune: TuneUi,
    last_status_poll: Instant,
    /// When the Usage page last asked for a report (`None`: not on it).
    pub(crate) last_usage_poll: Option<Instant>,
    pub(crate) usage_ui: crate::pages::UsageUi,
    pub(crate) logo: TextureHandle,
}

impl std::fmt::Debug for SonoluxApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SonoluxApp").field("page", &self.page).finish_non_exhaustive()
    }
}

/// The app icon (also used for the window icon).
pub const ICON_PNG: &[u8] =
    include_bytes!("../../../data/icons/hicolor/128x128/apps/io.github.break_everything_dev.Sonolux.png");

impl SonoluxApp {
    /// Build the app and start the IPC worker.
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options) -> anyhow::Result<Self> {
        let ctx = cc.egui_ctx.clone();
        theme::install_fonts(&ctx);
        theme::install_style(&ctx);
        ctx.style_mut_of(Theme::Dark, |s| s.interaction.selectable_labels = false);
        ctx.style_mut_of(Theme::Light, |s| s.interaction.selectable_labels = false);

        let repaint = ctx.clone();
        let socket = options.socket.clone().unwrap_or_else(paths::socket_path);
        let (worker, messages) = Worker::spawn(socket, move || repaint.request_repaint())?;
        let (tasks_tx, tasks_rx) = mpsc::channel();
        let prefs = GuiPrefs::load(&GuiPrefs::path());
        let config = ConfigEditor::load(&paths::config_file()).map_err(|e| e.to_string());
        let logo = load_logo(&ctx);

        let mut app = Self {
            state: AppState::default(),
            worker,
            messages,
            tasks_tx,
            tasks_rx,
            socket_override: options.socket.clone(),
            page: options.page.unwrap_or(Page::Now),
            thumbs: Thumbnails::new(&ctx),
            meter: Meter::default(),
            last_meter_step: None,
            acks: HashMap::new(),
            config,
            config_dirty_at: None,
            config_saved_at: None,
            prefs,
            appearance_override: options.appearance,
            system_theme: None,
            theme_rx: None,
            applied_theme: None,
            was_focused: true,
            autostart: system::autostart_enabled(),
            gallery: GalleryUi::default(),
            instances_ui: InstancesUi::default(),
            tune: TuneUi::default(),
            last_status_poll: Instant::now(),
            last_usage_poll: None,
            usage_ui: crate::pages::UsageUi::default(),
            logo,
        };
        app.detect_theme(&ctx);
        app.apply_theme(&ctx);
        app.check_software_rendering(cc);
        Ok(app)
    }

    /// With `render.gpu = "software"` this window should draw on the CPU.
    /// If the driver put it on a GPU anyway (no Mesa CPU renderer), say so
    /// rather than quietly ignore the setting.
    fn check_software_rendering(&mut self, cc: &eframe::CreationContext<'_>) {
        use eframe::glow::HasContext;
        if !sonolux_core::graphics::software_rendering_requested() {
            return;
        }
        let Some(gl) = &cc.gl else { return };
        // SAFETY: eframe's GL context is current while the app is created;
        // this only reads a string.
        let renderer = unsafe { gl.get_parameter_string(eframe::glow::RENDERER) };
        if !sonolux_core::graphics::is_software_renderer(&renderer) {
            tracing::warn!("software rendering was asked for, but this window draws on {renderer}");
            self.toast(
                format!(
                    "Software rendering isn't available, so this window uses the GPU \
                     ({renderer}). Install Mesa (llvmpipe) to keep it off."
                ),
                ToastKind::Error,
            );
        }
    }

    /// The appearance in effect (command-line override, else saved preference).
    pub(crate) fn appearance(&self) -> Appearance {
        self.appearance_override.unwrap_or(self.prefs.appearance)
    }

    /// Change and save the appearance preference.
    pub(crate) fn set_appearance(&mut self, ctx: &egui::Context, appearance: Appearance) {
        self.appearance_override = None;
        self.prefs.appearance = appearance;
        self.prefs.save(&GuiPrefs::path());
        self.apply_theme(ctx);
    }

    fn detect_theme(&mut self, ctx: &egui::Context) {
        if self.theme_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        let spawned = std::thread::Builder::new().name("sonolux-theme".into()).spawn(move || {
            let _ = tx.send(theme::detect_system_theme());
            repaint.request_repaint();
        });
        if spawned.is_ok() {
            self.theme_rx = Some(rx);
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let theme = self.appearance().resolve(self.system_theme);
        if self.applied_theme != Some(theme) {
            ctx.set_theme(theme);
            self.applied_theme = Some(theme);
        }
    }

    /// Send a request; `ack` (if any) is shown as a toast when it succeeds.
    pub(crate) fn send(&mut self, request: Request, label: impl Into<String>, ack: Option<String>) {
        let label = label.into();
        if let Some(ack) = ack {
            self.acks.insert(label.clone(), ack);
        }
        self.worker.request(request, label);
    }

    /// Run a `sonolux` command in the background.
    pub(crate) fn run_task(&mut self, ctx: &egui::Context, task: Task) {
        if task == Task::StartDaemon {
            self.state.starting = Some(Instant::now());
        }
        let repaint = ctx.clone();
        system::spawn_task(task, self.socket_override.clone(), self.tasks_tx.clone(), move || {
            repaint.request_repaint();
        });
    }

    /// Show a toast.
    pub(crate) fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.state.toast(text, kind, Instant::now());
    }

    /// Mark settings as changed; they are saved shortly after the last change.
    pub(crate) fn config_changed(&mut self) {
        self.config_dirty_at = Some(Instant::now());
    }

    /// Keep the visualization the target shows (`kept_now`: it is kept
    /// already, so let the playlist change it again). The config file
    /// follows on the next status (see [`Self::save_kept_presets`]).
    pub(crate) fn toggle_keep(&mut self, kept_now: bool) {
        let instance = self.state.target();
        if kept_now {
            self.send(
                Request::Keep { instance, keep: false },
                "let the playlist change it",
                Some("The playlist changes visualizations again.".into()),
            );
        } else {
            self.send(
                Request::Keep { instance, keep: true },
                "keep this visualization",
                Some("Kept: the playlist leaves this one on.".into()),
            );
        }
    }

    /// Kept visualizers from the config file remember what they show, as
    /// `sonolux keep` does: save it whenever it differs from the file,
    /// whether it was switched here, with a key or from the command line.
    fn save_kept_presets(&mut self) {
        let Ok(editor) = &mut self.config else { return };
        let configured = editor.edited.effective_instances();
        let mut changed = false;
        for inst in self.state.instances() {
            let Some(cfg) = configured.iter().find(|c| c.name == inst.name) else { continue };
            let want = inst.kept.then(|| inst.preset.clone()).filter(|p| !p.is_empty());
            if cfg.preset != want {
                changed |= editor.set_kept_preset(&inst.name, want);
            }
        }
        if changed {
            // The daemon shows it already: nothing to reload.
            self.save_config(false);
        }
    }

    /// Save settings now, and with `reload_daemon` ask the visualizer to
    /// apply them. Returns whether they are in the file; if not, a toast
    /// says why.
    pub(crate) fn save_config(&mut self, reload_daemon: bool) -> bool {
        self.config_dirty_at = None;
        let Ok(editor) = &mut self.config else { return false };
        match editor.save() {
            Ok(true) => {
                self.config_saved_at = Some(Instant::now());
                if reload_daemon && self.state.connected() {
                    self.worker.request(Request::ReloadConfig, "apply the new settings");
                }
            }
            Ok(false) => {}
            Err(e) => {
                self.toast(format!("Couldn't save settings. {e}"), ToastKind::Error);
                return false;
            }
        }
        true
    }

    fn drain_messages(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        while let Ok(msg) = self.messages.try_recv() {
            match &msg {
                WorkerMsg::Done { label } => {
                    if let Some(ack) = self.acks.remove(label) {
                        self.toast(ack, ToastKind::Info);
                    }
                }
                WorkerMsg::Failed { label, .. } => {
                    self.acks.remove(label);
                }
                WorkerMsg::Connected { .. } => self.autostart = system::autostart_enabled(),
                _ => {}
            }
            let status = matches!(msg, WorkerMsg::Status(_));
            let reaction = self.state.apply(msg, now);
            if status {
                self.save_kept_presets();
            }
            if reaction.refresh_status {
                self.worker.send(Command::RefreshStatus);
            }
            if reaction.library_changed {
                self.thumbs.invalidate_placeholders();
            }
            if reaction.config_reloaded && self.config_dirty_at.is_none() {
                if let Ok(editor) = &mut self.config {
                    let _ = editor.reload();
                }
            }
        }
        while let Ok(done) = self.tasks_rx.try_recv() {
            match (done.task, done.result) {
                (Task::StartDaemon, Ok(())) => self.worker.send(Command::ReconnectNow),
                (Task::EnableAutostart, Ok(())) => {
                    self.autostart = true;
                    self.worker.send(Command::ReconnectNow);
                    if self.state.connected() {
                        self.toast("Sonolux will start when you log in.", ToastKind::Info);
                    } else {
                        self.state.starting = Some(now);
                    }
                }
                (Task::DisableAutostart, Ok(())) => {
                    self.autostart = false;
                    self.toast("Sonolux won't start at login any more.", ToastKind::Info);
                }
                (task, Err(e)) => {
                    if task == Task::StartDaemon {
                        self.state.starting = None;
                    }
                    self.autostart = system::autostart_enabled();
                    self.toast(format!("Couldn't {}. {e}", task.label()), ToastKind::Error);
                }
            }
        }
        if let Some(rx) = &self.theme_rx {
            if let Ok(detected) = rx.try_recv() {
                self.system_theme = detected;
                self.theme_rx = None;
                self.apply_theme(ctx);
            }
        }
        // "Start Sonolux" gave up waiting.
        if let Some(started) = self.state.starting {
            if !self.state.connected() && now.duration_since(started) >= crate::state::START_TIMEOUT {
                self.state.starting = None;
                self.toast(
                    "Sonolux didn't start. Run \"sonolux doctor\" in a terminal to see why.",
                    ToastKind::Error,
                );
            } else if !self.state.connected() {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.tune.leaving.is_some() {
            return; // Keys belong to the question.
        }
        let typing = ctx.wants_keyboard_input();
        let nothing_focused = ctx.memory(|m| m.focused().is_none());
        let (ctrl_page, find, keys) = ctx.input_mut(|i| {
            let mut page = None;
            for (n, key) in
                [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate()
            {
                if i.consume_key(Modifiers::COMMAND, key) {
                    page = Some(Page::ALL[n]);
                }
            }
            let find = i.consume_key(Modifiers::COMMAND, Key::F);
            let plain = |i: &mut egui::InputState, k: Key| !typing && i.consume_key(Modifiers::NONE, k);
            let keys = [
                // Space and the arrows also work the focused control: they are
                // shortcuts only while nothing has the focus.
                plain(i, Key::N) || nothing_focused && plain(i, Key::ArrowRight),
                nothing_focused && plain(i, Key::ArrowLeft),
                plain(i, Key::R),
                plain(i, Key::F),
                plain(i, Key::P) || nothing_focused && plain(i, Key::Space),
                plain(i, Key::K),
            ];
            (page, find, keys)
        });
        if let Some(page) = ctrl_page {
            self.page = page;
        }
        if find {
            self.page = Page::Gallery;
            self.gallery.focus_search = true;
        }
        if !self.state.connected() {
            return;
        }
        let [next, prev, random, full, pause, keep] = keys;
        if keep {
            let kept = self.state.focus().is_some_and(|i| i.kept);
            self.toggle_keep(kept);
        }
        let instance = self.state.target();
        if next {
            self.send(Request::Next { instance: instance.clone() }, "switch to the next preset", None);
        }
        if prev {
            self.send(
                Request::Previous { instance: instance.clone() },
                "switch to the previous preset",
                None,
            );
        }
        if random {
            self.send(Request::Random { instance: instance.clone() }, "pick a random preset", None);
        }
        if pause {
            self.send(Request::TogglePause { instance }, "pause", None);
        }
        if full {
            self.open_fullscreen(None, None);
        }
    }

    /// Open a full-screen visualizer.
    pub(crate) fn open_fullscreen(&mut self, output: Option<String>, preset: Option<String>) {
        let preset = preset.or_else(|| self.state.focus().map(|i| i.preset.clone()));
        let ack = match &output {
            Some(o) => format!("Opened full screen on {o}. Press Esc there to close it."),
            None => "Opened full screen. Press Esc there to close it.".to_owned(),
        };
        self.send(Request::OpenFullscreen { output, preset }, "open full screen", Some(ack));
    }

    /// Open an ordinary window with what plays now; the playlist goes on in
    /// it, as with `sonolux start --mode window`.
    pub(crate) fn open_window(&mut self) {
        let taken = |name: &str| self.state.instances().iter().any(|i| i.name == name);
        let name = (1..)
            .map(|n| if n == 1 { "window".to_owned() } else { format!("window-{n}") })
            .find(|n| !taken(n))
            .unwrap_or_else(|| "window".to_owned());
        let preset = self.state.focus().map(|i| i.preset.clone()).filter(|p| !p.is_empty());
        let instance = InstanceConfig {
            name: name.clone(),
            mode: Mode::Window,
            autostart: false,
            ..InstanceConfig::default()
        };
        let ack = Some("Opened a window. Press Esc there to close it.".to_owned());
        self.send(Request::StartInstance { instance }, "open a window", ack);
        if let Some(preset) = preset {
            self.send(Request::SetPreset { instance: Some(name), preset }, "show it in the window", None);
        }
    }

    fn rail(&mut self, ui: &mut Ui, tokens: &Tokens, compact: bool) {
        // Brand.
        let brand_h = 40.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), brand_h), Sense::hover());
        let logo_size = 30.0;
        let logo_rect = if compact {
            Rect::from_center_size(rect.center(), vec2(logo_size, logo_size))
        } else {
            Rect::from_min_size(
                pos2(rect.left() + 8.0, rect.center().y - logo_size / 2.0),
                vec2(logo_size, logo_size),
            )
        };
        ui.painter().image(
            self.logo.id(),
            logo_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        if !compact {
            ui.painter().text(
                pos2(logo_rect.right() + 10.0, rect.center().y),
                Align2::LEFT_CENTER,
                "Sonolux",
                egui::FontId::new(19.0, theme::display()),
                tokens.text,
            );
        }
        ui.add_space(space::XL);

        for page in Page::ALL {
            let r = widgets::nav_item(ui, tokens, page.icon(), page.label(), self.page == page, compact);
            if r.clicked() {
                self.page = page;
            }
            ui.add_space(2.0);
        }

        // Connection status at the bottom.
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let (dot, title, detail) = match &self.state.connection {
                Connection::Connected { version } => {
                    let audio = self.state.status.as_ref().map(|s| &s.audio_state);
                    let detail = match audio {
                        Some(sonolux_core::ipc::AudioState::Playing) => "Hearing music".to_owned(),
                        Some(sonolux_core::ipc::AudioState::Silent) => "Waiting for sound".to_owned(),
                        Some(sonolux_core::ipc::AudioState::Connecting) => "Connecting to audio".to_owned(),
                        Some(sonolux_core::ipc::AudioState::Paused) => "Paused".to_owned(),
                        Some(sonolux_core::ipc::AudioState::Error(_)) => "Audio problem".to_owned(),
                        None => format!("Version {version}"),
                    };
                    let dot = match audio {
                        Some(sonolux_core::ipc::AudioState::Error(_)) => tokens.warn,
                        _ => tokens.good,
                    };
                    (dot, "Running", detail)
                }
                Connection::Disconnected { .. } if self.state.is_starting(Instant::now()) => {
                    (tokens.warn, "Starting", "One moment".to_owned())
                }
                Connection::Disconnected { .. } => {
                    (tokens.text_faint, "Not running", "Start it from here".to_owned())
                }
                Connection::Unknown => (tokens.text_faint, "Connecting", String::new()),
            };
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
            let dot_pos = if compact { rect.center() } else { pos2(rect.left() + 14.0, rect.center().y) };
            if dot == tokens.good {
                paint::radial_glow(ui.painter(), dot_pos, 11.0, fade(dot, 0.45));
            }
            ui.painter().circle_filled(dot_pos, 4.5, dot);
            if !compact {
                ui.painter().text(
                    pos2(rect.left() + 30.0, rect.center().y - 8.0),
                    Align2::LEFT_CENTER,
                    title,
                    font::label_small(),
                    tokens.text,
                );
                ui.painter().text(
                    pos2(rect.left() + 30.0, rect.center().y + 9.0),
                    Align2::LEFT_CENTER,
                    detail,
                    font::caption(),
                    tokens.text_dim,
                );
            } else {
                response.on_hover_text(format!("{title}. {detail}"));
            }
        });
    }

    fn toasts(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        let now = Instant::now();
        if !self.state.prune_toasts(now) {
            return;
        }
        let soonest = self
            .state
            .toasts
            .iter()
            .map(|t| TOAST_TTL.saturating_sub(now.duration_since(t.born)))
            .min()
            .unwrap_or(TOAST_TTL);
        ctx.request_repaint_after(soonest.min(Duration::from_millis(400)).max(Duration::from_millis(16)));
        let mut dismiss = None;
        // Above the Tune page's Save bar, not over it.
        let bottom = if self.page == Page::Tune { 68.0 } else { space::XL };
        Area::new(Id::new("toasts"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -bottom))
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                for (i, toast) in self.state.toasts.iter().enumerate() {
                    let age = now.duration_since(toast.born).as_secs_f32();
                    let left = TOAST_TTL.as_secs_f32() - age;
                    let alpha = (age / 0.15).min(1.0).min(left / 0.4).clamp(0.0, 1.0);
                    let (accent, icon) = match toast.kind {
                        ToastKind::Info => (tokens.good, Icon::Check),
                        ToastKind::Error => (tokens.bad, Icon::Close),
                    };
                    let fill = if tokens.dark { tokens.raised } else { Color32::WHITE };
                    Frame::new()
                        .fill(fade(fill, alpha))
                        .stroke(Stroke::new(1.0_f32, fade(tokens.line, alpha)))
                        .corner_radius(CornerRadius::same(theme::radius::CARD))
                        .inner_margin(Margin::symmetric(14, 10))
                        .shadow(egui::Shadow {
                            offset: [0, 6],
                            blur: 20,
                            spread: 0,
                            color: Color32::from_black_alpha((90.0 * alpha) as u8),
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                                ui.painter().circle_filled(r.center(), 10.0, fade(accent, 0.2 * alpha));
                                paint::icon(
                                    ui.painter(),
                                    Rect::from_center_size(r.center(), vec2(13.0, 13.0)),
                                    icon,
                                    fade(accent, alpha),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&toast.text)
                                            .font(font::body())
                                            .color(fade(tokens.text, alpha)),
                                    )
                                    .wrap(),
                                );
                                if widgets::small_icon_button(ui, tokens, Icon::Close, "Dismiss").clicked() {
                                    dismiss = Some(i);
                                }
                            });
                        });
                    ui.add_space(space::S);
                }
            });
        if let Some(i) = dismiss {
            self.state.toasts.remove(i);
        }
    }

    fn update_live(&mut self, ctx: &egui::Context) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let want_levels = self.page == Page::Now && self.state.connected() && !minimized;
        self.worker.set_levels(want_levels);

        let now = Instant::now();
        let dt = self.last_meter_step.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        let target = if want_levels { self.state.levels } else { Default::default() };
        let moving = self.meter.step(&target, dt);
        if moving && self.page == Page::Now && !minimized {
            self.last_meter_step = Some(now);
            // Smooth while someone is looking; at the data rate in the background.
            let frame = if focused { meter::FRAME } else { meter::FRAME_BACKGROUND };
            ctx.request_repaint_after(frame);
        } else {
            self.last_meter_step = None;
        }

        // Refresh live numbers (fps, idle) now and then, only when someone is looking.
        let live_page = matches!(self.page, Page::Now | Page::Instances);
        if self.state.connected() && focused && !minimized && live_page {
            if now.duration_since(self.last_status_poll) >= STATUS_POLL {
                self.last_status_poll = now;
                self.worker.send(Command::RefreshStatus);
            }
            ctx.request_repaint_after(STATUS_POLL);
        }

        // The Usage page refreshes while it is open and someone looks.
        if self.page == Page::Usage && self.state.connected() && !minimized {
            let due = self.last_usage_poll.is_none_or(|t| now.duration_since(t) >= USAGE_POLL);
            if due && (focused || self.last_usage_poll.is_none()) {
                self.last_usage_poll = Some(now);
                self.worker.request(Request::Usage, crate::state::USAGE_LABEL.to_owned());
            }
            if focused {
                ctx.request_repaint_after(USAGE_POLL);
            }
        } else if self.page == Page::Usage && !minimized {
            // Not running: the saved history.
            if self.last_usage_poll.is_none_or(|t| now.duration_since(t) >= USAGE_POLL) {
                self.last_usage_poll = Some(now);
                self.usage_ui.load_saved();
            }
        } else if self.page != Page::Usage {
            self.last_usage_poll = None;
        }

        // Re-check the desktop theme and the config file when the window regains focus.
        if focused && !self.was_focused {
            self.detect_theme(ctx);
            // Thumbnails may have been rendered meanwhile (`sonolux render --thumbnails`).
            self.thumbs.invalidate_placeholders();
            self.autostart = system::autostart_enabled();
            if self.config_dirty_at.is_none() {
                if let Ok(editor) = &mut self.config {
                    let _ = editor.reload();
                } else if let Ok(editor) = ConfigEditor::load(&paths::config_file()) {
                    self.config = Ok(editor);
                }
            }
        }
        self.was_focused = focused;

        if let Some(at) = self.config_dirty_at {
            let due = at + SAVE_DELAY;
            if now >= due {
                self.save_config(true);
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
    }
}

impl eframe::App for SonoluxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_messages(ctx);
        self.thumbs.poll(ctx);
        self.apply_theme(ctx);
        self.guard_close(ctx);
        let before = (self.page, self.state.selected.clone());
        self.shortcuts(ctx);
        self.update_live(ctx);
        let tokens = theme::tokens(ctx);

        let width = ctx.content_rect().width();
        let compact = width < COMPACT_BELOW;
        egui::SidePanel::left("rail")
            .exact_width(if compact { RAIL_COMPACT } else { RAIL_WIDE })
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(tokens.rail).inner_margin(Margin {
                left: 12,
                right: 12,
                top: 18,
                bottom: 12,
            }))
            .show(ctx, |ui| self.rail(ui, tokens, compact));
        self.guard_tune(&before);

        let margin = if compact { 20 } else { 28 };
        egui::CentralPanel::default()
            .frame(Frame::new().fill(tokens.bg).inner_margin(Margin {
                left: margin,
                right: margin,
                top: 22,
                bottom: 0,
            }))
            .show(ctx, |ui| match self.page {
                Page::Now => self.page_now(ui, tokens),
                Page::Gallery => self.page_gallery(ui, tokens),
                Page::Instances => self.page_instances(ui, tokens),
                Page::Tune => self.page_tune(ui, tokens),
                Page::Usage => self.page_usage(ui, tokens),
                Page::Settings => self.page_settings(ui, tokens),
            });

        self.guard_tune(&before);
        self.leave_dialog(ctx, tokens);
        self.toasts(ctx, tokens);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.config_dirty_at.is_some() {
            self.save_config(true);
        }
    }
}

fn load_logo(ctx: &egui::Context) -> TextureHandle {
    let image = image::load_from_memory(ICON_PNG)
        .map(|img| {
            let rgba = img.to_rgba8();
            egui::ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            )
        })
        .unwrap_or_else(|_| egui::ColorImage::filled([1, 1], Color32::TRANSPARENT));
    ctx.load_texture("sonolux-logo", image, TextureOptions::LINEAR)
}

/// Window icon data from the bundled PNG.
pub fn icon_data() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    Some(egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

/// The page title row: title and subtitle on the left, `right` on the right.
pub(crate) fn page_header(
    ui: &mut Ui,
    tokens: &Tokens,
    title: &str,
    subtitle: &str,
    right: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).font(font::heading()).color(tokens.text));
            if !subtitle.is_empty() {
                ui.label(RichText::new(subtitle).font(font::body()).color(tokens.text_dim));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    ui.add_space(space::L);
}

/// Shown on pages that need the daemon when it isn't running.
pub(crate) fn not_running(app: &mut SonoluxApp, ui: &mut Ui, tokens: &Tokens) {
    let now = Instant::now();
    let starting = app.state.is_starting(now);
    let unknown = matches!(app.state.connection, Connection::Unknown);
    ui.add_space((ui.available_height() * 0.16).max(space::L));
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(160.0, 132.0), Sense::hover());
        let c = rect.center();
        paint::radial_glow(ui.painter(), c, 92.0, fade(tokens.violet, if tokens.dark { 0.35 } else { 0.18 }));
        ui.painter().image(
            app.logo.id(),
            Rect::from_center_size(c, vec2(104.0, 104.0)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        ui.add_space(space::M);
        if unknown {
            ui.label(RichText::new("Looking for Sonolux").font(font::title()).color(tokens.text_dim));
            return;
        }
        let title = if starting { "Starting Sonolux" } else { "Sonolux isn't running" };
        ui.label(RichText::new(title).font(font::heading()).color(tokens.text));
        ui.add_space(space::XS);
        let body = if starting {
            "This takes a moment the first time."
        } else {
            "Start it to put music-driven light on your desktop and control it from here."
        };
        ui.label(RichText::new(body).font(font::body()).color(tokens.text_dim));
        ui.add_space(space::XL);
        if starting {
            ui.add(egui::Spinner::new().size(22.0).color(tokens.violet));
            ctx_repaint_soon(ui);
        } else {
            let buttons_w = 330.0;
            ui.allocate_ui_with_layout(vec2(buttons_w, 36.0), Layout::left_to_right(Align::Center), |ui| {
                if widgets::button(ui, tokens, widgets::Kind::Primary, Some(Icon::Power), "Start Sonolux")
                    .clicked()
                {
                    app.run_task(ui.ctx(), Task::StartDaemon);
                }
                let label = if app.autostart { "Starts at login" } else { "Start at login" };
                let r = widgets::button_enabled(
                    ui,
                    tokens,
                    widgets::Kind::Secondary,
                    None,
                    label,
                    !app.autostart,
                )
                .on_hover_text("Install Sonolux as a background service that starts when you log in");
                if r.clicked() {
                    app.run_task(ui.ctx(), Task::EnableAutostart);
                }
            });
            ui.add_space(space::L);
            let note = match &app.state.connection {
                // Only repeat the reason when it says more than the title does.
                Connection::Disconnected { reason } if !reason.contains("isn't running") => {
                    format!("{reason} Settings still work while it's stopped.")
                }
                _ => "Settings still work while it's stopped.".to_owned(),
            };
            ui.label(RichText::new(note).font(font::caption()).color(tokens.text_faint));
        }
    });
}

fn ctx_repaint_soon(ui: &Ui) {
    ui.ctx().request_repaint_after(Duration::from_millis(50));
}
