//! Usage: how much of the processor Sonolux used over the last day or
//! week, hour by hour or day by day, and on which visualizations, like a
//! laptop's battery history. The figures come from the visualizer
//! ([`sonolux_core::ipc::Request::Usage`]), refreshed every few seconds
//! while the page is open (see `SonoluxApp::update_live`).

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Rect, RichText, Sense, Stroke, Ui};
use sonolux_core::config::UsageConfig;
use sonolux_core::usage::view::{duration, percent, Span};
use sonolux_core::usage::{clear_history, history_file, saved_report, UsageReport};

use super::usage_model::{Model, SeriesKind};
use crate::app::{not_running, page_header, Page, SonoluxApp};
use crate::paint::Icon;
use crate::state::ToastKind;
use crate::system::Task;
use crate::theme::{fade, font, space, Tokens};
use crate::widgets::{self, Kind};

/// Height of the chart's plot area.
const CHART_HEIGHT: f32 = 170.0;
/// Room for the scale's labels, left of the plot.
const GUTTER: f32 = 44.0;

/// Page state that is not the daemon's.
#[derive(Debug, Default)]
pub struct UsageUi {
    /// Last 24 hours or last 7 days.
    pub span: Span,
    /// The saved history, shown while no visualizer runs.
    saved: Option<UsageReport>,
}

/// The history file, also for what was saved before the history was
/// switched off.
fn saved_file() -> std::path::PathBuf {
    history_file(&UsageConfig { history: true }).unwrap_or_else(sonolux_core::paths::usage_file)
}

impl UsageUi {
    /// Read the saved history (nothing recorded, or unreadable: none).
    pub fn load_saved(&mut self) {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        self.saved = saved_report(&saved_file(), at).ok().filter(|r| !r.slots.is_empty());
    }
}

fn series_color(tokens: &Tokens, kind: &SeriesKind) -> Color32 {
    match kind {
        SeriesKind::Preset(0) => tokens.teal,
        SeriesKind::Preset(1) => tokens.violet,
        SeriesKind::Preset(_) => tokens.pink,
        SeriesKind::Others => fade(tokens.text_dim, 0.55),
        SeriesKind::Idle => fade(tokens.text_faint, 0.45),
    }
}

