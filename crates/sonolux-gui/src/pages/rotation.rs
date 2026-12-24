//! The Playlist card of Settings: how visualizations take turns, and which
//! ones (`playlist.presets`, `playlist.exclude`).

use eframe::egui::{RichText, Ui};
use sonolux_core::config::PlaylistConfig;
use sonolux_core::ipc::PresetInfo;
use sonolux_core::preset::ALL_PRESETS;

use super::settings::format_duration;
use crate::theme::{font, space, Tokens};
use crate::widgets;

/// Where the playlist takes its visualizations from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    /// The built-in selection for each kind of instance (`presets = []`).
    Selection,
    /// Every visualization (`presets = ["all"]`).
    Every,
    /// The ones the user picked.
    Picked,
}

impl Rotation {
    /// What the config says.
    pub fn of(p: &PlaylistConfig) -> Self {
        if p.presets.is_empty() {
            Self::Selection
        } else if p.presets.iter().any(|id| id == ALL_PRESETS) {
            Self::Every
        } else {
            Self::Picked
        }
    }

    /// Switch the config to this source. A list of one's own starts with
    /// `first`, because an empty one means the built-in selection.
    pub fn set(self, p: &mut PlaylistConfig, first: Option<&str>) {
        match self {
            Self::Selection => p.presets.clear(),
            Self::Every => p.presets = vec![ALL_PRESETS.to_owned()],
            Self::Picked => {
                if let Some(id) = first {
                    p.exclude.retain(|x| x != id);
                    p.presets = vec![id.to_owned()];
                }
            }
        }
    }

    /// The visualizations to offer: the ones that can take a turn.
    pub fn offered(self, presets: &[PresetInfo]) -> Vec<&PresetInfo> {
        // An older Sonolux does not say which ones are in its selection.
        let known = presets.iter().any(|i| i.curated);
        let mut out: Vec<&PresetInfo> =
            presets.iter().filter(|i| self != Self::Selection || i.curated || !known).collect();
        out.sort_by_key(|i| i.name.to_lowercase());
        out
    }
}

/// Does `id` take its turn?
pub fn takes_turn(p: &PlaylistConfig, id: &str) -> bool {
    !p.exclude.iter().any(|x| x == id)
        && (Rotation::of(p) != Rotation::Picked || p.presets.iter().any(|x| x == id))
}

/// Put `id` into the rotation or take it out.
pub fn set_turn(p: &mut PlaylistConfig, id: &str, on: bool) {
    let picked = Rotation::of(p) == Rotation::Picked;
    if on {
        p.exclude.retain(|x| x != id);
        if picked && !p.presets.iter().any(|x| x == id) {
            p.presets.push(id.to_owned());
        }
    } else if picked {
        p.presets.retain(|x| x != id);
    } else if !p.exclude.iter().any(|x| x == id) {
        p.exclude.push(id.to_owned());
    }
}

/// The card. `presets`: what the daemon has (empty while it is not running);
/// `showing`: the visualization on screen, the first of a new list.
pub fn playlist_card(
    ui: &mut Ui,
    tokens: &Tokens,
    p: &mut PlaylistConfig,
    presets: &[PresetInfo],
    showing: Option<&str>,
) -> bool {
    let mut changed = false;
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section(ui, tokens, "Playlist", "How visualizations take turns.");
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Change preset every",
            "Never keeps the current one until you switch. To leave one visualizer on its visualization, use Keep (the pin) on Now playing.",
            |ui| {
                widgets::slider_row(ui, tokens, &mut p.duration_secs, 0.0..=600.0, 5.0, format_duration)
                    .changed()
            },
        );
        changed |= widgets::setting_row(ui, tokens, "Shuffle", "Random order instead of the list order.", |ui| {
            widgets::toggle(ui, tokens, &mut p.shuffle).changed()
        });
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Change on the beat",
            "Wait a moment for a beat before switching.",
            |ui| widgets::toggle(ui, tokens, &mut p.switch_on_beat).changed(),
        );

        let mut source = Rotation::of(p);
        let picked = widgets::setting_row(
            ui,
            tokens,
            "Take turns with",
            "A selection that suits each place, every visualization, or only the ones you pick.",
            |ui| {
                // Right to left: the first option ends up on the right.
                widgets::segmented(
                    ui,
                    tokens,
                    &[
                        (Rotation::Picked, "My own"),
                        (Rotation::Every, "Every one"),
                        (Rotation::Selection, "Selection"),
                    ],
                    &mut source,
                )
            },
        );
        if picked {
            let first = showing.filter(|s| !s.is_empty()).or_else(|| presets.first().map(|i| i.id.as_str()));
            source.set(p, first);
            changed = true;
        }
        changed |= turns(ui, tokens, p, presets);
    });
    ui.add_space(space::L);
    changed
}

