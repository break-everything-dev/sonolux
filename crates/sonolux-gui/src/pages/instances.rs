//! Instances: what runs where, adding desktop layers, and full-screen views.

use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
};
use std::sync::mpsc::Receiver;

use sonolux_core::config::{
    Anchor, BackgroundFit, Dimension, InstanceConfig, Layer, Mode, DESKTOP_WALLPAPER,
};
use sonolux_core::ipc::{InstanceStatus, Request};

use super::{instance_state, mode_label, outputs_label};
use crate::app::{not_running, page_header, SonoluxApp};
use crate::paint::{self, Icon};
use crate::state::AppState;
use crate::theme::{fade, font, radius, space, Tokens};
use crate::widgets::{self, Kind};

/// State of the Instances page.
#[derive(Debug, Default)]
pub struct InstancesUi {
    /// The "add a desktop instance" form, when open.
    pub form: Option<NewInstance>,
    /// Output picked for full screen (`None` = primary).
    pub fullscreen_output: Option<String>,
    /// A file chooser open for this instance's background picture.
    pub picking: Option<(String, Receiver<crate::system::Picked>)>,
}

impl InstancesUi {
    /// Open the add form with a fresh, unique name.
    pub fn open_form(&mut self, state: &AppState) {
        let taken: Vec<&str> = state.instances().iter().map(|i| i.name.as_str()).collect();
        let mut form = NewInstance::new(&taken);
        // Do not stack on a visualizer that already sits on the screen.
        form.anchor = Anchor::first_free(
            state.instances().iter().filter(|i| i.mode == Mode::Desktop).filter_map(|i| i.anchor),
        );
        self.form = Some(form);
    }
}

/// The add-instance form.
#[derive(Debug, Clone, PartialEq)]
pub struct NewInstance {
    /// Unique name.
    pub name: String,
    /// `all`, `primary` or a connector.
    pub output: String,
    /// Placement.
    pub anchor: Anchor,
    /// Thickness for edges, in percent of the screen.
    pub thickness: f32,
    /// Width for corners and centre, percent.
    pub width: f32,
    /// Height for corners and centre, percent.
    pub height: f32,
    /// Stacking.
    pub layer: Layer,
    /// Opacity 0..1.
    pub opacity: f32,
    /// Dark halo behind the visuals, 0..1 (for light wallpapers).
    pub backdrop: f32,
    /// Clicks pass through.
    pub click_through: bool,
    /// Save to the config so it starts with Sonolux.
    pub keep: bool,
    /// Validation message.
    pub error: Option<String>,
}

impl NewInstance {
    /// Defaults with a name not in `taken`.
    pub fn new(taken: &[&str]) -> Self {
        let name = (1..)
            .map(|n| if n == 1 { "desktop".to_owned() } else { format!("desktop-{n}") })
            .find(|n| !taken.contains(&n.as_str()))
            .unwrap_or_else(|| "desktop-new".to_owned());
        Self {
            name,
            output: "all".into(),
            anchor: Anchor::Bottom,
            thickness: 35.0,
            width: 40.0,
            height: 40.0,
            layer: Layer::Top,
            opacity: 1.0,
            backdrop: 0.0,
            click_through: true,
            keep: true,
            error: None,
        }
    }

    /// Check the name.
    pub fn validate(&self, taken: &[&str]) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the instance a name.".into());
        }
        // The daemon's rule (letters, digits, '_', '.', '-', at most 64).
        if sonolux_core::config::check_instance_name(name).is_err() {
            return Err(
                "Use up to 64 letters, digits, dots, dashes or underscores, starting with a letter or digit."
                    .into(),
            );
        }
        if taken.contains(&name) {
            return Err(format!("An instance called \u{201c}{name}\u{201d} already exists."));
        }
        Ok(())
    }

    /// The instance to start.
    pub fn to_config(&self) -> InstanceConfig {
        let pct = |p: f32| Dimension::Percent((p.clamp(5.0, 100.0) * 10.0).round() / 10.0);
        let (width, height) = match self.anchor {
            Anchor::Fill => (Dimension::Full, Dimension::Full),
            Anchor::Top | Anchor::Bottom => (Dimension::Full, pct(self.thickness)),
            Anchor::Left | Anchor::Right => (pct(self.thickness), Dimension::Full),
            _ => (pct(self.width), pct(self.height)),
        };
        InstanceConfig {
            name: self.name.trim().to_owned(),
            mode: Mode::Desktop,
            output: self.output.clone(),
            layer: self.layer,
            anchor: self.anchor,
            width,
            height,
            opacity: self.opacity,
            backdrop: self.backdrop,
            click_through: self.click_through,
            autostart: true,
            ..InstanceConfig::default()
        }
    }
}

