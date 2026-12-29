//! Tune: the current preset's colours and parameters, applied live.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Align, Color32, Layout, Rect, RichText, Sense, Ui};
use sonolux_core::ipc::{InstanceStatus, Request};
use sonolux_core::preset::{ParamKind, ParamSpec, ParamValue};

use super::tune_save::{Leave, Looks};
use super::Throttle;
use crate::app::{not_running, page_header, Page, SonoluxApp};
use crate::paint::{self, Icon};
use crate::theme::{fade, font, radius, space, Tokens};
use crate::widgets::{self, Kind};

/// How long the status may lag behind a palette that was just picked.
const PALETTE_LAG: Duration = Duration::from_secs(2);

/// State of the Tune page.
#[derive(Debug, Default)]
pub struct TuneUi {
    /// Values set from this page, shown until the preset or instance changes
    /// (the daemon's status lags a little behind a slider drag).
    pub overrides: HashMap<String, ParamValue>,
    /// Which (instance, preset) the overrides belong to.
    pub owner: Option<(String, String)>,
    /// The palette just picked, until the status has it.
    palette: Option<(String, Instant)>,
    /// Something was changed on this page and not saved since.
    pub touched: bool,
    /// Someone goes while changes are not saved: where to, and the changes.
    /// (A copy: the playlist may move on while the question is open.)
    pub leaving: Option<(Leave, Looks)>,
    /// The question is answered: let the window close.
    pub closing: bool,
    /// Opacity while being dragged on the Now page.
    pub opacity_edit: Option<f32>,
    /// The palette colour being picked.
    pub own_color: Option<String>,
    /// Nothing newer than what was sent.
    pub own_color_sent: bool,
    /// Rate limit for live updates.
    pub throttle: Throttle,
}

/// Slider range for a numeric parameter without explicit bounds.
pub fn param_range(spec: &ParamSpec) -> (f32, f32) {
    let default = spec.default.as_f32().unwrap_or(0.0);
    let lo = spec.min.unwrap_or(if default < 0.0 { default * 2.0 } else { 0.0 });
    let hi = spec.max.unwrap_or_else(|| (default.abs() * 2.0).max(lo + 1.0));
    if hi > lo {
        (lo, hi)
    } else {
        (lo, lo + 1.0)
    }
}

/// Step for a numeric parameter's slider.
pub fn param_step(spec: &ParamSpec) -> f32 {
    match (spec.kind, spec.step) {
        (_, Some(step)) if step > 0.0 => step,
        (ParamKind::Int, _) => 1.0,
        _ => {
            let (lo, hi) = param_range(spec);
            // About 100 steps, rounded to a tidy power of ten.
            10f32.powf(((hi - lo) / 100.0).log10().floor())
        }
    }
}

/// Format a value with as many decimals as its step needs.
pub fn format_value(v: f32, step: f32) -> String {
    let decimals = if step >= 1.0 { 0 } else { (-step.log10()).ceil().clamp(0.0, 4.0) as usize };
    format!("{v:.decimals$}")
}

