//! Settings: edits `config.toml` (keeping everything else in it) and asks the
//! daemon to apply the result. Works while the daemon is stopped, too.

use std::time::Duration;

use eframe::egui::{self, Align, Layout, RichText, Ui};
use sonolux_core::config::{AudioBackendKind, Config, GpuMode, HiDpi};
use sonolux_core::ipc::GraphicsStatus;

use crate::app::{page_header, SonoluxApp, SHORTCUTS};
use crate::paint::Icon;
use crate::system::{self, Task};
use crate::theme::{font, space, Appearance, Tokens};
use crate::widgets::{self, Kind};

fn backend_label(b: AudioBackendKind) -> &'static str {
    match b {
        AudioBackendKind::Auto => "Automatic",
        AudioBackendKind::Pulse => "PulseAudio",
        AudioBackendKind::Pipewire => "PipeWire",
        AudioBackendKind::Fifo => "Named pipe (MPD)",
        AudioBackendKind::File => "Audio file",
        AudioBackendKind::Synthetic => "Test signal",
    }
}

/// "Never", "45 s", "2 min", "1 min 30 s".
pub fn format_duration(secs: f32) -> String {
    let s = secs.round() as u32;
    match s {
        0 => "Never".to_owned(),
        1..=59 => format!("{s} s"),
        _ if s.is_multiple_of(60) => format!("{} min", s / 60),
        _ => format!("{} min {} s", s / 60, s % 60),
    }
}