/// Plain-language placement, e.g. "Along the bottom edge, 35% tall, on top".
pub fn describe_placement(cfg: &InstanceConfig) -> String {
    let size = |d: Dimension, what: &str| match d {
        Dimension::Full => String::new(),
        Dimension::Percent(p) => format!(", {p}% {what}"),
        Dimension::Px(px) => format!(", {px} px {what}"),
    };
    let place = match cfg.anchor {
        Anchor::Fill => "Covers the whole screen".to_owned(),
        Anchor::Top => format!("Along the top edge{}", size(cfg.height, "tall")),
        Anchor::Bottom => format!("Along the bottom edge{}", size(cfg.height, "tall")),
        Anchor::Left => format!("Along the left edge{}", size(cfg.width, "wide")),
        Anchor::Right => format!("Along the right edge{}", size(cfg.width, "wide")),
        Anchor::Center => format!("In the centre{}", size(cfg.width, "wide")),
        Anchor::TopLeft => format!("Top-left corner{}", size(cfg.width, "wide")),
        Anchor::TopRight => format!("Top-right corner{}", size(cfg.width, "wide")),
        Anchor::BottomLeft => format!("Bottom-left corner{}", size(cfg.width, "wide")),
        Anchor::BottomRight => format!("Bottom-right corner{}", size(cfg.width, "wide")),
    };
    format!("{place}, {}", layer_label(cfg.layer).to_lowercase())
}

fn layer_label(layer: Layer) -> &'static str {
    match layer {
        Layer::Background => "With the wallpaper",
        Layer::Bottom => "On the desktop",
        Layer::Top => "On top",
        Layer::Overlay => "Above everything",
    }
}

fn mode_icon(mode: Mode) -> Icon {
    match mode {
        Mode::Desktop => Icon::DesktopLayer,
        Mode::Window => Icon::Window,
        Mode::Fullscreen => Icon::Fullscreen,
        Mode::Stream => Icon::Screens,
    }
}

