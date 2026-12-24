//! The gallery: every preset as a card. Click to show it, or open it full screen.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Frame, Key, Margin, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui,
};
use sonolux_core::ipc::{PresetInfo, Request};
use sonolux_core::preset::{Category, Cost};

use super::category_label;
use crate::app::{not_running, page_header, SonoluxApp};
use crate::paint::{self, Icon};
use crate::theme::{fade, font, radius, space, Tokens};
use crate::widgets::{self, Kind};

/// Gallery filters.
#[derive(Debug, Default)]
pub struct GalleryUi {
    /// Search text.
    pub query: String,
    /// Category filter (`None` = all).
    pub category: Option<Category>,
    /// Only presets that work as a transparent desktop layer.
    pub desktop_only: bool,
    /// Move keyboard focus to the search field on the next frame.
    pub focus_search: bool,
}

/// Presets matching the filters, sorted by name. Every word of `query` must
/// appear in the name, id, description or tags.
pub fn filter<'a>(
    presets: &'a [PresetInfo],
    query: &str,
    category: Option<Category>,
    desktop_only: bool,
) -> Vec<&'a PresetInfo> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut out: Vec<&PresetInfo> = presets
        .iter()
        .filter(|p| category.is_none_or(|c| p.category == c))
        .filter(|p| !desktop_only || p.transparent)
        .filter(|p| {
            if words.is_empty() {
                return true;
            }
            let haystack =
                format!("{} {} {} {}", p.name, p.id, p.description, p.tags.join(" ")).to_lowercase();
            words.iter().all(|w| haystack.contains(w.as_str()))
        })
        .collect();
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

const MIN_CARD: f32 = 196.0;