/// One chip per visualization: lit when it takes its turn.
fn turns(ui: &mut Ui, tokens: &Tokens, p: &mut PlaylistConfig, presets: &[PresetInfo]) -> bool {
    let note = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).font(font::caption()).color(tokens.text_dim));
    };
    if presets.is_empty() {
        note(ui, "Start Sonolux to choose the visualizations here.");
        return false;
    }
    let source = Rotation::of(p);
    note(
        ui,
        match source {
            Rotation::Picked => "Click a visualization to add it or take it out. Desktop layers skip the ones that are not desktop-ready.",
            _ => "Click a visualization to leave it out, or to bring it back. Desktop layers skip the ones that are not desktop-ready.",
        },
    );
    ui.add_space(space::S);
    let offered = source.offered(presets);
    let on = offered.iter().filter(|i| takes_turn(p, &i.id)).count();
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = eframe::egui::vec2(space::S, space::S);
        for info in offered {
            let lit = takes_turn(p, &info.id);
            let r = widgets::chip(ui, tokens, &info.name, lit);
            // The last one stays: a playlist needs something to play.
            let last = lit && on <= 1;
            let r = r.on_hover_text(if last { "At least one has to stay" } else { &info.description });
            if r.clicked() && !last {
                set_turn(p, &info.id, !lit);
                changed = true;
            }
        }
    });
    ui.add_space(space::S);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist(presets: &[&str], exclude: &[&str]) -> PlaylistConfig {
        let own = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect();
        PlaylistConfig { presets: own(presets), exclude: own(exclude), ..PlaylistConfig::default() }
    }

    #[test]
    fn the_source_follows_the_config_and_back() {
        let mut p = playlist(&[], &["b"]);
        assert_eq!(Rotation::of(&p), Rotation::Selection);
        Rotation::Every.set(&mut p, None);
        assert_eq!((Rotation::of(&p), p.presets.as_slice()), (Rotation::Every, &["all".to_owned()][..]));
        Rotation::Picked.set(&mut p, Some("b"));
        assert_eq!((p.presets.as_slice(), p.exclude.len()), (&["b".to_owned()][..], 0), "starts with it");
        Rotation::Selection.set(&mut p, Some("b"));
        assert!(p.presets.is_empty());
        // Nothing to start a list with: the config stays as it is.
        Rotation::Picked.set(&mut p, None);
        assert_eq!(Rotation::of(&p), Rotation::Selection);
    }

    #[test]
    fn leaving_out_and_bringing_back() {
        let mut p = playlist(&[], &[]);
        assert!(takes_turn(&p, "a"));
        set_turn(&mut p, "a", false);
        set_turn(&mut p, "a", false);
        assert_eq!((takes_turn(&p, "a"), p.exclude.as_slice()), (false, &["a".to_owned()][..]));
        set_turn(&mut p, "a", true);
        assert_eq!(p, playlist(&[], &[]));

        let mut p = playlist(&["a"], &["b"]);
        assert!(!takes_turn(&p, "b") && !takes_turn(&p, "c"));
        set_turn(&mut p, "b", true);
        assert_eq!(p, playlist(&["a", "b"], &[]));
        set_turn(&mut p, "a", false);
        assert_eq!(p, playlist(&["b"], &[]));
    }

    #[test]
    fn the_selection_offers_what_is_in_it() {
        let library = sonolux_core::preset::PresetLibrary::load(&[]);
        let infos = PresetInfo::list(&library);
        let selection = Rotation::Selection.offered(&infos);
        assert!(!selection.is_empty() && selection.iter().all(|i| i.curated));
        assert_eq!(Rotation::Every.offered(&infos).len(), infos.len());
        let old: Vec<PresetInfo> =
            infos.iter().cloned().map(|i| PresetInfo { curated: false, ..i }).collect();
        assert_eq!(Rotation::Selection.offered(&old).len(), old.len(), "an older Sonolux: all of them");
    }
}