impl SonoluxApp {
    pub(crate) fn page_settings(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let status = match (&self.config, self.config_dirty_at, self.config_saved_at) {
            (Err(_), _, _) => String::new(),
            (Ok(_), Some(_), _) => "Saving\u{2026}".to_owned(),
            (Ok(_), None, Some(t)) if t.elapsed() < Duration::from_secs(3) => {
                ui.ctx().request_repaint_after(Duration::from_secs(3).saturating_sub(t.elapsed()));
                "Saved".to_owned()
            }
            (Ok(e), _, _) => format!("Saved in {}", tilde(e.path())),
        };
        let path = self.config.as_ref().map(|e| e.path().to_owned()).ok();
        page_header(ui, tokens, "Settings", &status, |ui| {
            if let Some(path) = &path {
                if widgets::button(ui, tokens, Kind::Quiet, Some(Icon::External), "Open config file")
                    .on_hover_text(tilde(path))
                    .clicked()
                {
                    system::open_path(path);
                }
            }
        });

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(760.0));
            if let Err(e) = &self.config {
                let e = e.clone();
                widgets::card(tokens).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("The config file has a problem")
                            .font(font::title())
                            .color(tokens.ink(tokens.bad)),
                    );
                    ui.label(
                        RichText::new(format!("Fix it to change settings here. Nothing was changed. {e}"))
                            .font(font::body())
                            .color(tokens.text_dim),
                    );
                    ui.add_space(space::S);
                    if widgets::button(ui, tokens, Kind::Secondary, Some(Icon::Reset), "Check again")
                        .clicked()
                    {
                        self.config = sonolux_core::config_edit::ConfigEditor::load(
                            &sonolux_core::paths::config_file(),
                        )
                        .map_err(|e| e.to_string());
                    }
                });
                ui.add_space(space::L);
            }
            self.startup_card(ui, tokens);
            if self.config.is_ok() {
                let mut changed = false;
                let graphics = self.state.graphics().cloned();
                if let Ok(editor) = &mut self.config {
                    let cfg = &mut editor.edited;
                    changed |= audio_card(ui, tokens, cfg);
                    changed |= analysis_card(ui, tokens, cfg);
                    changed |= performance_card(ui, tokens, cfg, graphics.as_ref());
                }
                changed |= self.look_settings(ui, tokens);
                if let Ok(editor) = &mut self.config {
                    changed |= playlist_card(ui, tokens, &mut editor.edited);
                }
                if changed {
                    self.config_changed();
                }
            }
            self.appearance_card(ui, tokens);
            ui.add_space(space::XL);
        });
    }

    fn startup_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section(ui, tokens, "Startup", "");
            let mut on = self.autostart;
            let help = if on {
                // `sonolux service disable` also stops the running daemon.
                "Sonolux starts in the background when you log in. Turning this off also stops it now."
            } else {
                "Start Sonolux in the background when you log in."
            };
            let changed = widgets::setting_row(ui, tokens, "Start at login", help, |ui| {
                widgets::toggle(ui, tokens, &mut on)
            })
            .changed();
            if changed {
                let task = if on { Task::EnableAutostart } else { Task::DisableAutostart };
                self.run_task(ui.ctx(), task);
            }
        });
        ui.add_space(space::L);
    }

    fn look_settings(&mut self, ui: &mut Ui, tokens: &Tokens) -> bool {
        let palettes: Vec<(String, String)> =
            self.state.palettes.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        let Ok(editor) = &mut self.config else { return false };
        let cfg = &mut editor.edited;
        let mut changed = false;
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section(ui, tokens, "Look", "Defaults for every preset.");
            changed |= widgets::setting_row(
                ui,
                tokens,
                "Palette",
                "Colours used unless you pick one while tuning.",
                |ui| {
                    let label = |id: &str| match id {
                        "preset" => "Each preset's own".to_owned(),
                        "auto" => "Auto, slowly cycling".to_owned(),
                        "accent" => "Desktop accent colour".to_owned(),
                        other => palettes
                            .iter()
                            .find(|(pid, _)| pid == other)
                            .map_or(other.to_owned(), |(_, n)| n.clone()),
                    };
                    let before = cfg.render.palette.clone();
                    egui::ComboBox::from_id_salt("palette")
                        .height(360.0)
                        .selected_text(label(&before))
                        .width(ui.available_width() - 4.0)
                        .show_ui(ui, |ui| {
                            for id in ["preset", "auto", "accent"] {
                                ui.selectable_value(&mut cfg.render.palette, id.to_owned(), label(id));
                            }
                            ui.separator();
                            for (id, name) in &palettes {
                                ui.selectable_value(&mut cfg.render.palette, id.clone(), name);
                            }
                        });
                    cfg.render.palette != before
                },
            );
            let mut custom_bloom = cfg.render.post.bloom.is_some();
            changed |= widgets::setting_row(
                ui,
                tokens,
                "Custom glow",
                "Off: each preset uses its own amount of glow.",
                |ui| {
                    let r = widgets::toggle(ui, tokens, &mut custom_bloom);
                    if r.changed() {
                        cfg.render.post.bloom = custom_bloom.then_some(0.6);
                    }
                    r.changed()
                },
            );
            if let Some(mut bloom) = cfg.render.post.bloom {
                changed |= widgets::setting_row(
                    ui,
                    tokens,
                    "Glow strength",
                    "How much light spills around bright parts.",
                    |ui| {
                        let r = widgets::slider_row(ui, tokens, &mut bloom, 0.0..=2.0, 0.05, |v| {
                            format!("{v:.2}")
                        });
                        cfg.render.post.bloom = Some(bloom);
                        r.changed()
                    },
                );
            }
            changed |= widgets::setting_row(ui, tokens, "Saturation", "Colour intensity.", |ui| {
                widgets::slider_row(ui, tokens, &mut cfg.render.post.saturation, 0.0..=2.0, 0.05, |v| {
                    format!("{:.0}%", v * 100.0)
                })
                .changed()
            });
            changed |= widgets::setting_row(ui, tokens, "Transition", "Crossfade between presets.", |ui| {
                widgets::slider_row(ui, tokens, &mut cfg.render.transition_secs, 0.0..=6.0, 0.25, |v| {
                    if v <= 0.0 {
                        "Cut".to_owned()
                    } else {
                        format!("{v:.2} s")
                    }
                })
                .changed()
            });
            changed |= widgets::setting_row(
                ui,
                tokens,
                "Show preset names",
                "Briefly, when the preset changes (window and full screen).",
                |ui| widgets::toggle(ui, tokens, &mut cfg.render.osd).changed(),
            );
        });
        ui.add_space(space::L);
        changed
    }

    fn appearance_card(&mut self, ui: &mut Ui, tokens: &Tokens) {
        widgets::card(tokens).show(ui, |ui| {
            ui.set_width(ui.available_width());
            widgets::section(ui, tokens, "This window", "");
            let mut appearance = self.appearance();
            let changed = widgets::setting_row(
                ui,
                tokens,
                "Appearance",
                "System follows your desktop's light or dark style.",
                |ui| {
                    widgets::segmented(
                        ui,
                        tokens,
                        &[
                            (Appearance::Light, "Light"),
                            (Appearance::Dark, "Dark"),
                            (Appearance::System, "System"),
                        ],
                        &mut appearance,
                    )
                },
            );
            if changed {
                self.set_appearance(ui.ctx(), appearance);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let keys: Vec<String> = SHORTCUTS.iter().map(|(key, what)| format!("{key} {what}")).collect();
                let keys = format!("Shortcuts: {}.", keys.join(", "));
                ui.add(
                    egui::Label::new(RichText::new(keys).font(font::caption()).color(tokens.text_faint))
                        .wrap(),
                );
            });
        });
    }
}