impl SonoluxApp {
    pub(crate) fn page_usage(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let running = self.state.connected();
        if !running && self.usage_ui.saved.is_none() {
            not_running(self, ui, tokens);
            return;
        }
        let mut span = self.usage_ui.span;
        page_header(ui, tokens, "Usage", "How much of your computer's processor Sonolux has used.", |ui| {
            // The header lays its right side out right to left.
            widgets::segmented(
                ui,
                tokens,
                &[(Span::Week, "Last 7 days"), (Span::Day, "Last 24 hours")],
                &mut span,
            );
        });
        self.usage_ui.span = span;
        ui.add_space(space::M);

        let shown = if running { &self.state.usage } else { &self.usage_ui.saved };
        let Some(report) = shown.clone() else {
            let text = match &self.state.usage_problem {
                Some(_) => {
                    "The running visualizer is older than this window and does not record its usage. \
                            Restart Sonolux to see it here."
                }
                None => "Loading\u{2026}",
            };
            ui.label(RichText::new(text).font(font::body()).color(tokens.text_dim));
            return;
        };
        let presets = &self.state.presets;
        let name =
            |id: &str| presets.iter().find(|p| p.id == id).map_or_else(|| id.to_owned(), |p| p.name.clone());
        let model = Model::new(&report, span, &name, &sonolux_core::usage::view::local_offset);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(860.0));
            if !running {
                self.stopped_card(ui, tokens);
                ui.add_space(space::L);
            }
            summary_card(ui, tokens, &report, &model);
            ui.add_space(space::L);
            chart_card(ui, tokens, &model);
            ui.add_space(space::L);
            if !model.series.is_empty() {
                breakdown_card(ui, tokens, &model);
                ui.add_space(space::L);
            }
            if self.tips_card(ui, tokens, &report, &model) {
                self.page = Page::Settings;
            }
            ui.add_space(space::L);
            self.history_card(ui, tokens);
            ui.add_space(space::XL);
        });
    }

    /// The figures below are the saved ones.
    fn stopped_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let text = "Sonolux isn't running. This is what it used until it stopped.";
                ui.label(RichText::new(text).font(font::body()).color(tokens.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::button(ui, tokens, Kind::Primary, Some(Icon::Power), "Start Sonolux")
                        .clicked()
                    {
                        self.run_task(ui.ctx(), Task::StartDaemon);
                    }
                });
            });
        });
    }

    /// Where the history is kept, and the way to keep none.
    fn history_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let mut on = match &self.config {
            Ok(editor) => editor.edited.usage.history,
            Err(_) => return,
        };
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section(ui, tokens, "This history", "");
            let changed = widgets::setting_row(
                ui,
                tokens,
                "Keep a usage history",
                "The last 8 days, on this computer only: nothing is sent anywhere. Off: figures for the \
                 current run only, and nothing is saved.",
                |ui| widgets::toggle(ui, tokens, &mut on).changed(),
            );
            if changed {
                if let Ok(editor) = &mut self.config {
                    editor.edited.usage.history = on;
                }
                self.save_config(true);
            }
            let path = saved_file();
            if path.exists() {
                ui.add_space(space::S);
                if widgets::button(ui, tokens, Kind::Secondary, None, "Delete the saved history")
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    match clear_history(&path) {
                        Ok(_) => self.toast("Deleted the usage history.", ToastKind::Info),
                        Err(e) => {
                            self.toast(format!("Couldn't delete the usage history. {e}"), ToastKind::Error)
                        }
                    }
                    self.usage_ui.saved = None;
                    // Ask the running visualizer again at once.
                    self.last_usage_poll = None;
                }
            }
        });
    }

    /// Ways to use less; true when the user asked for the settings.
    fn tips_card(&self, ui: &mut Ui, tokens: &Tokens, report: &UsageReport, model: &Model) -> bool {
        let software = report.software || model.software_share() > 0.5;
        if !software && model.totals.drawing_secs <= 0.0 {
            return false;
        }
        let mut open = false;
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section(ui, tokens, "Using less", "");
            let mut tip = |text: &str| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("\u{2022}").font(font::body()).color(tokens.text_dim));
                    ui.add(
                        egui::Label::new(RichText::new(text).font(font::body()).color(tokens.text_dim))
                            .wrap(),
                    );
                });
            };
            if software {
                tip("Sonolux draws on the processor (software rendering). With \"Use the GPU\" on, \
                     the GPU draws instead, for a small fraction of the processor time.");
            }
            tip("Every frame costs processor time: a lower frame rate or render scale saves in \
                 proportion, and visualizations marked low cost in the Gallery use less.");
            ui.add_space(space::S);
            open = widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Settings), "Performance settings")
                .clicked();
        });
        open
    }
}

/// One figure: a small title, the value, and a line under it, kept within
/// `width`.
fn stat(ui: &mut Ui, tokens: &Tokens, width: f32, title: &str, value: &str, detail: &str) {
    ui.allocate_ui(vec2(width, 0.0), |ui| {
        // The full column, whatever the text's width, so columns line up.
        ui.set_width(width);
        ui.vertical(|ui| {
            ui.set_max_width(width - space::L);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).font(font::label_small()).color(tokens.text_dim));
            ui.label(RichText::new(value).font(font::heading()).color(tokens.text));
            ui.add(
                egui::Label::new(RichText::new(detail).font(font::caption()).color(tokens.text_dim)).wrap(),
            );
        });
    });
}

fn summary_card(ui: &mut Ui, tokens: &Tokens, report: &UsageReport, model: &Model) {
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let cpus = model.cpus;
        let third = (ui.available_width() / 3.0).floor();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (now_value, now_detail) = match report.now_cores {
                Some(cores) => {
                    let how = match (report.drawing, report.software) {
                        (false, _) => "not drawing",
                        (true, true) => "drawing on the processor",
                        (true, false) => "drawing on the GPU",
                    };
                    (percent(cores / f64::from(cpus)), format!("{cores:.1} of {cpus} threads \u{b7} {how}"))
                }
                None => ("\u{2013}".to_owned(), "measuring\u{2026}".to_owned()),
            };
            stat(ui, tokens, third, "Now", &now_value, &now_detail);
            let period = match model.span {
                Span::Day => "Last 24 hours",
                Span::Week => "Last 7 days",
            };
            let detail = format!("processor time \u{b7} {} on average", percent(model.average));
            stat(ui, tokens, third, period, &duration(model.totals.cpu_secs), &detail);
            let drew = if model.totals.drawing_secs <= 0.0 {
                "nothing drawn".to_owned()
            } else {
                match model.software_share() {
                    s if s >= 0.995 => "all with software rendering".to_owned(),
                    s if s <= 0.005 => "all on the GPU".to_owned(),
                    s => format!("{} with software rendering", percent(s)),
                }
            };
            stat(ui, tokens, third, "Drawing", &duration(model.totals.drawing_secs), &drew);
        });
        if !report.saved {
            ui.add_space(space::S);
            ui.label(
                RichText::new("This visualizer keeps no history: the figures cover this run only.")
                    .font(font::caption())
                    .color(tokens.text_faint),
            );
        }
    });
}

