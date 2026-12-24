//! Sonolux widgets: navigation items, buttons, chips, switches, sliders.
//!
//! All of them are focusable with Tab, activate with Enter/Space (egui's
//! `clicked()` covers keyboard activation) and draw a visible focus ring.

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Key, Layout, Margin, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, WidgetType,
};

use crate::paint::{self, Icon};
use crate::theme::{fade, font, lerp_color, radius, space, Tokens};

/// Draw a focus ring around `rect` if `response` has keyboard focus.
pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect, corner: f32, tokens: &Tokens) {
    if response.has_focus() {
        // A plain high-contrast double ring (text colour on a background
        // gap), so keyboard focus never looks like the colourful "Playing"
        // outline.
        let painter = ui.painter();
        painter.rect_stroke(
            rect.expand(2.0),
            corner + 2.0,
            Stroke::new(2.0_f32, tokens.bg),
            StrokeKind::Outside,
        );
        painter.rect_stroke(
            rect.expand(4.0),
            corner + 4.0,
            Stroke::new(2.0_f32, tokens.text),
            StrokeKind::Outside,
        );
    }
}

fn text_size(ui: &Ui, text: &str, font: egui::FontId) -> Vec2 {
    ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, Color32::WHITE).size())
}

/// An entry in the navigation rail.
pub fn nav_item(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    label: &str,
    selected: bool,
    compact: bool,
) -> Response {
    let size = vec2(ui.available_width(), 40.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, label));
    let painter = ui.painter();
    let hovered = response.hovered();
    if selected {
        let fill = if tokens.dark { tokens.raised } else { tokens.surface };
        painter.rect_filled(rect, radius::CONTROL + 2, fill);
        let bar = Rect::from_center_size(pos2(rect.left() + 1.5, rect.center().y), vec2(3.0, 18.0));
        paint::fill_rounded(painter, bar, 1.5, |p| tokens.aurora((p.y - bar.top()) / bar.height()));
    } else if hovered {
        painter.rect_filled(rect, radius::CONTROL + 2, fade(tokens.raised, 0.55));
    }
    let fg = if selected || hovered { tokens.text } else { tokens.text_dim };
    let icon_rect = if compact {
        Rect::from_center_size(rect.center(), vec2(20.0, 20.0))
    } else {
        Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(20.0, 20.0))
    };
    paint::icon(painter, icon_rect, icon, if selected { tokens.text } else { fg });
    if !compact {
        painter.text(
            pos2(rect.left() + 48.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            if selected { font::label() } else { font::body() },
            fg,
        );
    }
    focus_ring(ui, &response, rect, f32::from(radius::CONTROL + 2), tokens);
    if compact {
        response.on_hover_text(label)
    } else {
        response
    }
}

/// Button flavours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The one main action: aurora gradient.
    Primary,
    /// Everything else.
    Secondary,
    /// Text-only, for low-emphasis actions.
    Quiet,
}

/// A pill button with an optional icon.
pub fn button(ui: &mut Ui, tokens: &Tokens, kind: Kind, icon: Option<Icon>, text: &str) -> Response {
    button_enabled(ui, tokens, kind, icon, text, true)
}

/// A pill button that can be disabled.
pub fn button_enabled(
    ui: &mut Ui,
    tokens: &Tokens,
    kind: Kind,
    icon: Option<Icon>,
    text: &str,
    enabled: bool,
) -> Response {
    let label_size = text_size(ui, text, font::label());
    let icon_w = if icon.is_some() { 18.0 + space::S } else { 0.0 };
    let pad = if kind == Kind::Quiet { 10.0 } else { 18.0 };
    let size = vec2(label_size.x + icon_w + pad * 2.0, 36.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, text));
    let painter = ui.painter();
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let r = rect.height() / 2.0;
    let fg = match kind {
        Kind::Primary => tokens.on_accent,
        Kind::Secondary => tokens.text,
        Kind::Quiet => {
            if hovered {
                tokens.text
            } else {
                tokens.text_dim
            }
        }
    };
    match kind {
        Kind::Primary => {
            if hovered {
                paint::soft_rect(painter, rect, r as u8, 16, 0, fade(tokens.violet, 0.45));
            }
            paint::aurora_button(painter, tokens, rect, r, if enabled { 1.0 } else { 0.4 });
            if pressed {
                painter.rect_filled(rect, r, Color32::from_black_alpha(40));
            }
        }
        Kind::Secondary => {
            let fill = if hovered { lerp_color(tokens.raised, tokens.text, 0.08) } else { tokens.raised };
            painter.rect_filled(rect, r, fill);
        }
        Kind::Quiet => {
            if hovered {
                painter.rect_filled(rect, r, fade(tokens.raised, 0.7));
            }
        }
    }
    let fg = if enabled { fg } else { fade(fg, 0.45) };
    let mut x = rect.left() + pad;
    if let Some(icon) = icon {
        paint::icon(painter, Rect::from_min_size(pos2(x, rect.center().y - 9.0), vec2(18.0, 18.0)), icon, fg);
        x += icon_w;
    }
    painter.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, text, font::label(), fg);
    focus_ring(ui, &response, rect, r, tokens);
    response
}