impl SonoluxApp {
    pub(crate) fn page_instances(&mut self, ui: &mut Ui, tokens: &Tokens) {
        if !self.state.connected() {
            not_running(self, ui, tokens);
            return;
        }
        self.check_picker();
        let mut open = false;
        page_header(ui, tokens, "Instances", "Each instance shows Sonolux on one or more screens.", |ui| {
            open = widgets::button(ui, tokens, Kind::Primary, Some(Icon::Plus), "Add desktop instance")
                .clicked();
        });
        if open {
            self.instances_ui.open_form(&self.state);
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let running: Vec<InstanceStatus> = self.state.instances().to_vec();
            if running.is_empty() {
                ui.label(RichText::new("Nothing is running.").font(font::body()).color(tokens.text_dim));
            }
            for inst in &running {
                self.instance_row(ui, tokens, inst);
                ui.add_space(space::M);
            }
            self.saved_instances(ui, tokens, &running);
            ui.add_space(space::M);
            self.fullscreen_card(ui, tokens);
            ui.add_space(space::XL);
        });
        self.add_form(ui, tokens);
    }

    fn instance_row(&mut self, ui: &mut Ui, tokens: &Tokens, inst: &InstanceStatus) {
        let preset_name = self.state.preset(&inst.preset).map_or(inst.preset.clone(), |p| p.name.clone());
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                let tint = if inst.paused { tokens.warn } else { tokens.violet };
                ui.painter().circle_filled(r.center(), 22.0, fade(tint, 0.16));
                paint::icon(
                    ui.painter(),
                    Rect::from_center_size(r.center(), vec2(22.0, 22.0)),
                    mode_icon(inst.mode),
                    tint,
                );
                ui.add_space(space::S);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&inst.name).font(font::title()).color(tokens.text));
                        let (color, text) = if inst.problem.is_some() && inst.outputs.is_empty() {
                            (tokens.bad, "No output")
                        } else if inst.paused {
                            (tokens.warn, "Paused")
                        } else if inst.idle {
                            (tokens.text_dim, "Resting")
                        } else {
                            (tokens.good, "Live")
                        };
                        widgets::badge(ui, text, color, tokens).on_hover_text(instance_state(inst));
                    });
                    let detail = format!(
                        "{} on {}, showing {}",
                        mode_label(inst.mode),
                        outputs_label(&inst.outputs),
                        preset_name
                    );
                    ui.add(
                        egui::Label::new(RichText::new(detail).font(font::body()).color(tokens.text_dim))
                            .truncate(),
                    );
                    if inst.mode == Mode::Desktop {
                        self.layer_choice(ui, tokens, inst);
                        self.backdrop_slider(ui, tokens, &inst.name);
                    }
                    self.background_choice(ui, tokens, inst);
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if widgets::small_icon_button(ui, tokens, Icon::Stop, "Stop this instance").clicked() {
                        self.send(
                            Request::StopInstance { name: inst.name.clone() },
                            format!("stop {}", inst.name),
                            Some(format!("Stopped {}.", inst.name)),
                        );
                    }
                    let (icon, tip) =
                        if inst.paused { (Icon::Play, "Resume") } else { (Icon::Pause, "Pause") };
                    if widgets::small_icon_button(ui, tokens, icon, tip).clicked() {
                        self.send(Request::TogglePause { instance: Some(inst.name.clone()) }, "pause", None);
                    }
                });
            });
        });
    }

    /// "On top" / "On the desktop" / "Above everything" for a desktop instance: applied at once,
    /// and saved in the config when the instance comes from there.
    fn layer_choice(&mut self, ui: &mut Ui, tokens: &Tokens, inst: &InstanceStatus) {
        // An older daemon neither reports nor changes the layer.
        let Some(current) = inst.layer else { return };
        let mut picked = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Position").font(font::body()).color(tokens.text_dim))
                .on_hover_text(layer_help(current));
            for layer in [Layer::Top, Layer::Bottom, Layer::Overlay] {
                if widgets::chip(ui, tokens, layer_label(layer), current == layer)
                    .on_hover_text(layer_help(layer))
                    .clicked()
                    && current != layer
                {
                    picked = Some(layer);
                }
            }
            if !matches!(current, Layer::Top | Layer::Bottom | Layer::Overlay) {
                ui.label(RichText::new(layer_label(current)).font(font::caption()).color(tokens.text_dim));
            }
        });
        let Some(layer) = picked else { return };
        let name = inst.name.clone();
        self.send(
            Request::SetLayer { instance: Some(name.clone()), layer },
            format!("move {name}"),
            Some(format!("{name}: {}.", layer_label(layer).to_lowercase())),
        );
        if let Ok(editor) = &mut self.config {
            if editor.set_layer(&name, layer) {
                self.save_config(true);
            }
        }
    }

    /// "Picture": none, the desktop wallpaper or a chosen file under the
    /// visuals, and how it fills. Applied at once and saved in the config
    /// when the instance comes from there.
    fn background_choice(&mut self, ui: &mut Ui, tokens: &Tokens, inst: &InstanceStatus) {
        let current = inst.background.as_ref().map(|(image, _)| image.as_str());
        let fit = inst.background.as_ref().map_or(BackgroundFit::default(), |(_, f)| *f);
        let wallpaper = current.is_some_and(|i| i.eq_ignore_ascii_case(DESKTOP_WALLPAPER));
        let picking = self.instances_ui.picking.as_ref().is_some_and(|(n, _)| *n == inst.name);
        let mut picked: Option<(Option<String>, BackgroundFit)> = None;
        let mut choose = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Picture").font(font::body()).color(tokens.text_dim))
                .on_hover_text("A picture under the visuals: your wallpaper, or any image.");
            if widgets::chip(ui, tokens, "None", current.is_none()).clicked() && current.is_some() {
                picked = Some((None, fit));
            }
            if widgets::chip(ui, tokens, "My wallpaper", wallpaper)
                .on_hover_text("Your desktop's wallpaper; follows it when it changes.")
                .clicked()
                && !wallpaper
            {
                picked = Some((Some(DESKTOP_WALLPAPER.to_owned()), fit));
            }
            let file = current.filter(|_| !wallpaper);
            if widgets::chip(ui, tokens, if picking { "Choosing…" } else { "Choose…" }, file.is_some())
                .on_hover_text("Choose a PNG, JPEG, WebP or JPEG XL picture.")
                .clicked()
                && !picking
            {
                choose = true;
            }
            if let Some(file) = file {
                let name =
                    std::path::Path::new(file).file_name().map_or(file.into(), |n| n.to_string_lossy());
                ui.add(
                    egui::Label::new(RichText::new(name).font(font::caption()).color(tokens.text_dim))
                        .truncate(),
                )
                .on_hover_text(file);
            }
        });
        if current.is_some() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Fit").font(font::body()).color(tokens.text_dim));
                for (choice, label, help) in [
                    (BackgroundFit::Cover, "Fill", "Fills the visualizer, cropping the edges."),
                    (BackgroundFit::Contain, "Whole picture", "Shows all of it, with black bars."),
                    (BackgroundFit::Stretch, "Stretch", "Fills it, ignoring the picture's proportions."),
                    (BackgroundFit::Center, "Center", "Actual size, in the middle."),
                ] {
                    if widgets::chip(ui, tokens, label, fit == choice).on_hover_text(help).clicked()
                        && fit != choice
                    {
                        picked = Some((current.map(str::to_owned), choice));
                    }
                }
            });
        }
        if let Some(e) = inst.background_error.as_ref().filter(|_| current.is_some()) {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Can't show the picture: {e}"))
                        .font(font::caption())
                        .color(tokens.bad),
                )
                .truncate(),
            )
            .on_hover_text(e);
        }
        if choose {
            let (tx, rx) = std::sync::mpsc::channel();
            let repaint = ui.ctx().clone();
            crate::system::spawn_pick_image(tx, move || repaint.request_repaint());
            self.instances_ui.picking = Some((inst.name.clone(), rx));
        }
        if let Some((image, fit)) = picked {
            self.set_background(&inst.name, image, fit);
        }
    }

    /// A file chooser opened by [`Self::background_choice`] answered.
    fn check_picker(&mut self) {
        let Some((name, rx)) = &self.instances_ui.picking else { return };
        let Ok(result) = rx.try_recv() else { return };
        let name = name.clone();
        self.instances_ui.picking = None;
        match result {
            Ok(Some(path)) => {
                let fit = self
                    .state
                    .instances()
                    .iter()
                    .find(|i| i.name == name)
                    .and_then(|i| i.background.as_ref().map(|(_, f)| *f))
                    .unwrap_or_default();
                self.set_background(&name, Some(path), fit);
            }
            Ok(None) => {}
            Err(e) => {
                self.toast(format!("Couldn't open a file chooser. {e}"), crate::state::ToastKind::Error)
            }
        }
    }

    fn set_background(&mut self, name: &str, image: Option<String>, fit: BackgroundFit) {
        let ack = match &image {
            None => format!("{name}: no picture."),
            Some(i) if i == DESKTOP_WALLPAPER => format!("{name}: your wallpaper."),
            Some(_) => format!("{name}: new picture."),
        };
        self.send(
            Request::SetBackground { instance: Some(name.to_owned()), image: image.clone(), fit: Some(fit) },
            format!("picture {name}"),
            Some(ack),
        );
        if let Ok(editor) = &mut self.config {
            if editor.set_background(name, image, Some(fit)) {
                self.save_config(false);
            }
        }
    }

    /// "Dark halo" slider for a desktop instance: saved in the config and
    /// applied with a reload when the drag ends.
    fn backdrop_slider(&mut self, ui: &mut Ui, tokens: &Tokens, name: &str) {
        let Ok(editor) = &self.config else { return };
        let current =
            editor.edited.effective_instances().iter().find(|c| c.name == name).map_or(0.0, |c| c.backdrop);
        let mut value = current;
        let mut save = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Dark halo").font(font::body()).color(tokens.text_dim))
                .on_hover_text("A soft shadow behind the visuals. Helps on light wallpapers.");
            let r = widgets::slider_row(ui, tokens, &mut value, 0.0..=1.0, 0.05, |v| {
                if v <= 0.0 {
                    "Off".to_owned()
                } else {
                    format!("{:.0}%", v * 100.0)
                }
            });
            save = r.drag_stopped() || (r.changed() && !r.dragged());
        });
        if value != current {
            if let Ok(editor) = &mut self.config {
                editor.set_backdrop(name, value);
            }
        }
        if save {
            self.save_config(true);
        }
    }

    fn saved_instances(&mut self, ui: &mut Ui, tokens: &Tokens, running: &[InstanceStatus]) {
        let Ok(editor) = &self.config else { return };
        let saved: Vec<InstanceConfig> = editor
            .edited
            .effective_instances()
            .into_iter()
            .filter(|c| !running.iter().any(|r| r.name == c.name))
            .collect();
        if saved.is_empty() {
            return;
        }
        widgets::section(
            ui,
            tokens,
            "Saved, not running",
            "These start with Sonolux. Start one now or remove it.",
        );
        for cfg in saved {
            widgets::card(tokens).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 22.0, tokens.raised);
                    paint::icon(
                        ui.painter(),
                        Rect::from_center_size(r.center(), vec2(22.0, 22.0)),
                        mode_icon(cfg.mode),
                        tokens.text_dim,
                    );
                    ui.add_space(space::S);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(&cfg.name).font(font::title()).color(tokens.text));
                        let detail = if cfg.mode == Mode::Desktop {
                            describe_placement(&cfg)
                        } else {
                            mode_label(cfg.mode).to_owned()
                        };
                        ui.add(
                            egui::Label::new(RichText::new(detail).font(font::body()).color(tokens.text_dim))
                                .truncate(),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, tokens, Kind::Quiet, None, "Remove").clicked() {
                            if let Ok(editor) = &mut self.config {
                                editor.remove_instance(&cfg.name);
                            }
                            self.save_config(false);
                        }
                        if widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Play), "Start").clicked() {
                            self.send(
                                Request::StartInstance { instance: cfg.clone() },
                                format!("start {}", cfg.name),
                                Some(format!("Started {}.", cfg.name)),
                            );
                        }
                    });
                });
            });
            ui.add_space(space::M);
        }
    }

    fn fullscreen_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Full screen").font(font::title()).color(tokens.text));
            ui.label(
                RichText::new(
                    "An opaque visualizer that fills a monitor, like a media player. Press Esc to close it.",
                )
                .font(font::body())
                .color(tokens.text_dim),
            );
            ui.add_space(space::M);
            let outputs = self.state.outputs.clone();
            let chosen = self.instances_ui.fullscreen_output.clone();
            let target =
                chosen.clone().or_else(|| outputs.iter().find(|o| o.primary).map(|o| o.name.clone()));
            ui.horizontal(|ui| {
                if !outputs.is_empty() {
                    let w = (ui.available_width() - 220.0).clamp(180.0, 380.0);
                    if let Some(name) =
                        monitor_picker(ui, tokens, &outputs, target.as_deref(), vec2(w, 112.0))
                    {
                        self.instances_ui.fullscreen_output = Some(name);
                    }
                    ui.add_space(space::L);
                }
                let label = match &target {
                    Some(name) if outputs.len() > 1 => format!("Open on {name}"),
                    _ => "Open full screen".to_owned(),
                };
                if widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Fullscreen), &label).clicked() {
                    self.open_fullscreen(chosen, None);
                }
            });
        });
    }

    fn add_form(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let Some(mut form) = self.instances_ui.form.take() else { return };
        let mut close = false;
        let mut submit = false;
        let outputs = self.state.outputs.clone();
        let modal = egui::Modal::new(egui::Id::new("add-instance"))
            .frame(
                egui::Frame::new()
                    .fill(tokens.surface)
                    .stroke(Stroke::new(1.0_f32, tokens.line))
                    .corner_radius(CornerRadius::same(radius::HERO))
                    .inner_margin(egui::Margin::same(24)),
            )
            .backdrop_color(egui::Color32::from_black_alpha(if tokens.dark { 150 } else { 80 }));
        let response = modal.show(ui.ctx(), |ui| {
            let width = (ui.ctx().content_rect().width() - 120.0).clamp(380.0, 560.0);
            ui.set_width(width);
            ui.label(RichText::new("Add a desktop instance").font(font::heading()).color(tokens.text));
            // On a small window the intro goes, so the form gets the room.
            let compact = ui.ctx().content_rect().height() < 560.0;
            if !compact {
                ui.label(
                    RichText::new("A transparent visualizer that sits on your desktop. Clicks go through it to whatever is behind.")
                        .font(font::body())
                        .color(tokens.text_dim),
                );
            }
            ui.add_space(if compact { space::S } else { space::L });
            let h = (ui.ctx().content_rect().height() - if compact { 190.0 } else { 260.0 }).max(180.0);
            egui::ScrollArea::vertical()
                .max_height(h)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                // Keep the fields clear of the scroll bar.
                ui.set_max_width(ui.available_width() - 18.0);
                widgets::setting_row(ui, tokens, "Name", "Used by the sonolux command.", |ui| {
                    widgets::text_input(ui, &mut form.name, "desktop-2", ui.available_width())
                });
                widgets::setting_row(ui, tokens, "Screen", "", |ui| {
                    let label = match form.output.as_str() {
                        "all" => "All screens".to_owned(),
                        "primary" => "Primary screen".to_owned(),
                        o => o.to_owned(),
                    };
                    egui::ComboBox::from_id_salt("new-output").height(360.0).selected_text(label).width(ui.available_width() - 4.0).show_ui(ui, |ui| {
                        ui.selectable_value(&mut form.output, "all".into(), "All screens");
                        ui.selectable_value(&mut form.output, "primary".into(), "Primary screen");
                        for o in &outputs {
                            ui.selectable_value(&mut form.output, o.name.clone(), format!("{} ({}\u{00d7}{})", o.name, o.width, o.height));
                        }
                    });
                });
                widgets::setting_row(ui, tokens, "Position", "Where on the screen it sits.", |ui| {
                    anchor_picker(ui, tokens, &mut form.anchor);
                });
                match form.anchor {
                    Anchor::Fill => {}
                    Anchor::Top | Anchor::Bottom => {
                        widgets::setting_row(ui, tokens, "Height", "Percent of the screen.", |ui| {
                            widgets::slider_row(ui, tokens, &mut form.thickness, 5.0..=100.0, 1.0, |v| format!("{v:.0}%"));
                        });
                    }
                    Anchor::Left | Anchor::Right => {
                        widgets::setting_row(ui, tokens, "Width", "Percent of the screen.", |ui| {
                            widgets::slider_row(ui, tokens, &mut form.thickness, 5.0..=100.0, 1.0, |v| format!("{v:.0}%"));
                        });
                    }
                    _ => {
                        widgets::setting_row(ui, tokens, "Width", "Percent of the screen.", |ui| {
                            widgets::slider_row(ui, tokens, &mut form.width, 5.0..=100.0, 1.0, |v| format!("{v:.0}%"));
                        });
                        widgets::setting_row(ui, tokens, "Height", "Percent of the screen.", |ui| {
                            widgets::slider_row(ui, tokens, &mut form.height, 5.0..=100.0, 1.0, |v| format!("{v:.0}%"));
                        });
                    }
                }
                widgets::setting_row(ui, tokens, "Layer", layer_help(form.layer), |ui| {
                    egui::ComboBox::from_id_salt("new-layer").height(360.0).selected_text(layer_label(form.layer)).width(ui.available_width() - 4.0).show_ui(ui, |ui| {
                        for layer in [Layer::Background, Layer::Bottom, Layer::Top, Layer::Overlay] {
                            ui.selectable_value(&mut form.layer, layer, layer_label(layer));
                        }
                    });
                });
                widgets::setting_row(ui, tokens, "Opacity", "", |ui| {
                    widgets::slider_row(ui, tokens, &mut form.opacity, 0.05..=1.0, 0.05, |v| format!("{:.0}%", v * 100.0));
                });
                widgets::setting_row(
                    ui,
                    tokens,
                    "Dark halo",
                    "A soft shadow behind the visuals. Helps on light wallpapers.",
                    |ui| {
                        widgets::slider_row(ui, tokens, &mut form.backdrop, 0.0..=1.0, 0.05, |v| {
                            if v <= 0.0 { "Off".to_owned() } else { format!("{:.0}%", v * 100.0) }
                        });
                    },
                );
                widgets::setting_row(ui, tokens, "Let clicks through", "Recommended: the desktop stays usable.", |ui| {
                    widgets::toggle(ui, tokens, &mut form.click_through);
                });
                widgets::setting_row(ui, tokens, "Start with Sonolux", "Save it so it comes back after a restart.", |ui| {
                    widgets::toggle(ui, tokens, &mut form.keep);
                });
            });
            if let Some(err) = &form.error {
                ui.add_space(space::S);
                ui.label(RichText::new(err).font(font::body()).color(tokens.bad));
            }
            ui.add_space(space::L);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = space::S;
                if widgets::button(ui, tokens, Kind::Primary, Some(Icon::Plus), "Add instance").clicked() {
                    submit = true;
                }
                if widgets::button(ui, tokens, Kind::Quiet, None, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if response.should_close() {
            close = true;
        }
        if submit {
            let taken: Vec<String> = self.state.instances().iter().map(|i| i.name.clone()).collect();
            let taken_refs: Vec<&str> = taken.iter().map(String::as_str).collect();
            match form.validate(&taken_refs) {
                Ok(()) => {
                    let cfg = form.to_config();
                    if form.keep {
                        if let Ok(editor) = &mut self.config {
                            editor.add_instance(cfg.clone());
                        }
                        self.save_config(false);
                    }
                    self.send(
                        Request::StartInstance { instance: cfg.clone() },
                        format!("start {}", cfg.name),
                        Some(format!("Started {}.", cfg.name)),
                    );
                    close = true;
                }
                Err(e) => form.error = Some(e),
            }
        }
        if !close {
            self.instances_ui.form = Some(form);
        }
    }
}