fn chart_card(ui: &mut Ui, tokens: &Tokens, model: &Model) {
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let help = match model.span {
            Span::Day => "Share of the processor, hour by hour. Hover over a bar for details.",
            Span::Week => "Share of the processor, day by day. Hover over a bar for details.",
        };
        widgets::section(ui, tokens, "Processor use", help);
        ui.add_space(space::S);
        chart(ui, tokens, model);
        if !model.series.is_empty() {
            ui.add_space(space::S);
            legend(ui, tokens, model);
        }
    });
}

fn chart(ui: &mut Ui, tokens: &Tokens, model: &Model) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, CHART_HEIGHT + 24.0), Sense::hover());
    let painter = ui.painter_at(rect.expand(2.0));
    let plot = Rect::from_min_max(
        pos2(rect.left() + GUTTER, rect.top() + 6.0),
        pos2(rect.right(), rect.top() + CHART_HEIGHT),
    );
    let y_of = |share: f64| plot.bottom() - (share / model.scale).clamp(0.0, 1.0) as f32 * plot.height();

    // Scale: zero, half and top.
    for frac in [0.0, 0.5, 1.0] {
        let y = y_of(model.scale * frac);
        let color = if frac == 0.0 { tokens.line } else { fade(tokens.line, 0.6) };
        painter.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], Stroke::new(1.0_f32, color));
        painter.text(
            pos2(plot.left() - 8.0, y),
            Align2::RIGHT_CENTER,
            axis_percent(model.scale * frac),
            font::caption(),
            tokens.text_faint,
        );
    }

    let n = model.bars.len().max(1);
    let slot = plot.width() / n as f32;
    let gap = (slot * 0.24).clamp(2.0, 14.0);
    let hovered = response.hover_pos().and_then(|p| {
        let i = ((p.x - plot.left()) / slot).floor();
        (plot.x_range().contains(p.x) && i >= 0.0).then_some(i as usize).filter(|i| *i < model.bars.len())
    });
    for (i, bar) in model.bars.iter().enumerate() {
        let x0 = plot.left() + i as f32 * slot;
        let column = Rect::from_min_max(pos2(x0, plot.top()), pos2(x0 + slot, plot.bottom()));
        if hovered == Some(i) {
            painter.rect_filled(column, CornerRadius::same(4), fade(tokens.raised, 0.8));
        }
        let left = x0 + gap / 2.0;
        let right = x0 + slot - gap / 2.0;
        let mut acc = 0.0;
        let top_part = bar.parts.iter().rposition(|p| *p > 0.0);
        for (k, part) in bar.parts.iter().enumerate() {
            if *part <= 0.0 {
                continue;
            }
            let (y1, y0) = (y_of(acc), y_of(acc + part));
            acc += part;
            if y1 - y0 < 0.5 {
                continue;
            }
            let round = if Some(k) == top_part { 3 } else { 0 };
            let corner = CornerRadius { nw: round, ne: round, sw: 0, se: 0 };
            let mut color = series_color(tokens, &model.series[k].kind);
            if bar.current {
                color = fade(color, 0.75);
            }
            painter.rect_filled(Rect::from_min_max(pos2(left, y0), pos2(right, y1)), corner, color);
        }
        if let Some(label) = &bar.label {
            painter.text(
                pos2(x0 + slot / 2.0, plot.bottom() + 6.0),
                Align2::CENTER_TOP,
                label,
                font::caption(),
                if bar.current { tokens.text } else { tokens.text_dim },
            );
        }
    }
    if model.is_empty() {
        painter.text(
            plot.center(),
            Align2::CENTER_CENTER,
            "Nothing recorded yet",
            font::body(),
            tokens.text_dim,
        );
    }

    if let Some(i) = hovered {
        let bar = &model.bars[i];
        response.on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(260.0);
            ui.label(RichText::new(&bar.title).font(font::label()).color(tokens.text));
            let t = &bar.bucket.totals;
            if t.running_secs <= 0.0 && t.cpu_secs <= 0.0 {
                ui.label(
                    RichText::new("Sonolux was not running.").font(font::caption()).color(tokens.text_dim),
                );
                return;
            }
            let line = format!(
                "{} of the processor, {} of processor time",
                percent(bar.share),
                duration(t.cpu_secs)
            );
            ui.label(RichText::new(line).font(font::caption()).color(tokens.text_dim));
            let drew = if t.drawing_secs <= 0.0 {
                "Drew nothing (waiting for sound or paused)".to_owned()
            } else if t.software_secs >= t.drawing_secs * 0.5 {
                format!("Drew for {}, with software rendering", duration(t.drawing_secs))
            } else {
                format!("Drew for {}, on the GPU", duration(t.drawing_secs))
            };
            ui.label(RichText::new(drew).font(font::caption()).color(tokens.text_dim));
            for (k, part) in bar.parts.iter().enumerate() {
                if *part > 0.0 && bar.share > 0.0 {
                    let s = &model.series[k];
                    let secs = t.cpu_secs * part / bar.share;
                    ui.horizontal(|ui| {
                        dot(ui, series_color(tokens, &s.kind));
                        ui.label(
                            RichText::new(format!("{} {}", s.name, duration(secs)))
                                .font(font::caption())
                                .color(tokens.text),
                        );
                    });
                }
            }
        });
    }
}