/// A round icon-only button with a tooltip.
pub fn icon_button(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: Icon,
    tooltip: &str,
    diameter: f32,
    primary: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tooltip));
    let painter = ui.painter();
    let hovered = response.hovered();
    let r = diameter / 2.0;
    if primary {
        if hovered {
            paint::radial_glow(painter, rect.center(), r * 1.6, fade(tokens.violet, 0.5));
        }
        paint::aurora_button(painter, tokens, rect, r, 1.0);
    } else {
        let fill = if hovered { lerp_color(tokens.raised, tokens.text, 0.08) } else { tokens.raised };
        painter.circle_filled(rect.center(), r, fill);
    }
    let fg = if primary { tokens.on_accent } else { tokens.text };
    let icon_size = (diameter * 0.46).round();
    paint::icon(painter, Rect::from_center_size(rect.center(), Vec2::splat(icon_size)), icon, fg);
    focus_ring(ui, &response, rect, r, tokens);
    response.on_hover_text(tooltip)
}

/// A small, flat icon button (for rows and overlays).
pub fn small_icon_button(ui: &mut Ui, tokens: &Tokens, icon: Icon, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tooltip));
    let hovered = response.hovered();
    if hovered {
        ui.painter().rect_filled(rect, radius::CONTROL, tokens.raised);
    }
    let fg = if hovered { tokens.text } else { tokens.text_dim };
    paint::icon(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(18.0)), icon, fg);
    focus_ring(ui, &response, rect, f32::from(radius::CONTROL), tokens);
    response.on_hover_text(tooltip)
}

/// A filter chip.
pub fn chip(ui: &mut Ui, tokens: &Tokens, text: &str, selected: bool) -> Response {
    let label = text_size(ui, text, font::label_small());
    let size = vec2(label.x + 28.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, text));
    let painter = ui.painter();
    let r = rect.height() / 2.0;
    let hovered = response.hovered();
    let (fill, fg) = if selected {
        (fade(tokens.violet, if tokens.dark { 0.28 } else { 0.14 }), tokens.text)
    } else if hovered {
        (tokens.raised, tokens.text)
    } else {
        (Color32::TRANSPARENT, tokens.text_dim)
    };
    painter.rect_filled(rect, r, fill);
    let stroke = if selected {
        Stroke::new(1.0_f32, fade(tokens.violet, 0.8))
    } else {
        Stroke::new(1.0_f32, tokens.line)
    };
    painter.rect_stroke(rect, r, stroke, StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font::label_small(), fg);
    focus_ring(ui, &response, rect, r, tokens);
    response
}

/// A small non-interactive label pill in an accent (or text) colour.
pub fn badge(ui: &mut Ui, text: &str, color: Color32, tokens: &Tokens) -> Response {
    let label = text_size(ui, text, font::label_small());
    let (rect, response) = ui.allocate_exact_size(vec2(label.x + 16.0, 22.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, rect.height() / 2.0, tokens.badge_fill(color));
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font::label_small(), tokens.ink(color));
    response
}

/// Three dots showing GPU cost.
pub fn cost_dots(ui: &mut Ui, tokens: &Tokens, cost: sonolux_core::preset::Cost) -> Response {
    use sonolux_core::preset::Cost;
    let (filled, label) = match cost {
        Cost::Low => (1, "GPU cost: low. Light on the GPU"),
        Cost::Medium => (2, "GPU cost: medium. Moderate GPU use"),
        Cost::High => (3, "GPU cost: high. Consider a lower render scale"),
    };
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 22.0), Sense::hover());
    for i in 0..3 {
        let c = pos2(rect.left() + 4.0 + i as f32 * 9.0, rect.center().y);
        if i < filled {
            ui.painter().circle_filled(c, 3.0, tokens.aurora(i as f32 / 2.0));
        } else {
            ui.painter().circle_stroke(c, 2.6, Stroke::new(1.2_f32, tokens.text_faint));
        }
    }
    response.on_hover_text(label)
}