fn audio_card(ui: &mut Ui, tokens: &Tokens, cfg: &mut Config) -> bool {
    let mut changed = false;
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section(ui, tokens, "Audio", "What Sonolux listens to.");
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Source",
            "Automatic listens to whatever plays on your speakers.",
            |ui| {
                let before = cfg.audio.backend;
                egui::ComboBox::from_id_salt("backend")
                    .height(360.0)
                    .selected_text(backend_label(before))
                    .width(ui.available_width() - 4.0)
                    .show_ui(ui, |ui| {
                        for b in [
                            AudioBackendKind::Auto,
                            AudioBackendKind::Pipewire,
                            AudioBackendKind::Pulse,
                            AudioBackendKind::Fifo,
                            AudioBackendKind::File,
                            AudioBackendKind::Synthetic,
                        ] {
                            ui.selectable_value(&mut cfg.audio.backend, b, backend_label(b));
                        }
                    });
                cfg.audio.backend != before
            },
        );
        match cfg.audio.backend {
            AudioBackendKind::Auto | AudioBackendKind::Pulse | AudioBackendKind::Pipewire => {
                changed |=
                    widgets::setting_row(ui, tokens, "Device", "Leave empty for the default output.", |ui| {
                        let mut text = cfg.audio.device.clone().unwrap_or_default();
                        let r = widgets::text_input(ui, &mut text, "Default output", ui.available_width());
                        if r.changed() {
                            cfg.audio.device = (!text.trim().is_empty()).then(|| text.trim().to_owned());
                        }
                        r.changed()
                    });
            }
            AudioBackendKind::Fifo => {
                changed |= widgets::setting_row(
                    ui,
                    tokens,
                    "Pipe",
                    "Path of the FIFO, e.g. MPD's fifo output.",
                    |ui| {
                        let mut text = cfg.audio.fifo_path.display().to_string();
                        let r = widgets::text_input(ui, &mut text, "/tmp/mpd.fifo", ui.available_width());
                        if r.changed() {
                            cfg.audio.fifo_path = text.into();
                        }
                        r.changed()
                    },
                );
            }
            AudioBackendKind::File => {
                changed |=
                    widgets::setting_row(ui, tokens, "File", "An audio file to play in a loop.", |ui| {
                        let mut text =
                            cfg.audio.file.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                        let r = widgets::text_input(ui, &mut text, "song.flac", ui.available_width());
                        if r.changed() {
                            cfg.audio.file = (!text.trim().is_empty()).then(|| text.trim().into());
                        }
                        r.changed()
                    });
            }
            AudioBackendKind::Synthetic => {}
        }
    });
    ui.add_space(space::L);
    changed
}

