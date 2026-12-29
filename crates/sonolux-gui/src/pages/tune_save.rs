//! Keeping what the Tune page changed: the bar with Save under the page, and
//! the question when someone leaves with changes that are not saved.

use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke, Ui, ViewportCommand};
use sonolux_core::config_edit::ConfigEditor;
use sonolux_core::ipc::{InstanceStatus, PresetInfo, Request};
use sonolux_core::palette::PaletteChoice;
use sonolux_core::preset::{ParamSpec, ParamValue};

use crate::app::{Page, SonoluxApp};
use crate::paint::Icon;
use crate::state::{ToastKind, SYNC_LABEL};
use crate::theme::{font, radius, space, Tokens};
use crate::widgets::{self, Kind};

/// The values and the palette of a visualizer.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// One value per parameter, in the visualization's order.
    params: Vec<(String, ParamValue)>,
    palette: String,
}

/// One visualizer's look as it is on screen, as it was saved, and as it comes.
#[derive(Debug, Clone)]
pub struct Looks {
    instance: String,
    preset: String,
    title: String,
    specs: Vec<ParamSpec>,
    live: Look,
    saved: Look,
    default: Look,
}

impl Looks {
    /// `shown` gives a parameter's value on screen, if it is known. Without
    /// an editor (the file cannot be read) nothing counts as unsaved.
    pub fn new(
        editor: Option<&ConfigEditor>,
        inst: &InstanceStatus,
        preset: &PresetInfo,
        palette: &str,
        shown: impl Fn(&str) -> Option<ParamValue>,
    ) -> Self {
        let specs = preset.params.clone();
        let live = Look {
            params: specs
                .iter()
                .map(|s| {
                    let value = shown(&s.id).and_then(|v| s.coerce(&v).ok());
                    (s.id.clone(), value.unwrap_or_else(|| s.default_value()))
                })
                .collect(),
            palette: same_spelling(palette),
        };
        let palette_or_live =
            |saved: Option<String>| saved.map_or_else(|| live.palette.clone(), |p| same_spelling(&p));
        let saved = Look {
            params: editor.map_or_else(|| live.params.clone(), |e| e.saved_params(&preset.id, &specs)),
            // One that is not in the file has no palette to go back to.
            palette: palette_or_live(editor.and_then(|e| e.saved_palette(&inst.name))),
        };
        let default = Look {
            params: specs.iter().map(|s| (s.id.clone(), s.default_value())).collect(),
            palette: palette_or_live(editor.map(|e| e.edited.render.palette.clone())),
        };
        Self {
            instance: inst.name.clone(),
            preset: preset.id.clone(),
            title: preset.name.clone(),
            specs,
            live,
            saved,
            default,
        }
    }

    /// Something on screen differs from what is saved.
    pub fn unsaved(&self) -> bool {
        self.live != self.saved
    }
}

/// `#FF8800` and `#ff8800` are one palette.
fn same_spelling(palette: &str) -> String {
    palette.parse::<PaletteChoice>().map_or_else(|_| palette.to_owned(), |p| p.to_string())
}

/// Where someone was going when changes were not saved.
#[derive(Debug, Clone, PartialEq)]
pub enum Leave {
    /// Another page.
    To(Page),
    /// Another instance on the Tune page.
    Instance(Option<String>),
    /// Closing the window.
    Close,
}

impl SonoluxApp {
    /// The looks of the visualizer on the Tune page, if there is one.
    pub(crate) fn tune_looks(&self) -> Option<Looks> {
        let inst = self.state.focus().filter(|_| self.state.connected())?;
        let preset = self.state.preset(&inst.preset)?;
        let mine = self.tune.owner.as_ref() == Some(&(inst.name.clone(), inst.preset.clone()));
        Some(Looks::new(self.config.as_ref().ok(), inst, preset, &self.tune_palette(inst), |id| {
            let picked = self.tune.overrides.get(id).filter(|_| mine);
            picked.or_else(|| inst.params.iter().find(|(n, _)| n == id).map(|(_, v)| v)).cloned()
        }))
    }

    /// Save what is on screen. Returns whether that worked.
    fn save_look(&mut self, looks: &Looks) -> bool {
        let Ok(editor) = &mut self.config else { return false };
        let before = editor.edited.clone();
        editor.save_params(&looks.preset, &looks.specs, &looks.live.params);
        editor.set_palette(&looks.instance, &looks.live.palette);
        if !self.save_config(false) {
            // Not in the file, so not saved: keep saying so.
            if let Ok(editor) = &mut self.config {
                editor.edited = before;
            }
            return false;
        }
        self.tune.touched = false;
        self.worker.request(Request::SyncConfig, SYNC_LABEL);
        self.toast(format!("Saved. {} looks like this from now on.", looks.title), ToastKind::Info);
        true
    }