/// An on/off switch.
pub fn toggle(ui: &mut Ui, tokens: &Tokens, on: &mut bool) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *on, ""));
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let painter = ui.painter();
    let r = rect.height() / 2.0;
    painter.rect_filled(rect, r, tokens.raised);
    if t > 0.0 {
        paint::aurora_rect(painter, tokens, rect, r, t);
    }
    painter.rect_stroke(rect, r, Stroke::new(1.0_f32, fade(tokens.line, 1.0 - t)), StrokeKind::Inside);
    let x = egui::lerp(rect.left() + r..=rect.right() - r, t);
    let knob = pos2(x, rect.center().y);
    painter.circle_filled(knob + vec2(0.0, 1.0), r - 3.0, Color32::from_black_alpha(50));
    painter.circle_filled(
        knob,
        r - 3.5,
        if tokens.dark || t > 0.5 { Color32::WHITE } else { tokens.text_dim },
    );
    focus_ring(ui, &response, rect, r, tokens);
    response
}

/// A slider with an aurora fill. Arrow keys adjust it when focused.
pub fn slider(
    ui: &mut Ui,
    tokens: &Tokens,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    width: f32,
) -> Response {
    let (lo, hi) = (*range.start(), *range.end());
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::slider(true, f64::from(*value), ""));
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 6.0));
    let snap = |v: f32| {
        let v = if step > 0.0 { lo + ((v - lo) / step).round() * step } else { v };
        v.clamp(lo, hi)
    };
    let before = *value;
    if let Some(pos) = response.interact_pointer_pos() {
        let t = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *value = snap(lo + t * (hi - lo));
    }
    if response.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter { horizontal_arrows: true, vertical_arrows: false, ..Default::default() },
            );
        });
        let nudge = if step > 0.0 { step } else { (hi - lo) / 100.0 };
        let (left, right) = ui.input(|i| {
            (
                i.num_presses(Key::ArrowLeft) + i.num_presses(Key::ArrowDown),
                i.num_presses(Key::ArrowRight) + i.num_presses(Key::ArrowUp),
            )
        });
        let delta = (right as f32 - left as f32) * nudge;
        if delta != 0.0 {
            *value = snap(*value + delta);
        }
    }
    if *value != before {
        response.mark_changed();
    }
    let t = if hi > lo { ((*value - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.0 };
    let painter = ui.painter();
    painter.rect_filled(track, 3.0, tokens.raised);
    let fill = Rect::from_min_max(track.left_top(), pos2(track.left() + track.width() * t, track.bottom()));
    if fill.width() > 1.0 {
        paint::fill_rounded(painter, fill, 3.0, paint::aurora_at(tokens, track, 1.0));
    }
    let knob = pos2(fill.right(), track.center().y);
    let active = response.hovered() || response.dragged() || response.has_focus();
    painter.circle_filled(knob + vec2(0.0, 1.0), 9.0, Color32::from_black_alpha(60));
    painter.circle_filled(knob, if active { 9.0 } else { 8.0 }, Color32::WHITE);
    painter.circle_filled(knob, 3.0, tokens.aurora(t));
    if response.has_focus() {
        painter.circle_stroke(knob, 12.0, Stroke::new(2.0_f32, tokens.violet));
    }
    response
}

/// A slider with its value printed to the right.
pub fn slider_row(
    ui: &mut Ui,
    tokens: &Tokens,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f32,
    format: impl Fn(f32) -> String,
) -> Response {
    let text = format(*value);
    let value_w = 56.0;
    let width = (ui.available_width() - value_w - space::S).max(80.0);
    let mut response = None;
    // An explicit left-to-right row (not `horizontal`, which inherits a
    // right-to-left parent) so the value always sits right of the slider.
    let row = vec2(ui.available_width(), 28.0);
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        response = Some(slider(ui, tokens, value, range, step, width));
        ui.add_sized(
            vec2(value_w, 28.0),
            egui::Label::new(RichText::new(text).font(font::label_small()).color(tokens.text_dim)),
        );
    });
    response.unwrap_or_else(|| ui.label(""))
}

/// A card container.
pub fn card(tokens: &Tokens) -> Frame {
    Frame::new()
        .fill(tokens.surface)
        .stroke(Stroke::new(1.0_f32, tokens.line))
        .corner_radius(CornerRadius::same(radius::CARD))
        .inner_margin(Margin::same(space::L as i8 + 4))
}

/// A titled group inside a page.
pub fn section(ui: &mut Ui, tokens: &Tokens, title: &str, help: &str) {
    ui.label(RichText::new(title).font(font::title()).color(tokens.text));
    if !help.is_empty() {
        ui.label(RichText::new(help).font(font::caption()).color(tokens.text_dim));
    }
    ui.add_space(space::XS);
}