fn layer_help(layer: Layer) -> &'static str {
    match layer {
        Layer::Background => "Some desktops draw their own wallpaper over this layer.",
        Layer::Bottom => "Like a desktop widget: on the wallpaper, behind every window.",
        Layer::Top => "Floats over your windows; clicks go through it. Steps aside for full-screen apps.",
        Layer::Overlay => {
            "Above everything, even full-screen video and games, and over the taskbar too: \
             for a film, pick Edge Glow here."
        }
    }
}

/// The monitors in their real arrangement; click one to pick it. Returns the
/// clicked output's name.
fn monitor_picker(
    ui: &mut Ui,
    tokens: &Tokens,
    outputs: &[sonolux_core::output::OutputInfo],
    selected: Option<&str>,
    size: egui::Vec2,
) -> Option<String> {
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let logical = |o: &sonolux_core::output::OutputInfo| {
        let s = if o.scale > 0.0 { o.scale as f32 } else { 1.0 };
        Rect::from_min_size(pos2(o.x as f32, o.y as f32), vec2(o.width as f32 / s, o.height as f32 / s))
    };
    let bounds = outputs.iter().map(logical).reduce(|a, b| a.union(b))?;
    let k = (area.width() / bounds.width()).min(area.height() / bounds.height());
    let offset = area.min + (area.size() - bounds.size() * k) / 2.0;
    let mut clicked = None;
    for o in outputs {
        let r = logical(o);
        let rect = Rect::from_min_size(offset + (r.min - bounds.min) * k, r.size() * k).shrink(3.0);
        let response = ui.interact(rect, ui.id().with(("monitor", &o.name)), Sense::click());
        let is_selected = selected == Some(o.name.as_str());
        let p = ui.painter();
        let fill = if response.hovered() { fade(tokens.violet, 0.18) } else { tokens.raised };
        p.rect_filled(rect, 8.0, fill);
        if is_selected {
            paint::aurora_outline(p, tokens, rect, 8.0, 2.0);
        } else {
            p.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, tokens.line), StrokeKind::Inside);
        }
        let fg = if is_selected { tokens.text } else { tokens.text_dim };
        p.text(rect.center() - vec2(0.0, 8.0), egui::Align2::CENTER_CENTER, &o.name, font::label_small(), fg);
        let detail = format!("{}\u{00d7}{}{}", o.width, o.height, if o.primary { ", primary" } else { "" });
        p.text(
            rect.center() + vec2(0.0, 9.0),
            egui::Align2::CENTER_CENTER,
            detail,
            font::caption(),
            tokens.text_faint,
        );
        widgets::focus_ring(ui, &response, rect, 8.0, tokens);
        let tip = if o.description.is_empty() { o.name.clone() } else { o.description.clone() };
        if response.on_hover_text(tip).clicked() {
            clicked = Some(o.name.clone());
        }
    }
    clicked
}

