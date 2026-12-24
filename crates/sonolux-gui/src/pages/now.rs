//! "Now playing": the current preset, transport controls and the live meter.

use std::time::Instant;

use eframe::egui::{
    self, vec2, Align, Align2, CornerRadius, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui,
};
use sonolux_core::config::Mode;
use sonolux_core::ipc::{AudioState, Request};

use super::{category_label, instance_state, mode_label, outputs_label};
use crate::app::{not_running, page_header, Page, SonoluxApp};
use crate::paint::Icon;
use crate::theme::{fade, font, radius, space, Tokens};
use crate::widgets::{self, Kind};

impl SonoluxApp {
    pub(crate) fn page_now(&mut self, ui: &mut Ui, tokens: &Tokens) {
        if !self.state.connected() {
            not_running(self, ui, tokens);
            return;
        }
        let subtitle = match (self.state.target(), self.state.focus()) {
            (_, None) => "Nothing is showing right now.".to_owned(),
            (None, Some(_)) => format!("Controlling all {} instances.", self.state.instances().len()),
            (Some(_), Some(i)) => format!("{} on {}.", mode_label(i.mode), outputs_label(&i.outputs)),
        };
        page_header(ui, tokens, "Now playing", &subtitle, |ui| self.instance_picker(ui, tokens, true));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.hero(ui, tokens);
            ui.add_space(space::L);
            let wide = ui.available_width() >= 640.0;
            if wide {
                let gap = space::L;
                let left_w = ((ui.available_width() - gap) * 0.58).floor();
                let right_w = ui.available_width() - gap - left_w;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.x = space::S;
                        self.audio_card(ui, tokens)
                    });
                    ui.add_space(gap);
                    ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.x = space::S;
                        self.look_card(ui, tokens)
                    });
                });
            } else {
                self.audio_card(ui, tokens);
                ui.add_space(space::L);
                self.look_card(ui, tokens);
            }
            ui.add_space(space::XL);
        });
    }

    fn hero(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let focus = self.state.focus().cloned();
        let frame = Frame::new()
            .fill(tokens.surface)
            .stroke(Stroke::new(1.0_f32, tokens.line))
            .corner_radius(CornerRadius::same(radius::HERO))
            .inner_margin(Margin::same(20));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let Some(inst) = focus else {
                self.nothing_showing(ui, tokens);
                return;
            };
            let preset = self.state.preset(&inst.preset).cloned();
            let avail = ui.available_width();
            let stacked = avail < 560.0;
            let thumb_w = if stacked { avail } else { (avail * 0.4).clamp(200.0, 300.0) };
            let thumb_h = (thumb_w * 9.0 / 16.0).round();
            let layout =
                if stacked { Layout::top_down(Align::Min) } else { Layout::left_to_right(Align::Min) };
            ui.with_layout(layout, |ui| {
                ui.spacing_mut().item_spacing = vec2(space::XL, space::M);
                let (rect, _) = ui.allocate_exact_size(vec2(thumb_w, thumb_h), Sense::hover());
                let tex = preset.as_ref().and_then(|p| self.thumbs.get(p, &self.state.palettes));
                widgets::thumbnail(ui.painter(), rect, tex, CornerRadius::same(radius::THUMB), tokens);
                if inst.paused {
                    let pill = Rect::from_min_size(rect.left_top() + vec2(10.0, 10.0), vec2(74.0, 24.0));
                    let p = ui.painter();
                    p.rect_filled(pill, 12.0, egui::Color32::from_black_alpha(180));
                    p.circle_filled(egui::pos2(pill.left() + 13.0, pill.center().y), 3.5, tokens.warn);
                    p.text(
                        egui::pos2(pill.left() + 23.0, pill.center().y),
                        Align2::LEFT_CENTER,
                        "Paused",
                        font::label_small(),
                        egui::Color32::WHITE,
                    );
                }

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S;
                    let name = preset.as_ref().map_or(inst.preset.as_str(), |p| p.name.as_str());
                    ui.add(
                        egui::Label::new(RichText::new(name).font(font::display_large()).color(tokens.text))
                            .truncate(),
                    );
                    if let Some(p) = &preset {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = space::S;
                            ui.label(
                                RichText::new(category_label(p.category))
                                    .font(font::label_small())
                                    .color(tokens.text_dim),
                            );
                            if inst.kept {
                                widgets::badge(ui, "Kept", tokens.violet, tokens)
                                    .on_hover_text("The playlist leaves this one on");
                            }
                            if p.transparent {
                                widgets::badge(ui, "Desktop-ready", tokens.teal, tokens).on_hover_text(
                                    "Has a transparent background, so it works as a desktop layer",
                                );
                            }
                            widgets::cost_dots(ui, tokens, p.cost);
                        });
                        if !p.description.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&p.description).font(font::body()).color(tokens.text_dim),
                                )
                                .wrap(),
                            );
                        }
                    }
                    ui.add_space(space::S);
                    self.transport(ui, tokens, inst.paused, inst.kept);
                });
            });
        });
    }

    fn transport(&mut self, ui: &mut Ui, tokens: &Tokens, paused: bool, kept: bool) {
        let instance = self.state.target();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::M;
            if widgets::icon_button(ui, tokens, Icon::Prev, "Previous preset (\u{2190})", 40.0, false)
                .clicked()
            {
                self.send(
                    Request::Previous { instance: instance.clone() },
                    "switch to the previous preset",
                    None,
                );
            }
            let (icon, tip) =
                if paused { (Icon::Play, "Resume (Space)") } else { (Icon::Pause, "Pause (Space)") };
            if widgets::icon_button(ui, tokens, icon, tip, 52.0, true).clicked() {
                self.send(Request::TogglePause { instance: instance.clone() }, "pause", None);
            }
            if widgets::icon_button(ui, tokens, Icon::Next, "Next preset (N)", 40.0, false).clicked() {
                self.send(Request::Next { instance: instance.clone() }, "switch to the next preset", None);
            }
            if widgets::icon_button(ui, tokens, Icon::Shuffle, "Random preset (R)", 40.0, false).clicked() {
                self.send(Request::Random { instance: instance.clone() }, "pick a random preset", None);
            }
            let tip = if kept {
                "Kept: the playlist leaves this one on. Click to let it change again (K)"
            } else {
                "Keep this one: the playlist stops changing it (K)"
            };
            // Filled while kept, like a pressed button.
            if widgets::icon_button(ui, tokens, Icon::Pin, tip, 40.0, kept).clicked() {
                self.toggle_keep(kept);
            }
            ui.add_space(space::S);
            // In a narrow column the label would overflow: show the icon only.
            let fullscreen = if ui.available_width() >= 130.0 {
                widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Fullscreen), "Full screen")
                    .on_hover_text("Open this preset full screen (F)")
            } else {
                widgets::icon_button(
                    ui,
                    tokens,
                    Icon::Fullscreen,
                    "Open this preset full screen (F)",
                    40.0,
                    false,
                )
            };
            if fullscreen.clicked() {
                self.open_fullscreen(None, None);
            }
        });
    }

    fn nothing_showing(&mut self, ui: &mut Ui, tokens: &Tokens) {
        ui.vertical(|ui| {
            ui.label(RichText::new("No visualizer is running").font(font::title()).color(tokens.text));
            ui.label(
                RichText::new("Add one to your desktop, or open the full-screen view.")
                    .font(font::body())
                    .color(tokens.text_dim),
            );
            ui.add_space(space::M);
            ui.horizontal(|ui| {
                if widgets::button(ui, tokens, Kind::Primary, Some(Icon::Plus), "Add to desktop").clicked() {
                    self.page = Page::Instances;
                    self.instances_ui.open_form(&self.state);
                }
                if widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Fullscreen), "Open full screen")
                    .clicked()
                {
                    self.open_fullscreen(None, None);
                }
            });
        });
    }

    fn audio_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Live audio").font(font::title()).color(tokens.text));
            let status = self.state.status.as_ref();
            let live = matches!(status.map(|s| &s.audio_state), Some(AudioState::Playing));
            let (line, color) = match status.map(|s| (&s.audio_state, s)) {
                Some((AudioState::Error(e), _)) => (format!("Can't capture audio: {e}"), tokens.warn),
                Some((AudioState::Paused, _)) => {
                    ("Not listening while everything is paused".to_owned(), tokens.text_dim)
                }
                Some((AudioState::Connecting, _)) => {
                    ("Connecting to the sound server".to_owned(), tokens.text_dim)
                }
                Some((state, s)) => {
                    let device =
                        if s.audio_device.is_empty() { "default output" } else { s.audio_device.as_str() };
                    let what = if matches!(state, AudioState::Silent) { "Listening to" } else { "Hearing" };
                    (format!("{what} {device}"), tokens.text_dim)
                }
                None => (String::new(), tokens.text_dim),
            };
            let label = egui::Label::new(RichText::new(line).font(font::caption()).color(tokens.ink(color)));
            // Errors need to be read in full; device names can be cut short.
            if color == tokens.warn {
                ui.add(label.wrap());
                if ui
                    .add(
                        egui::Label::new(
                            RichText::new("Choose another source in Settings")
                                .font(font::label_small())
                                .color(tokens.ink(tokens.violet)),
                        )
                        .sense(Sense::click()),
                    )
                    .clicked()
                {
                    self.page = Page::Settings;
                }
            } else {
                ui.add(label.truncate());
            }
            ui.add_space(space::M);
            self.meter.ui(ui, tokens, 150.0, live);
        });
    }

    fn look_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let Some(inst) = self.state.focus().cloned() else { return };
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(mode_label(inst.mode)).font(font::title()).color(tokens.text));
            let state = format!("\u{201c}{}\u{201d}, {}", inst.name, instance_state(&inst).to_lowercase());
            let color = if inst.paused { tokens.warn } else { tokens.text_dim };
            ui.add(
                egui::Label::new(RichText::new(state).font(font::caption()).color(tokens.ink(color)))
                    .truncate(),
            );
            ui.add_space(space::M);

            if inst.mode == Mode::Desktop {
                ui.label(RichText::new("Opacity").font(font::label()).color(tokens.text));
                let mut opacity = self.tune.opacity_edit.unwrap_or(inst.opacity);
                let r = widgets::slider_row(ui, tokens, &mut opacity, 0.05..=1.0, 0.05, |v| {
                    format!("{:.0}%", v * 100.0)
                });
                if r.changed() {
                    self.tune.opacity_edit = Some(opacity);
                    if self.tune.throttle.ready("opacity", Instant::now()) {
                        self.send(
                            Request::SetOpacity { instance: self.state.target(), opacity },
                            "change the opacity",
                            None,
                        );
                    }
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    self.send(
                        Request::SetOpacity { instance: self.state.target(), opacity },
                        "change the opacity",
                        None,
                    );
                }
                if !r.dragged() && !r.has_focus() {
                    self.tune.opacity_edit = None;
                }
                ui.add_space(space::M);
            }

            ui.horizontal(|ui| {
                ui.label(RichText::new("Colours").font(font::label()).color(tokens.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let change = ui.add(
                        egui::Label::new(
                            RichText::new("Change")
                                .font(font::label_small())
                                .color(tokens.ink(tokens.violet)),
                        )
                        .sense(Sense::click()),
                    );
                    if change.on_hover_text("Pick colours and adjust this preset").clicked() {
                        self.page = Page::Tune;
                    }
                });
            });
            let palette_name = self.palette_label(&inst.palette, &inst.preset);
            let colors = self.palette_colors(&inst.palette, &inst.preset, tokens);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            widgets::swatch_bar(ui, rect, &colors, 11.0);
            ui.add(
                egui::Label::new(RichText::new(palette_name).font(font::caption()).color(tokens.text_dim))
                    .truncate(),
            );
        });
    }

    /// Display name of a palette selector.
    pub(crate) fn palette_label(&self, selector: &str, preset: &str) -> String {
        match selector {
            "preset" | "" => {
                let own = self
                    .state
                    .preset(preset)
                    .and_then(|p| p.palette.as_deref())
                    .and_then(|id| self.state.palette(id));
                own.map_or_else(
                    || "The preset's own colours".to_owned(),
                    |p| format!("{} (the preset's own)", p.name),
                )
            }
            "auto" => "Auto, slowly cycling".to_owned(),
            "accent" => "Desktop accent colour".to_owned(),
            id => self.state.palette(id).map_or_else(|| id.to_owned(), |p| p.name.clone()),
        }
    }

    /// Swatch colours for a palette selector.
    pub(crate) fn palette_colors(&self, selector: &str, preset: &str, tokens: &Tokens) -> Vec<egui::Color32> {
        let from = |id: &str| -> Option<Vec<egui::Color32>> {
            let p = self.state.palette(id)?;
            Some(p.swatch.iter().filter_map(|h| widgets::hex_color(h)).collect())
        };
        let aurora = || (0..8).map(|i| tokens.aurora(i as f32 / 7.0)).collect::<Vec<_>>();
        match selector {
            "preset" | "" => self
                .state
                .preset(preset)
                .and_then(|p| p.palette.clone())
                .and_then(|id| from(&id))
                .unwrap_or_else(aurora),
            "auto" => {
                let all: Vec<egui::Color32> = self
                    .state
                    .palettes
                    .iter()
                    .filter_map(|p| p.swatch.get(p.swatch.len() * 2 / 3).and_then(|h| widgets::hex_color(h)))
                    .take(8)
                    .collect();
                if all.len() >= 2 {
                    all
                } else {
                    aurora()
                }
            }
            "accent" => vec![fade(tokens.violet, 0.25), tokens.violet, egui::Color32::WHITE],
            hex if hex.starts_with('#') => {
                let c = widgets::hex_color(hex).unwrap_or(tokens.violet);
                vec![
                    c.lerp_to_gamma(egui::Color32::BLACK, 0.75),
                    c,
                    c.lerp_to_gamma(egui::Color32::WHITE, 0.6),
                ]
            }
            id => from(id).unwrap_or_else(aurora),
        }
    }
}