impl SonoluxApp {
    pub(crate) fn page_gallery(&mut self, ui: &mut Ui, tokens: &Tokens) {
        if !self.state.connected() {
            not_running(self, ui, tokens);
            return;
        }
        let total = self.state.presets.len();
        let where_ = match self.state.target() {
            Some(name) => format!("Click one to show it on {name}."),
            None if self.state.instances().is_empty() => "Click one to open it full screen.".to_owned(),
            None => "Click one to show it on every instance.".to_owned(),
        };
        let subtitle = format!("{total} visualizations. {where_}");
        page_header(ui, tokens, "Gallery", &subtitle, |ui| {
            self.instance_picker(ui, tokens, true);
            let hint = "Read the visualizations again, after adding or changing your own";
            if widgets::small_icon_button(ui, tokens, Icon::Reset, hint).clicked() {
                self.reload_presets();
            }
        });
        self.gallery_filters(ui, tokens);
        ui.add_space(space::L);

        let presets = filter(
            &self.state.presets,
            &self.gallery.query,
            self.gallery.category,
            self.gallery.desktop_only,
        )
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
        if presets.is_empty() {
            self.gallery_empty(ui, tokens);
            return;
        }
        let current = self.state.focus().map(|i| i.preset.clone());
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let gap = space::L;
            let avail = ui.available_width() - 2.0;
            let cols = (((avail + gap) / (MIN_CARD + gap)).floor() as usize).max(1);
            let card_w = ((avail - gap * (cols - 1) as f32) / cols as f32).floor();
            let card_h = (card_w * 9.0 / 16.0).round() + 66.0;
            for row in presets.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for preset in row {
                        let playing = current.as_deref() == Some(preset.id.as_str());
                        self.preset_card(ui, tokens, preset, vec2(card_w, card_h), playing);
                    }
                });
                ui.add_space(gap);
            }
            ui.add_space(space::S);
        });
    }

    fn gallery_filters(&mut self, ui: &mut Ui, tokens: &Tokens) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(space::S, space::S);
            // Search field with an icon.
            Frame::new()
                .fill(tokens.raised)
                .corner_radius(CornerRadius::same(radius::PILL))
                .inner_margin(Margin { left: 12, right: 6, top: 0, bottom: 0 })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 30.0), Sense::hover());
                        paint::icon(
                            ui.painter(),
                            Rect::from_center_size(r.center(), vec2(16.0, 16.0)),
                            Icon::Search,
                            tokens.text_dim,
                        );
                        let edit = egui::TextEdit::singleline(&mut self.gallery.query)
                            .hint_text("Search presets")
                            .frame(false)
                            .desired_width(180.0)
                            .margin(Margin::symmetric(4, 7))
                            .font(font::body());
                        let response = ui.add(edit);
                        if self.gallery.focus_search {
                            response.request_focus();
                            self.gallery.focus_search = false;
                        }
                        if response.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                            self.gallery.query.clear();
                        }
                        if !self.gallery.query.is_empty()
                            && widgets::small_icon_button(ui, tokens, Icon::Close, "Clear search").clicked()
                        {
                            self.gallery.query.clear();
                        }
                    });
                });
            ui.add_space(space::S);
            for (cat, label) in [
                (None, "All"),
                (Some(Category::Classic), "Classic"),
                (Some(Category::Retro), "Retro"),
                (Some(Category::Modern), "Modern"),
            ] {
                let r = widgets::chip(ui, tokens, label, self.gallery.category == cat);
                if r.clicked() {
                    self.gallery.category = cat;
                }
            }
            ui.add_space(space::S);
            let r = widgets::chip(ui, tokens, "Desktop-ready", self.gallery.desktop_only)
                .on_hover_text("Only presets with a transparent background, for desktop layers");
            if r.clicked() {
                self.gallery.desktop_only = !self.gallery.desktop_only;
            }
        });
        // What the dots on the cards mean.
        ui.add_space(space::XS);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(RichText::new("Dots show the GPU cost:").font(font::caption()).color(tokens.text_dim));
            for (cost, label) in [(Cost::Low, "low,"), (Cost::Medium, "medium,"), (Cost::High, "high")] {
                widgets::cost_dots(ui, tokens, cost);
                ui.label(RichText::new(label).font(font::caption()).color(tokens.text_dim));
            }
        });
    }

    fn gallery_empty(&mut self, ui: &mut Ui, tokens: &Tokens) {
        ui.add_space(space::XXL);
        ui.vertical_centered(|ui| {
            if self.state.presets.is_empty() {
                ui.label(RichText::new("No presets found").font(font::title()).color(tokens.text));
                ui.label(
                    RichText::new("Sonolux didn't report any visualizations. Reload them after adding some.")
                        .font(font::body())
                        .color(tokens.text_dim),
                );
                ui.add_space(space::M);
                if widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Reset), "Reload presets").clicked()
                {
                    self.reload_presets();
                }
                return;
            }
            let what = if self.gallery.query.trim().is_empty() {
                "No presets match these filters".to_owned()
            } else {
                format!("No presets match \u{201c}{}\u{201d}", self.gallery.query.trim())
            };
            ui.label(RichText::new(what).font(font::title()).color(tokens.text));
            ui.label(
                RichText::new("Try other words or another category.")
                    .font(font::body())
                    .color(tokens.text_dim),
            );
            ui.add_space(space::M);
            if widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Close), "Clear filters").clicked() {
                self.gallery = GalleryUi::default();
            }
        });
    }

    fn reload_presets(&mut self) {
        let ack = Some("Read the visualizations again.".to_owned());
        self.send(Request::ReloadPresets, "reload presets", ack);
    }

    fn preset_card(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        preset: &PresetInfo,
        size: egui::Vec2,
        playing: bool,
    ) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        // The targeted desktop layers would refuse it: shown dimmed, not clickable.
        let blocked = !preset.transparent && self.state.refuses_opaque();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, !blocked, &preset.name));
        let hovered = response.hovered() || response.has_focus();
        let painter = ui.painter();
        let r = f32::from(radius::CARD);

        if hovered {
            paint::soft_rect(
                painter,
                rect.translate(vec2(0.0, 6.0)),
                radius::CARD,
                22,
                0,
                Color32::from_black_alpha(if tokens.dark { 90 } else { 26 }),
            );
        }
        painter.rect_filled(rect, r, tokens.surface);
        let thumb = Rect::from_min_size(rect.min, vec2(rect.width(), (rect.width() * 9.0 / 16.0).round()));
        let tex = self.thumbs.get(preset, &self.state.palettes);
        widgets::thumbnail(
            painter,
            thumb,
            tex,
            CornerRadius { nw: radius::CARD, ne: radius::CARD, sw: 0, se: 0 },
            tokens,
        );
        if blocked {
            painter.rect_filled(
                thumb,
                CornerRadius { nw: radius::CARD, ne: radius::CARD, sw: 0, se: 0 },
                fade(tokens.bg, 0.7),
            );
            let label = "Window or full screen only";
            let galley =
                painter.layout_no_wrap(label.to_owned(), font::label_small(), Color32::from_gray(225));
            let pill =
                Rect::from_min_size(thumb.left_top() + vec2(10.0, 10.0), vec2(galley.size().x + 20.0, 24.0));
            painter.rect_filled(pill, 12.0, Color32::from_black_alpha(170));
            painter.galley(pill.center() - galley.size() / 2.0, galley, Color32::from_gray(225));
        } else if hovered {
            painter.rect_filled(
                thumb,
                CornerRadius { nw: radius::CARD, ne: radius::CARD, sw: 0, se: 0 },
                Color32::from_white_alpha(10),
            );
        }
        if playing {
            paint::aurora_outline(painter, tokens, rect.expand(1.0), r + 1.0, 2.0);
            let pill = Rect::from_min_size(thumb.left_top() + vec2(10.0, 10.0), vec2(76.0, 24.0));
            painter.rect_filled(pill, 12.0, Color32::from_black_alpha(170));
            paint::radial_glow(
                painter,
                pos2(pill.left() + 13.0, pill.center().y),
                7.0,
                fade(tokens.teal, 0.7),
            );
            painter.circle_filled(pos2(pill.left() + 13.0, pill.center().y), 3.5, tokens.teal);
            painter.text(
                pos2(pill.left() + 23.0, pill.center().y),
                Align2::LEFT_CENTER,
                "Playing",
                font::label_small(),
                Color32::WHITE,
            );
        } else {
            painter.rect_stroke(
                rect,
                r,
                Stroke::new(1.0_f32, if hovered { fade(tokens.violet, 0.7) } else { tokens.line }),
                StrokeKind::Inside,
            );
        }

        // Text block.
        let text_left = rect.left() + 14.0;
        let name_y = thumb.bottom() + 20.0;
        let name = painter.layout(preset.name.clone(), font::label(), tokens.text, rect.width() - 28.0);
        painter.galley(pos2(text_left, name_y - name.size().y / 2.0), name, tokens.text);
        let meta_y = thumb.bottom() + 44.0;
        let category = painter.layout_no_wrap(
            category_label(preset.category).to_owned(),
            font::caption(),
            tokens.text_dim,
        );
        let category_right = text_left + category.size().x;
        painter.galley(pos2(text_left, meta_y - category.size().y / 2.0), category, tokens.text_dim);

        // Badges, right-aligned on the meta line.
        let mut x = rect.right() - 14.0;
        let dots = Rect::from_min_max(pos2(x - 26.0, meta_y - 11.0), pos2(x, meta_y + 11.0));
        let mut dots_ui = ui.new_child(egui::UiBuilder::new().max_rect(dots));
        widgets::cost_dots(&mut dots_ui, tokens, preset.cost);
        x -= 34.0;
        if preset.transparent {
            // Narrow cards: a shorter badge, or none, rather than text on text.
            let room = x - category_right - 10.0;
            let badge = if room >= 98.0 {
                Some(("Desktop-ready", 98.0))
            } else if room >= 56.0 {
                Some(("Desktop", 56.0))
            } else {
                None
            };
            if let Some((label, w)) = badge {
                let b = Rect::from_min_max(pos2(x - w, meta_y - 10.0), pos2(x, meta_y + 10.0));
                ui.painter().rect_filled(b, 10.0, tokens.badge_fill(tokens.teal));
                ui.painter().text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    label,
                    font::label_small(),
                    tokens.ink(tokens.teal),
                );
            }
        }

        // Full-screen button floats over the thumbnail on hover or focus.
        let fs_rect = Rect::from_min_size(pos2(thumb.right() - 44.0, thumb.top() + 10.0), vec2(34.0, 34.0));
        let fs_id = response.id.with("fullscreen");
        let fs_focused = ui.memory(|m| m.has_focus(fs_id));
        let fs_hover = ui.rect_contains_pointer(fs_rect);
        if hovered || fs_focused || fs_hover {
            let fs = ui.interact(fs_rect, fs_id, Sense::click());
            let p = ui.painter();
            p.circle_filled(
                fs_rect.center(),
                17.0,
                Color32::from_black_alpha(if fs.hovered() { 200 } else { 150 }),
            );
            paint::icon(
                p,
                Rect::from_center_size(fs_rect.center(), vec2(16.0, 16.0)),
                Icon::Fullscreen,
                Color32::WHITE,
            );
            widgets::focus_ring(ui, &fs, fs_rect, 17.0, tokens);
            if fs.on_hover_text("Open full screen").clicked() {
                self.open_fullscreen(None, Some(preset.id.clone()));
                return;
            }
        }
        widgets::focus_ring(ui, &response, rect, r, tokens);

        let response = if blocked {
            response.on_hover_text(
                "Not desktop-ready: it has an opaque background and would cover your desktop. \
                 Open it full screen with the button on the card, or edit the instance (the \
                 pencil on the Instances page) and allow opaque visualizations there.",
            )
        } else if preset.description.is_empty() {
            response
        } else {
            response.on_hover_text(&preset.description)
        };
        if response.clicked() && !blocked {
            if self.state.instances().is_empty() {
                self.open_fullscreen(None, Some(preset.id.clone()));
            } else {
                let ack = format!("Now showing {}.", preset.name);
                self.send(
                    Request::SetPreset { instance: self.state.target(), preset: preset.id.clone() },
                    format!("show {}", preset.name),
                    Some(ack),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::preset::Cost;

    fn p(id: &str, name: &str, cat: Category, transparent: bool, tags: &[&str]) -> PresetInfo {
        PresetInfo {
            id: id.into(),
            name: name.into(),
            description: format!("{name} description"),
            author: "t".into(),
            category: cat,
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            transparent,
            cost: Cost::Low,
            params: vec![],
            origin: "builtin".into(),
            palette: None,
            curated: false,
        }
    }

    #[test]
    fn filters_combine() {
        let all = vec![
            p("bars", "Spectrum Bars", Category::Classic, true, &["calm"]),
            p("plasma", "Plasma", Category::Retro, false, &["energetic"]),
            p("aurora", "Aurora Ribbons", Category::Modern, true, &["calm", "particles"]),
        ];
        let names = |v: Vec<&PresetInfo>| v.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        assert_eq!(names(filter(&all, "", None, false)), ["aurora", "plasma", "bars"], "sorted by name");
        assert_eq!(names(filter(&all, "", Some(Category::Retro), false)), ["plasma"]);
        assert_eq!(names(filter(&all, "", None, true)), ["aurora", "bars"]);
        assert_eq!(names(filter(&all, "CALM", None, false)), ["aurora", "bars"]);
        assert_eq!(names(filter(&all, "calm ribbons", None, false)), ["aurora"]);
        assert!(filter(&all, "zzz", None, false).is_empty());
    }
}