/// A miniature screen with clickable zones for each anchor.
fn anchor_picker(ui: &mut Ui, tokens: &Tokens, anchor: &mut Anchor) {
    let size = vec2(176.0, 99.0);
    let (rect, _) = ui.allocate_exact_size(size + vec2(0.0, 30.0), Sense::hover());
    let screen = Rect::from_min_size(rect.min, size);
    let painter = ui.painter();
    painter.rect_filled(screen, 8.0, tokens.raised);
    painter.rect_stroke(screen, 8.0, Stroke::new(1.0_f32, tokens.line), StrokeKind::Inside);
    let s = screen.shrink(6.0);
    let edge = 14.0;
    let corner = vec2(34.0, 24.0);
    let zones = [
        (Anchor::TopLeft, Rect::from_min_size(s.min, corner), "Top-left corner"),
        (
            Anchor::TopRight,
            Rect::from_min_size(pos2(s.right() - corner.x, s.top()), corner),
            "Top-right corner",
        ),
        (
            Anchor::BottomLeft,
            Rect::from_min_size(pos2(s.left(), s.bottom() - corner.y), corner),
            "Bottom-left corner",
        ),
        (Anchor::BottomRight, Rect::from_min_size(s.max - corner, corner), "Bottom-right corner"),
        (
            Anchor::Top,
            Rect::from_min_max(
                pos2(s.left() + corner.x + 4.0, s.top()),
                pos2(s.right() - corner.x - 4.0, s.top() + edge),
            ),
            "Top edge",
        ),
        (
            Anchor::Bottom,
            Rect::from_min_max(
                pos2(s.left() + corner.x + 4.0, s.bottom() - edge),
                pos2(s.right() - corner.x - 4.0, s.bottom()),
            ),
            "Bottom edge",
        ),
        (
            Anchor::Left,
            Rect::from_min_max(
                pos2(s.left(), s.top() + corner.y + 4.0),
                pos2(s.left() + edge, s.bottom() - corner.y - 4.0),
            ),
            "Left edge",
        ),
        (
            Anchor::Right,
            Rect::from_min_max(
                pos2(s.right() - edge, s.top() + corner.y + 4.0),
                pos2(s.right(), s.bottom() - corner.y - 4.0),
            ),
            "Right edge",
        ),
        (Anchor::Center, Rect::from_center_size(s.center(), vec2(52.0, 30.0)), "Centre"),
    ];
    for (value, zone, label) in zones {
        let id = ui.id().with(("anchor", label));
        let response = ui.interact(zone, id, Sense::click());
        let selected = *anchor == value || *anchor == Anchor::Fill;
        let p = ui.painter();
        if selected {
            paint::aurora_rect(p, tokens, zone, 4.0, if *anchor == Anchor::Fill { 0.55 } else { 1.0 });
        } else {
            let fill =
                if response.hovered() { fade(tokens.violet, 0.35) } else { fade(tokens.text_faint, 0.22) };
            p.rect_filled(zone, 4.0, fill);
        }
        widgets::focus_ring(ui, &response, zone, 4.0, tokens);
        if response.on_hover_text(label).clicked() {
            *anchor = value;
        }
    }
    let chip_rect = Rect::from_min_size(pos2(rect.left(), screen.bottom() + 6.0), vec2(size.x, 24.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(chip_rect));
    if widgets::chip(&mut child, tokens, "Whole screen", *anchor == Anchor::Fill).clicked() {
        *anchor = Anchor::Fill;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_instance_names_are_unique() {
        assert_eq!(NewInstance::new(&[]).name, "desktop");
        assert_eq!(NewInstance::new(&["desktop"]).name, "desktop-2");
        assert_eq!(NewInstance::new(&["desktop", "desktop-2"]).name, "desktop-3");
    }

    #[test]
    fn validation_explains_problems() {
        let form = NewInstance::new(&[]);
        assert!(form.validate(&[]).is_ok());
        assert!(form.validate(&["desktop"]).unwrap_err().contains("already exists"));
        let bad = NewInstance { name: "my bar".into(), ..form.clone() };
        assert!(bad.validate(&[]).is_err());
        let empty = NewInstance { name: "  ".into(), ..form };
        assert!(empty.validate(&[]).is_err());
    }

    #[test]
    fn sizes_follow_the_anchor() {
        let mut form = NewInstance::new(&[]);
        form.anchor = Anchor::Top;
        form.thickness = 20.0;
        let cfg = form.to_config();
        assert_eq!((cfg.width, cfg.height), (Dimension::Full, Dimension::Percent(20.0)));
        form.anchor = Anchor::Right;
        let cfg = form.to_config();
        assert_eq!((cfg.width, cfg.height), (Dimension::Percent(20.0), Dimension::Full));
        form.anchor = Anchor::BottomRight;
        form.width = 30.0;
        form.height = 25.0;
        let cfg = form.to_config();
        assert_eq!((cfg.width, cfg.height), (Dimension::Percent(30.0), Dimension::Percent(25.0)));
        assert_eq!(cfg.mode, Mode::Desktop);
        form.anchor = Anchor::Fill;
        assert_eq!(form.to_config().height, Dimension::Full);
    }

    #[test]
    fn placement_reads_naturally() {
        let cfg = InstanceConfig::default();
        assert_eq!(describe_placement(&cfg), "Along the bottom edge, 35% tall, on top");
        let corner = InstanceConfig {
            anchor: Anchor::TopRight,
            width: Dimension::Px(300),
            layer: Layer::Bottom,
            ..cfg
        };
        assert_eq!(describe_placement(&corner), "Top-right corner, 300 px wide, on the desktop");
    }
}