/// One setting: label and help on the left, the control on the right.
pub fn setting_row<R>(
    ui: &mut Ui,
    tokens: &Tokens,
    label: &str,
    help: &str,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let control_w = (ui.available_width() * 0.46).clamp(170.0, 320.0);
    let inner = ui.horizontal(|ui| {
        let text_w = (ui.available_width() - control_w - space::L).max(100.0);
        let text = ui.allocate_ui_with_layout(vec2(text_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(text_w);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(label).font(font::label()).color(tokens.text));
            if !help.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(help).font(font::caption()).color(tokens.text_dim)).wrap(),
                );
            }
        });
        // Give the control the text block's height so it centres against both lines.
        let h = text.response.rect.height().max(32.0);
        let w = ui.available_width();
        let top = text.response.rect.top();
        let area = Rect::from_min_size(pos2(ui.cursor().left(), top), vec2(w, h));
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
        let inner = control(&mut child);
        // Tall controls (e.g. the anchor picker) grow the row instead of overlapping the next one.
        ui.advance_cursor_after_rect(area.union(child.min_rect()));
        inner
    });
    ui.add_space(space::S);
    inner.inner
}

/// A row of segment buttons; returns true when the value changed.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    tokens: &Tokens,
    options: &[(T, &str)],
    value: &mut T,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(tokens.raised)
        .corner_radius(CornerRadius::same(radius::PILL))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                for (option, label) in options {
                    let selected = *value == *option;
                    let size = text_size(ui, label, font::label_small()) + vec2(24.0, 0.0);
                    let (rect, response) = ui.allocate_exact_size(vec2(size.x, 26.0), Sense::click());
                    response.widget_info(|| {
                        WidgetInfo::selected(WidgetType::RadioButton, true, selected, *label)
                    });
                    let r = rect.height() / 2.0;
                    if selected {
                        ui.painter().rect_filled(rect, r, tokens.surface);
                        ui.painter().rect_stroke(
                            rect,
                            r,
                            Stroke::new(1.0_f32, tokens.line),
                            StrokeKind::Inside,
                        );
                    }
                    let fg = if selected || response.hovered() { tokens.text } else { tokens.text_dim };
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, *label, font::label_small(), fg);
                    focus_ring(ui, &response, rect, r, tokens);
                    if response.clicked() && !selected {
                        *value = *option;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// A horizontal gradient bar through `colors`.
pub fn swatch_bar(ui: &Ui, rect: Rect, colors: &[Color32], corner: f32) {
    if colors.is_empty() {
        return;
    }
    let colors = colors.to_vec();
    paint::fill_rounded(ui.painter(), rect, corner, move |p| {
        let t = ((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0) * (colors.len() - 1) as f32;
        let i = (t.floor() as usize).min(colors.len().saturating_sub(2));
        if colors.len() == 1 {
            colors[0]
        } else {
            lerp_color(colors[i], colors[i + 1], t - i as f32)
        }
    });
}

/// Parse `#rrggbb` into a colour.
pub fn hex_color(hex: &str) -> Option<Color32> {
    sonolux_core::palette::Rgb::from_hex(hex).map(|c| {
        let [r, g, b] = c.to_srgb8();
        Color32::from_rgb(r, g, b)
    })
}

/// The colour "your own colour" starts with.
pub const OWN_COLOR: &str = "#8b5cf6";

/// A colour as `#rrggbb` text and a button that opens the colour picker.
/// True when it changed.
pub fn color_field(ui: &mut Ui, tokens: &Tokens, hex: &mut String) -> bool {
    let mut rgb = hex_color(hex).map_or([255, 255, 255], |c| [c.r(), c.g(), c.b()]);
    ui.label(RichText::new(hex.as_str()).font(font::label_small()).color(tokens.text_dim));
    let changed = ui.color_edit_button_srgb(&mut rgb).on_hover_text("Pick a colour").changed();
    if changed {
        *hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
    }
    changed
}

/// A labelled text input with a hint.
pub fn text_input(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(width)
            .margin(Margin::symmetric(10, 7))
            .font(font::body()),
    )
}

/// Paint a thumbnail into `rect`, cropped to cover it, with rounded corners.
pub fn thumbnail(
    painter: &egui::Painter,
    rect: Rect,
    texture: Option<&egui::TextureHandle>,
    corner: CornerRadius,
    tokens: &Tokens,
) {
    let Some(texture) = texture else {
        painter.rect_filled(rect, corner, tokens.raised);
        return;
    };
    let [tw, th] = texture.size();
    let (tw, th) = (tw.max(1) as f32, th.max(1) as f32);
    let target = rect.width() / rect.height().max(1.0);
    let source = tw / th;
    // Centre-crop so any image aspect fills the slot without stretching.
    let uv = if source > target {
        let w = target / source;
        Rect::from_min_max(pos2(0.5 - w / 2.0, 0.0), pos2(0.5 + w / 2.0, 1.0))
    } else {
        let h = source / target;
        Rect::from_min_max(pos2(0.0, 0.5 - h / 2.0), pos2(1.0, 0.5 + h / 2.0))
    };
    let shape = egui::epaint::RectShape::filled(rect, corner, Color32::WHITE).with_texture(texture.id(), uv);
    painter.add(shape);
}