/// A scale label: "5%", "0.5%".
fn axis_percent(share: f64) -> String {
    let p = share * 100.0;
    if (p - p.round()).abs() < 1e-6 {
        format!("{p:.0}%")
    } else {
        format!("{p:.1}%")
    }
}

fn dot(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 4.0, color);
}

fn legend(ui: &mut Ui, tokens: &Tokens, model: &Model) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for s in &model.series {
            dot(ui, series_color(tokens, &s.kind));
            ui.label(RichText::new(&s.name).font(font::caption()).color(tokens.text_dim));
            ui.add_space(space::S);
        }
    });
}

fn breakdown_card(ui: &mut Ui, tokens: &Tokens, model: &Model) {
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section(
            ui,
            tokens,
            "By visualization",
            "Estimated: each moment's processor time is shared among what was drawing then.",
        );
        ui.add_space(space::XS);
        let width = ui.available_width();
        let name_w = (width * 0.3).clamp(120.0, 240.0);
        let figures_w = 150.0;
        let bar_w = (width - name_w - figures_w - space::L * 2.0).max(40.0);
        for s in &model.series {
            ui.horizontal(|ui| {
                ui.set_height(28.0);
                ui.allocate_ui(vec2(name_w, 28.0), |ui| {
                    ui.set_width(name_w);
                    ui.horizontal_centered(|ui| {
                        dot(ui, series_color(tokens, &s.kind));
                        ui.add(
                            egui::Label::new(RichText::new(&s.name).font(font::label()).color(tokens.text))
                                .truncate(),
                        );
                    });
                });
                ui.add_space(space::L);
                let (r, _) = ui.allocate_exact_size(vec2(bar_w, 28.0), Sense::hover());
                let track = Rect::from_center_size(r.center(), vec2(r.width(), 8.0));
                ui.painter().rect_filled(track, CornerRadius::same(4), tokens.raised);
                let fill = Rect::from_min_size(
                    track.min,
                    vec2(track.width() * s.share.clamp(0.0, 1.0) as f32, track.height()),
                );
                ui.painter().rect_filled(fill, CornerRadius::same(4), series_color(tokens, &s.kind));
                ui.add_space(space::L);
                ui.label(
                    RichText::new(format!("{}  \u{b7}  {}", duration(s.cpu_secs), percent(s.share)))
                        .font(font::body())
                        .color(tokens.text_dim),
                );
            });
        }
    });
}
