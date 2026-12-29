//! The six pages of the control panel, plus pieces they share.

mod advanced;
mod gallery;
mod instance_form;
mod instances;
mod now;
mod rotation;
mod settings;
mod tune;
mod tune_save;
mod usage;
mod usage_model;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};
use sonolux_core::config::Mode;
use sonolux_core::ipc::InstanceStatus;
use sonolux_core::preset::Category;

pub use gallery::GalleryUi;
pub use instances::InstancesUi;
pub use tune::TuneUi;
pub use usage::UsageUi;

use crate::app::SonoluxApp;
use crate::theme::{font, Tokens};

/// Rate-limits live updates (slider drags) to the daemon.
#[derive(Debug, Default)]
pub struct Throttle {
    last: HashMap<String, Instant>,
}

impl Throttle {
    /// Minimum time between two updates of the same key.
    pub const INTERVAL: Duration = Duration::from_millis(60);

    /// True if `key` may be sent now (and records it).
    pub fn ready(&mut self, key: &str, now: Instant) -> bool {
        match self.last.get(key) {
            Some(t) if now.duration_since(*t) < Self::INTERVAL => false,
            _ => {
                self.last.insert(key.to_owned(), now);
                true
            }
        }
    }
}

/// "Classic", "Retro", "Modern".
pub fn category_label(c: Category) -> &'static str {
    match c {
        Category::Classic => "Classic",
        Category::Retro => "Retro",
        Category::Modern => "Modern",
    }
}

/// Human name of an instance's mode.
pub fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Desktop => "Desktop layer",
        Mode::Window => "Window",
        Mode::Fullscreen => "Full screen",
        Mode::Stream => "Wallpaper stream",
    }
}

/// "all screens", "DP-1", "DP-1 and HDMI-A-1".
pub fn outputs_label(outputs: &[String]) -> String {
    match outputs {
        [] => "no screen yet".to_owned(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        many => format!("{} screens", many.len()),
    }
}

/// One-line state of an instance.
pub fn instance_state(i: &InstanceStatus) -> String {
    if let (Some(problem), true) = (&i.problem, i.outputs.is_empty()) {
        format!("Cannot draw: {problem}")
    } else if i.paused {
        "Paused".to_owned()
    } else if i.idle {
        "Resting until sound returns".to_owned()
    } else if i.fps > 0.0 {
        format!("Playing at {:.0} fps", i.fps)
    } else {
        "Playing".to_owned()
    }
}

impl SonoluxApp {
    /// A dropdown to pick which instance the page controls (hidden with one instance).
    pub(crate) fn instance_picker(&mut self, ui: &mut Ui, tokens: &Tokens, allow_all: bool) {
        let names: Vec<String> = self.state.instances().iter().map(|i| i.name.clone()).collect();
        if names.len() < 2 {
            return;
        }
        let current = match (&self.state.selected, allow_all) {
            (Some(s), _) => s.clone(),
            (None, true) => "All instances".to_owned(),
            (None, false) => self.state.focus().map(|i| i.name.clone()).unwrap_or_default(),
        };
        egui::ComboBox::from_id_salt("instance-picker")
            .height(360.0)
            .selected_text(RichText::new(current).font(font::label()).color(tokens.text))
            .width(180.0)
            .show_ui(ui, |ui| {
                if allow_all {
                    ui.selectable_value(&mut self.state.selected, None, "All instances");
                }
                for name in names {
                    ui.selectable_value(&mut self.state.selected, Some(name.clone()), name);
                }
            })
            .response
            .on_hover_text("Which instance these controls apply to");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_limits_rate_per_key() {
        let mut t = Throttle::default();
        let now = Instant::now();
        assert!(t.ready("a", now));
        assert!(!t.ready("a", now + Duration::from_millis(10)));
        assert!(t.ready("b", now));
        assert!(t.ready("a", now + Throttle::INTERVAL));
    }

    #[test]
    fn outputs_read_naturally() {
        assert_eq!(outputs_label(&[]), "no screen yet");
        assert_eq!(outputs_label(&["DP-1".into()]), "DP-1");
        assert_eq!(outputs_label(&["DP-1".into(), "HDMI-A-1".into()]), "DP-1 and HDMI-A-1");
        assert_eq!(outputs_label(&["a".into(), "b".into(), "c".into()]), "3 screens");
    }
}