impl SonoluxApp {
    pub(crate) fn page_tune(&mut self, ui: &mut Ui, tokens: &Tokens) {
        if !self.state.connected() {
            not_running(self, ui, tokens);
            return;
        }
        let Some(inst) = self.state.focus().cloned() else {
            page_header(ui, tokens, "Tune", "Nothing is running, so there is nothing to adjust yet.", |_| {});
            if widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Screens), "Go to instances").clicked()
            {
                self.page = Page::Instances;
            }
            return;
        };
        let owner = (inst.name.clone(), inst.preset.clone());
        if self.tune.owner.as_ref() != Some(&owner) {
            if self.tune.owner.as_ref().is_none_or(|(instance, _)| *instance != owner.0) {
                self.tune.palette = None;
                self.tune.touched = false;
            }
            self.tune.overrides.clear();
            self.tune.own_color = None;
            self.tune.own_color_sent = true;
            self.tune.owner = Some(owner);
        }
        let preset = self.state.preset(&inst.preset).cloned();
        let title = preset.as_ref().map_or(inst.preset.clone(), |p| p.name.clone());
        let subtitle = format!("Changes show on {} right away. Save keeps them.", inst.name);
        page_header(ui, tokens, &title, &subtitle, |ui| self.instance_picker(ui, tokens, false));
        self.save_bar(ui, tokens);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            widgets::card(tokens).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Colours").font(font::title()).color(tokens.text));
                let unlisted = self.config.as_ref().is_ok_and(|e| e.instance(&inst.name).is_none());
                let text = if !unlisted {
                    "Pick a palette for this instance."
                } else {
                    "Pick a palette for this instance. It isn't in your config file, so the palette lasts \
                     until it stops."
                };
                ui.label(RichText::new(text).font(font::caption()).color(tokens.text_dim));
                ui.add_space(space::M);
                let palette = self.tune_palette(&inst);
                self.palette_grid(ui, tokens, &inst.name, &palette, &inst.preset);
            });
            ui.add_space(space::L);
            widgets::card(tokens).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Parameters").font(font::title()).color(tokens.text));
                let params = preset.as_ref().map(|p| p.params.clone()).unwrap_or_default();
                if params.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "{title} has no adjustable parameters. Try another palette instead."
                        ))
                        .font(font::body())
                        .color(tokens.text_dim),
                    );
                    return;
                }
                ui.label(
                    RichText::new("Drag a slider, or focus it and use the arrow keys.")
                        .font(font::caption())
                        .color(tokens.text_dim),
                );
                ui.add_space(space::M);
                let current: HashMap<String, ParamValue> = inst.params.iter().cloned().collect();
                for spec in &params {
                    let value = self
                        .tune
                        .overrides
                        .get(&spec.id)
                        .or_else(|| current.get(&spec.id))
                        .cloned()
                        .unwrap_or_else(|| spec.default.clone());
                    self.param_row(ui, tokens, &inst.name, spec, value);
                }
            });
            ui.add_space(space::XL);
        });
    }

    /// The palette on screen: the one just picked, else what the status says.
    pub(super) fn tune_palette(&self, inst: &InstanceStatus) -> String {
        let picked = self.tune.palette.as_ref().filter(|(_, at)| at.elapsed() < PALETTE_LAG);
        picked.map_or_else(|| inst.palette.clone(), |(p, _)| p.clone())
    }

    pub(super) fn pick_palette(&mut self, instance: &str, palette: String) {
        self.tune.palette = Some((palette.clone(), Instant::now()));
        self.send(
            Request::SetPalette { instance: Some(instance.to_owned()), palette },
            "change the palette",
            None,
        );
    }

    pub(super) fn set_param(&mut self, instance: &str, name: &str, value: ParamValue, force: bool) {
        self.tune.overrides.insert(name.to_owned(), value.clone());
        if force || self.tune.throttle.ready(name, Instant::now()) {
            self.send(
                Request::SetParam { instance: Some(instance.to_owned()), name: name.to_owned(), value },
                format!("change {name}"),
                None,
            );
        }
    }

    fn param_row(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        instance: &str,
        spec: &ParamSpec,
        value: ParamValue,
    ) {
        let help = spec.description.clone().unwrap_or_default();
        let is_default = spec.coerce(&value).ok() == spec.coerce(&spec.default).ok();
        let mut reset = false;
        widgets::setting_row(ui, tokens, &spec.label, &help, |ui| {
            ui.spacing_mut().item_spacing.x = space::S;
            // Right-to-left: the reset button first, so controls line up.
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            if !is_default {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
                reset =
                    widgets::small_icon_button(&mut child, tokens, Icon::Reset, "Back to default").clicked();
            }
            // The control area runs right to left: switches and colours hug the
            // right edge like everywhere else; sliders take the full width.
            match spec.kind {
                ParamKind::Float | ParamKind::Int => {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (lo, hi) = param_range(spec);
                        let step = param_step(spec);
                        let mut v = value.as_f32().unwrap_or(lo);
                        let response =
                            widgets::slider_row(ui, tokens, &mut v, lo..=hi, step, |x| format_value(x, step));
                        if response.changed() {
                            let new = if spec.kind == ParamKind::Int {
                                ParamValue::Int(v.round() as i64)
                            } else {
                                ParamValue::Float(v)
                            };
                            let dragging = response.dragged();
                            self.tune.touched = true;
                            self.set_param(instance, &spec.id, new, !dragging);
                        } else if response.drag_stopped() {
                            if let Some(v) = self.tune.overrides.get(&spec.id).cloned() {
                                self.set_param(instance, &spec.id, v, true);
                            }
                        }
                    });
                }
                ParamKind::Bool => {
                    let mut on = matches!(value, ParamValue::Bool(true));
                    if widgets::toggle(ui, tokens, &mut on).changed() {
                        self.tune.touched = true;
                        self.set_param(instance, &spec.id, ParamValue::Bool(on), true);
                    }
                }
                ParamKind::Color => {
                    let mut hex = match &value {
                        ParamValue::Text(s) => s.clone(),
                        _ => "#ffffff".to_owned(),
                    };
                    if widgets::color_field(ui, tokens, &mut hex) {
                        self.tune.touched = true;
                        self.set_param(instance, &spec.id, ParamValue::Text(hex), false);
                    }
                }
            }
        });
        if reset {
            self.tune.touched = true;
            self.set_param(instance, &spec.id, spec.default.clone(), true);
        }
    }

    fn palette_grid(&mut self, ui: &mut Ui, tokens: &Tokens, instance: &str, current: &str, preset: &str) {
        let mut options: Vec<(String, String)> = vec![
            ("preset".into(), "Preset's own".into()),
            ("auto".into(), "Auto".into()),
            ("accent".into(), "Desktop accent".into()),
        ];
        options.extend(self.state.palettes.iter().map(|p| (p.id.clone(), p.name.clone())));
        let current = if current.is_empty() { "preset" } else { current };
        // The colour just picked wins over the status, which lags behind.
        let picked = self.tune.own_color.clone().filter(|_| current.starts_with('#'));
        let own = picked.unwrap_or_else(|| {
            if current.starts_with('#') { current } else { widgets::OWN_COLOR }.to_owned()
        });
        options.push((own.clone(), "Your own colour".into()));
        let current = if current.starts_with('#') { own.as_str() } else { current };
        let gap = space::M;
        let min_w = 120.0;
        let avail = ui.available_width();
        let cols = (((avail + gap) / (min_w + gap)).floor() as usize).max(1);
        let tile_w = ((avail - gap * (cols - 1) as f32) / cols as f32).floor();
        let mut chosen = None;
        for row in options.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (id, name) in row {
                    let (rect, response) = ui.allocate_exact_size(vec2(tile_w, 62.0), Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, id == current, name)
                    });
                    let bar = Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(rect.width(), 32.0));
                    let selected = id == current;
                    if selected {
                        paint::aurora_outline(
                            ui.painter(),
                            tokens,
                            bar.expand(3.0),
                            f32::from(radius::CONTROL) + 3.0,
                            2.0,
                        );
                    } else if response.hovered() {
                        ui.painter().rect_stroke(
                            bar.expand(3.0),
                            f32::from(radius::CONTROL) + 3.0,
                            egui::Stroke::new(1.0_f32, fade(tokens.violet, 0.6)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let colors = self.palette_colors(id, preset, tokens);
                    widgets::swatch_bar(ui, bar, &colors, f32::from(radius::CONTROL));
                    if id == "accent" {
                        paint::icon(
                            ui.painter(),
                            Rect::from_center_size(bar.center(), vec2(18.0, 18.0)),
                            Icon::Sparkle,
                            Color32::WHITE,
                        );
                    }
                    let fg = if selected { tokens.text } else { tokens.text_dim };
                    let f = if selected { font::label_small() } else { font::caption() };
                    let galley = ui.painter().layout(name.clone(), f, fg, rect.width());
                    ui.painter().galley(pos2(rect.left(), bar.bottom() + 8.0), galley, fg);
                    widgets::focus_ring(ui, &response, bar, f32::from(radius::CONTROL), tokens);
                    let tip = match id.as_str() {
                        "preset" => "The colours the preset was designed with".to_owned(),
                        "auto" => "Drifts slowly through all palettes".to_owned(),
                        "accent" => "Follows your desktop's accent colour".to_owned(),
                        _ => name.clone(),
                    };
                    if response.on_hover_text(tip).clicked() && !selected {
                        chosen = Some(id.clone());
                    }
                }
            });
            ui.add_space(gap);
        }
        if current.starts_with('#') {
            let mut hex = own.clone();
            let changed =
                widgets::setting_row(ui, tokens, "Your own colour", super::settings::OWN_COLOR_HELP, |ui| {
                    widgets::color_field(ui, tokens, &mut hex)
                });
            if changed {
                self.tune.own_color = Some(hex);
                self.tune.own_color_sent = false;
            }
            // Dragging in the picker changes it many times a second; the
            // last one always gets through.
            if !self.tune.own_color_sent {
                if self.tune.throttle.ready("palette", Instant::now()) {
                    chosen = self.tune.own_color.clone();
                    self.tune.own_color_sent = true;
                } else {
                    ui.ctx().request_repaint_after(super::Throttle::INTERVAL);
                }
            }
        }
        if let Some(palette) = chosen {
            self.tune.touched = true;
            self.pick_palette(instance, palette);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(
        kind: ParamKind,
        default: ParamValue,
        min: Option<f32>,
        max: Option<f32>,
        step: Option<f32>,
    ) -> ParamSpec {
        ParamSpec { id: "x".into(), label: "X".into(), kind, default, min, max, step, description: None }
    }

    #[test]
    fn ranges_and_steps_have_sensible_defaults() {
        let s = spec(ParamKind::Float, ParamValue::Float(1.0), Some(0.0), Some(4.0), Some(0.05));
        assert_eq!(param_range(&s), (0.0, 4.0));
        assert_eq!(param_step(&s), 0.05);
        let open = spec(ParamKind::Float, ParamValue::Float(1.5), None, None, None);
        assert_eq!(param_range(&open), (0.0, 3.0));
        assert!((param_step(&open) - 0.01).abs() < 1e-6);
        let int = spec(ParamKind::Int, ParamValue::Int(64), Some(8.0), Some(256.0), None);
        assert_eq!(param_step(&int), 1.0);
        let degenerate = spec(ParamKind::Float, ParamValue::Float(0.0), Some(2.0), Some(2.0), None);
        assert_eq!(param_range(&degenerate), (2.0, 3.0));
    }

    #[test]
    fn values_format_to_their_step() {
        assert_eq!(format_value(1.23456, 0.05), "1.23");
        assert_eq!(format_value(64.0, 1.0), "64");
        assert_eq!(format_value(0.5, 0.1), "0.5");
    }
}