fn analysis_card(ui: &mut Ui, tokens: &Tokens, cfg: &mut Config) -> bool {
    let mut changed = false;
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section(ui, tokens, "Response", "How strongly the visuals react.");
        let a = &mut cfg.analysis;
        changed |=
            widgets::setting_row(ui, tokens, "Sensitivity", "Higher makes quiet music move more.", |ui| {
                widgets::slider_row(ui, tokens, &mut a.sensitivity, 0.25..=4.0, 0.05, |v| {
                    format!("{v:.2}\u{00d7}")
                })
                .changed()
            });
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Level automatically",
            "Keeps visuals lively at any volume.",
            |ui| widgets::toggle(ui, tokens, &mut a.auto_gain).changed(),
        );
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Smoothing",
            "Higher falls back more gently; lower is snappier. It only slows the fall, so it \
             adds no delay.",
            |ui| {
                // The default (0.5) sits in the middle, with room to be snappier.
                widgets::slider_row(ui, tokens, &mut a.decay, 0.2..=0.97, 0.01, |v| {
                    format!("{:.0}%", v * 100.0)
                })
                .changed()
            },
        );
        changed |= widgets::setting_row(ui, tokens, "Beat sensitivity", "Higher detects more beats.", |ui| {
            widgets::slider_row(ui, tokens, &mut a.beat_sensitivity, 0.25..=3.0, 0.05, |v| {
                format!("{v:.2}\u{00d7}")
            })
            .changed()
        });
    });
    ui.add_space(space::L);
    changed
}

/// "Drawing on the GPU (AMD Radeon ...)" and any trouble, under the toggle.
/// `configured` is the toggle's (config file) value.
fn graphics_note(ui: &mut Ui, tokens: &Tokens, g: &GraphicsStatus, configured: GpuMode) {
    if g.requested != configured {
        let text = format!(
            "The visualizer was started with --gpu {} (or SONOLUX_GPU), which wins over this setting.",
            g.requested
        );
        ui.label(RichText::new(text).font(font::caption()).color(tokens.ink(tokens.warn)));
    }
    let what = match (&g.renderer, g.software) {
        (Some(r), false) => format!("Drawing on the GPU ({r})."),
        (Some(r), true) => format!("Drawing on the processor ({r})."),
        (None, _) => "Nothing drawn yet.".to_owned(),
    };
    ui.label(RichText::new(what).font(font::caption()).color(tokens.text_dim));
    if let Some(problem) = &g.problem {
        ui.label(RichText::new(capitalise(problem)).font(font::caption()).color(tokens.ink(tokens.warn)));
    }
}