    /// Put `look` on screen.
    fn show_look(&mut self, looks: &Looks, look: &Look) {
        let shown = self.state.focus().is_some_and(|i| i.name == looks.instance && i.preset == looks.preset);
        let params = looks.live.params.iter().zip(&look.params).filter(|_| shown);
        for ((id, now), (_, value)) in params {
            if now != value {
                self.set_param(&looks.instance, id, value.clone(), true);
            }
        }
        if looks.live.palette != look.palette {
            self.tune.own_color = None;
            self.tune.own_color_sent = true;
            self.pick_palette(&looks.instance, look.palette.clone());
        }
    }

    fn discard(&mut self, looks: &Looks) {
        self.show_look(looks, &looks.saved);
        self.tune.touched = false;
    }

    /// Save, Discard changes and Reset to default, always in sight.
    pub(crate) fn save_bar(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let Some(looks) = self.tune_looks() else { return };
        let (unsaved, custom) = (looks.unsaved(), looks.live != looks.default);
        let writable = self.config.is_ok();
        let frame =
            Frame::new().fill(tokens.bg).inner_margin(Margin { left: 0, right: 0, top: 10, bottom: 14 });
        egui::TopBottomPanel::bottom("tune-save").frame(frame).show_separator_line(false).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S;
                let (title, instance) = (&looks.title, &looks.instance);
                let mut button = |kind, icon, text: &str, enabled, tip: String| {
                    widgets::button_enabled(ui, tokens, kind, Some(icon), text, enabled)
                        .on_hover_text(tip)
                        .clicked()
                        && enabled
                };
                let save = button(
                    Kind::Primary,
                    Icon::Check,
                    "Save",
                    unsaved,
                    if writable {
                        format!("Keep these values for {title} wherever it plays, and the palette for {instance}")
                    } else {
                        "The config file has a problem, so nothing can be saved. Settings says what it is".to_owned()
                    },
                );
                let discard = button(
                    Kind::Secondary,
                    Icon::Close,
                    "Discard changes",
                    unsaved,
                    "Back to what you saved last".to_owned(),
                );
                let reset = button(
                    Kind::Quiet,
                    Icon::Reset,
                    "Reset to default",
                    custom,
                    format!("Back to how {title} comes, with the palette from Settings. Save to keep it that way"),
                );
                if save {
                    self.save_look(&looks);
                } else if discard {
                    self.discard(&looks);
                } else if reset {
                    self.show_look(&looks, &looks.default);
                    self.tune.touched = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (text, color) = match (writable, unsaved) {
                        (false, _) => ("Can't save: see Settings", tokens.warn),
                        (true, true) => ("Not saved yet", tokens.warn),
                        (true, false) => ("Saved", tokens.text_dim),
                    };
                    ui.label(RichText::new(text).font(font::label_small()).color(color));
                });
            });
        });
    }

    /// Someone goes from the Tune page (`before`: the page and the instance
    /// at the start of this frame) and left changes there: stay, and ask.
    pub(crate) fn guard_tune(&mut self, before: &(Page, Option<String>)) {
        let now = (self.page, self.state.selected.clone());
        if before.0 != Page::Tune || now == *before {
            return;
        }
        (self.page, self.state.selected) = before.clone();
        if self.tune.leaving.is_some() {
            return;
        }
        if let Some(looks) = self.unsaved_tune() {
            let to = if now.0 == Page::Tune { Leave::Instance(now.1) } else { Leave::To(now.0) };
            self.tune.leaving = Some((to, looks));
        } else {
            (self.page, self.state.selected) = now;
        }
    }

    /// The window is asked to close: the same.
    pub(crate) fn guard_close(&mut self, ctx: &egui::Context) {
        let asked = ctx.input(|i| i.viewport().close_requested());
        if !asked || self.page != Page::Tune || self.tune.closing {
            return;
        }
        let open = self.tune.leaving.take().map(|(_, looks)| looks);
        if let Some(looks) = open.or_else(|| self.unsaved_tune()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.tune.leaving = Some((Leave::Close, looks));
        }
    }

    /// Changes made on this page are not saved. (Changes made elsewhere,
    /// with `sonolux param` say, are nobody's surprise.)
    fn unsaved_tune(&self) -> Option<Looks> {
        self.tune_looks().filter(|l| self.tune.touched && l.unsaved())
    }

    /// "Save your changes?"
    pub(crate) fn leave_dialog(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        let Some((leave, looks)) = self.tune.leaving.clone() else { return };
        let modal = egui::Modal::new(egui::Id::new("tune-leave"))
            .frame(
                Frame::new()
                    .fill(tokens.surface)
                    .stroke(Stroke::new(1.0_f32, tokens.line))
                    .corner_radius(CornerRadius::same(radius::HERO))
                    .inner_margin(Margin::same(24)),
            )
            .backdrop_color(egui::Color32::from_black_alpha(if tokens.dark { 150 } else { 80 }));
        let mut answer = None;
        let response = modal.show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new("Save your changes?").font(font::heading()).color(tokens.text));
            ui.add_space(space::S);
            let text = format!(
                "You changed how {} looks on {}. If you don't save, it goes back to how it was.",
                looks.title, looks.instance
            );
            ui.label(RichText::new(text).font(font::body()).color(tokens.text_dim));
            ui.add_space(space::L);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S;
                let save = widgets::button(ui, tokens, Kind::Primary, Some(Icon::Check), "Save");
                if ui.memory(|m| m.focused().is_none()) {
                    save.request_focus();
                }
                if save.clicked() {
                    answer = Some(true);
                }
                if widgets::button(ui, tokens, Kind::Secondary, None, "Discard").clicked() {
                    answer = Some(false);
                }
                if widgets::button(ui, tokens, Kind::Quiet, None, "Cancel").clicked() {
                    self.tune.leaving = None;
                }
            });
        });
        if response.should_close() {
            self.tune.leaving = None;
        }
        let Some(save) = answer else { return };
        self.tune.leaving = None;
        if save {
            if !self.save_look(&looks) {
                return; // The reason is on screen; the changes still are, too.
            }
        } else {
            self.discard(&looks);
        }
        self.go(ctx, leave);
    }

    fn go(&mut self, ctx: &egui::Context, to: Leave) {
        match to {
            Leave::To(page) => self.page = page,
            Leave::Instance(name) => self.state.selected = name,
            Leave::Close => {
                self.tune.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use sonolux_core::config::Mode;
    use sonolux_core::preset::PresetLibrary;

    use super::*;

    fn bars() -> PresetInfo {
        let library = PresetLibrary::builtin();
        PresetInfo::list(&library).into_iter().find(|p| p.id == "bars").unwrap()
    }

    fn shown(name: &str, params: Vec<(String, ParamValue)>) -> InstanceStatus {
        InstanceStatus {
            name: name.into(),
            mode: Mode::Desktop,
            outputs: vec![],
            preset: "bars".into(),
            params,
            palette: "preset".into(),
            paused: false,
            idle: false,
            fps: 0.0,
            opacity: 1.0,
            allow_opaque_presets: false,
            anchor: None,
            problem: None,
            layer: None,
            background: None,
            background_error: None,
            kept: false,
            config: None,
        }
    }

    #[test]
    fn unsaved_means_different_from_the_file() {
        let path = std::env::temp_dir().join(format!("sonolux-looks-{}.toml", std::process::id()));
        std::fs::write(&path, "[presets.bars]\nbars = 96\n").unwrap();
        let editor = ConfigEditor::load(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let preset = bars();
        let looks = |name: &str, bars: ParamValue, palette: &str| {
            Looks::new(Some(&editor), &shown(name, vec![]), &preset, palette, |id| {
                (id == "bars").then(|| bars.clone())
            })
        };
        let same = looks("desktop", ParamValue::Int(96), "preset");
        assert!(!same.unsaved());
        assert_ne!(same.live, same.default, "saved, but not how it comes");
        // A slider gives a float, the file an integer: still the same.
        assert!(!looks("desktop", ParamValue::Float(96.0), "preset").unsaved());
        assert!(looks("desktop", ParamValue::Int(128), "preset").unsaved());
        assert!(looks("desktop", ParamValue::Int(96), "ocean").unsaved());
        // The palette of one that is not in the file cannot be saved.
        assert!(!looks("window", ParamValue::Int(96), "ocean").unsaved());
        assert!(looks("window", ParamValue::Int(128), "ocean").unsaved());
        // A file that cannot be read: nothing to save, but still resettable.
        let looks =
            Looks::new(None, &shown("desktop", vec![]), &preset, "ocean", |_| Some(ParamValue::Int(1)));
        assert!(!looks.unsaved() && looks.live != looks.default);
        assert_eq!(looks.default.palette, "ocean", "the one for all is not known");
        assert_eq!(same_spelling("#FF8800"), same_spelling("#ff8800"));
    }
}