fn capitalise(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn performance_card(
    ui: &mut Ui,
    tokens: &Tokens,
    cfg: &mut Config,
    graphics: Option<&GraphicsStatus>,
) -> bool {
    let mut changed = false;
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section(ui, tokens, "Performance", "Lower values save power on laptops.");
        let r = &mut cfg.render;
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Use the GPU",
            "On draws with the GPU your desktop uses (on a laptop with two, usually the built-in \
             one, which uses least power). Off draws on the processor instead and leaves the GPU \
             alone (uses more CPU). The visualizer switches at once, this panel when it next opens.",
            |ui| {
                let mut on = r.gpu == GpuMode::Auto;
                let resp = widgets::toggle(ui, tokens, &mut on);
                r.gpu = if on { GpuMode::Auto } else { GpuMode::Software };
                resp.changed()
            },
        );
        if let Some(g) = graphics {
            graphics_note(ui, tokens, g, r.gpu);
            ui.add_space(space::S);
        }
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Desktop frame rate",
            "For the transparent layer, on top or on the desktop. Lower saves power. Applies after a restart.",
            |ui| {
                let mut fps = r.desktop_fps as f32;
                let resp =
                    widgets::slider_row(ui, tokens, &mut fps, 15.0..=240.0, 5.0, |v| format!("{v:.0} fps"));
                r.desktop_fps = fps.round() as u32;
                resp.changed()
            },
        );
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Frame rate limit",
            "For windows and full screen. Higher is smoother; lower saves power.",
            |ui| {
                let mut fps = r.fps as f32;
                let resp =
                    widgets::slider_row(ui, tokens, &mut fps, 15.0..=240.0, 5.0, |v| format!("{v:.0} fps"));
                r.fps = fps.round() as u32;
                resp.changed()
            },
        );
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Render scale",
            "Draw at a lower resolution and scale up.",
            |ui| {
                widgets::slider_row(ui, tokens, &mut r.render_scale, 0.25..=1.0, 0.05, |v| {
                    format!("{:.0}%", v * 100.0)
                })
                .changed()
            },
        );
        changed |= widgets::setting_row(
            ui,
            tokens,
            "High-DPI screens",
            "Automatic draws every pixel on the GPU. With software rendering it draws at \
             the desktop's size and the compositor scales it up: a quarter of the work at 200%. \
             Wayland (KDE, sway, Hyprland...). Applies after a restart.",
            |ui| {
                // Right to left: the first option ends up on the right.
                widgets::segmented(
                    ui,
                    tokens,
                    &[(HiDpi::Logical, "Desktop size"), (HiDpi::Full, "Every pixel"), (HiDpi::Auto, "Automatic")],
                    &mut r.hidpi,
                )
            },
        );
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Rest after silence",
            "Fade out and use almost no power when the music stops.",
            |ui| {
                widgets::slider_row(ui, tokens, &mut r.silence_timeout, 0.0..=120.0, 1.0, format_duration)
                    .changed()
            },
        );
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Pause behind full-screen apps",
            "Desktop layers pause while a game or video is full screen (X11).",
            |ui| widgets::toggle(ui, tokens, &mut r.pause_on_fullscreen_app).changed(),
        );
    });
    ui.add_space(space::L);
    changed
}

fn playlist_card(ui: &mut Ui, tokens: &Tokens, cfg: &mut Config) -> bool {
    let mut changed = false;
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section(ui, tokens, "Playlist", "How presets take turns.");
        let p = &mut cfg.playlist;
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
        changed |=
            widgets::setting_row(ui, tokens, "Shuffle", "Random order instead of the list order.", |ui| {
                widgets::toggle(ui, tokens, &mut p.shuffle).changed()
            });
        changed |= widgets::setting_row(
            ui,
            tokens,
            "Change on the beat",
            "Wait a moment for a beat before switching.",
            |ui| widgets::toggle(ui, tokens, &mut p.switch_on_beat).changed(),
        );
    });
    ui.add_space(space::L);
    changed
}

/// Show `$HOME/...` paths as `~/...`.
fn tilde(path: &std::path::Path) -> String {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(std::path::PathBuf::from);
    match home.as_deref().and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_lists_every_shortcut() {
        let page = include_str!("../../../../docs/gui.md");
        let table = &page[page.find("## Keyboard shortcuts").unwrap()..];
        for (key, _) in SHORTCUTS {
            let key = match key {
                "N or \u{2192}" => "`N` or `Right`".to_owned(),
                "\u{2190}" => "`Left`".to_owned(),
                "Space or P" => "`Space` or `P`".to_owned(),
                "Ctrl+1\u{2013}6" => "`Ctrl+1` to `Ctrl+6`".to_owned(),
                key => format!("`{key}`"),
            };
            assert!(table.contains(&format!("| {key} |")), "docs/gui.md lacks {key}");
        }
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(format_duration(0.0), "Never");
        assert_eq!(format_duration(45.0), "45 s");
        assert_eq!(format_duration(120.0), "2 min");
        assert_eq!(format_duration(90.0), "1 min 30 s");
    }
}
