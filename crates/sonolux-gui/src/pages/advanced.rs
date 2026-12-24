//! The Advanced card of Settings: the rest of the config file's settings,
//! which few people need, folded away until asked for.

use eframe::egui::{self, Ui};
use sonolux_core::config::Config;

use crate::theme::{space, Tokens};
use crate::widgets::{self, Kind};

/// Sample rates to offer, Hz.
const RATES: [u32; 6] = [22_050, 44_100, 48_000, 88_200, 96_000, 192_000];
/// Analysis windows to offer, samples.
const WINDOWS: [usize; 5] = [1024, 2048, 4096, 8192, 16_384];

/// "44.1 kHz".
fn rate_label(hz: u32) -> String {
    format!("{} kHz", f64::from(hz) / 1000.0)
}

/// How long `samples` last at `rate` Hz: "171 ms".
fn window_label(samples: usize, rate: u32) -> String {
    format!("{samples} samples ({:.0} ms)", samples as f64 * 1000.0 / f64::from(rate.max(1)))
}

/// A drop-down of numbers. A value from the config file that is not among
/// `options` is shown and stays until another is picked.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    options: &[T],
    label: impl Fn(T) -> String,
) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(id)
        .height(360.0)
        .selected_text(label(before))
        .width(ui.available_width() - 4.0)
        .show_ui(ui, |ui| {
            for o in options {
                ui.selectable_value(value, *o, label(*o));
            }
        });
    *value != before
}

/// The sample rate of the named pipe, for the Audio card.
pub fn pipe_rate(ui: &mut Ui, tokens: &Tokens, hz: &mut u32) -> bool {
    widgets::setting_row(
        ui,
        tokens,
        "Pipe sample rate",
        "The rate the player writes at (MPD: the first number of the output's format).",
        |ui| choice(ui, "fifo-rate", hz, &RATES, rate_label),
    )
}

/// A strength that is each visualization's own until it is switched on here.
pub fn own_or(
    ui: &mut Ui,
    tokens: &Tokens,
    name: (&str, &str),
    help: &str,
    value: &mut Option<f32>,
    (start, max): (f32, f32),
) -> bool {
    let (toggle, slider) = name;
    let mut on = value.is_some();
    let mut changed =
        widgets::setting_row(ui, tokens, toggle, "Off: each preset uses its own amount.", |ui| {
            let r = widgets::toggle(ui, tokens, &mut on);
            if r.changed() {
                *value = on.then_some(start);
            }
            r.changed()
        });
    if let Some(v) = value {
        changed |= widgets::setting_row(ui, tokens, slider, help, |ui| {
            widgets::slider_row(ui, tokens, v, 0.0..=max, 0.05, |v| format!("{v:.2}")).changed()
        });
    }
    changed
}

/// The card.
pub fn advanced_card(ui: &mut Ui, tokens: &Tokens, cfg: &mut Config) -> bool {
    let mut changed = false;
    widgets::card(tokens).show(ui, |ui| {
        ui.set_width(ui.available_width());
        widgets::section(
            ui,
            tokens,
            "Advanced",
            "The defaults suit nearly everyone. These are here for the rest.",
        );
        let id = egui::Id::new("advanced-settings");
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        ui.add_space(space::XS);
        let label = if open { "Hide advanced settings" } else { "Show advanced settings" };
        if widgets::button(ui, tokens, Kind::Secondary, None, label).clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(id, open));
        }
        if open {
            ui.add_space(space::M);
            changed |= effects(ui, tokens, cfg);
            changed |= analysis(ui, tokens, cfg);
            changed |= machinery(ui, tokens, cfg);
        }
    });
    ui.add_space(space::L);
    changed
}

fn effects(ui: &mut Ui, tokens: &Tokens, cfg: &mut Config) -> bool {
    let post = &mut cfg.render.post;
    let mut changed = own_or(
        ui,
        tokens,
        ("Custom vignette", "Vignette strength"),
        "Darker corners, in windows and full screen.",
        &mut post.vignette,
        (0.3, 1.0),
    );
    changed |= own_or(
        ui,
        tokens,
        ("Custom film grain", "Film grain strength"),
        "Fine noise, like analogue film.",
        &mut post.grain,
        (0.2, 1.0),
    );
    changed |= own_or(
        ui,
        tokens,
        ("Custom colour fringes", "Colour fringe strength"),
        "Colours drift apart towards the edges, like an old lens.",
        &mut post.chromatic_aberration,
        (0.2, 1.0),
    );
    changed
}

fn analysis(ui: &mut Ui, tokens: &Tokens, cfg: &mut Config) -> bool {
    let rate = cfg.audio.sample_rate;
    let a = &mut cfg.analysis;
    let hz = |v: f32| if v < 1000.0 { format!("{v:.0} Hz") } else { format!("{:.1} kHz", v / 1000.0) };
    let mut changed = widgets::setting_row(
        ui,
        tokens,
        "Lowest frequency",
        "Where the left end of a spectrum starts.",
        |ui| {
            let r = widgets::slider_row(ui, tokens, &mut a.min_freq, 10.0..=500.0, 5.0, hz).changed();
            // The two ends must not meet: the config would be refused.
            if r && a.max_freq <= a.min_freq {
                a.max_freq = 1000.0;
            }
            r
        },
    );
    changed |= widgets::setting_row(
        ui,
        tokens,
        "Highest frequency",
        "Where the right end stops. Few recordings have much above 16 kHz.",
        |ui| {
            let r = widgets::slider_row(ui, tokens, &mut a.max_freq, 1000.0..=22_000.0, 500.0, hz).changed();
            if r && a.max_freq <= a.min_freq {
                a.min_freq = 500.0;
            }
            r
        },
    );
    changed |= widgets::setting_row(
        ui,
        tokens,
        "Analysis window",
        "Longer tells bass notes apart better, shorter follows quick sounds more closely.",
        |ui| choice(ui, "fft-size", &mut a.fft_size, &WINDOWS, |n| window_label(n, rate)),
    );
    changed |= widgets::setting_row(
        ui,
        tokens,
        "Soften the rise",
        "At 0% the visuals jump up at once. Anything above adds a delay.",
        |ui| {
            widgets::slider_row(ui, tokens, &mut a.attack, 0.0..=0.95, 0.05, |v| format!("{:.0}%", v * 100.0))
                .changed()
        },
    );
    changed |= widgets::setting_row(
        ui,
        tokens,
        "Speed up with the music",
        "How much energetic music quickens the movement. At 0 it always moves at the same speed.",
        |ui| {
            widgets::slider_row(ui, tokens, &mut a.music_time_reactivity, 0.0..=4.0, 0.1, |v| {
                format!("{v:.1}\u{00d7}")
            })
            .changed()
        },
    );
    changed |= widgets::setting_row(
        ui,
        tokens,
        "Silence begins after",
        "How long it must be quiet before the visuals calm down.",
        |ui| {
            widgets::slider_row(ui, tokens, &mut a.silence_threshold_secs, 0.0..=30.0, 0.5, |v| {
                format!("{v:.1} s")
            })
            .changed()
        },
    );
    changed
}

fn machinery(ui: &mut Ui, tokens: &Tokens, cfg: &mut Config) -> bool {
    let mut changed = widgets::setting_row(
        ui,
        tokens,
        "Capture rate",
        "How finely the sound is sampled. 48 kHz matches most systems.",
        |ui| choice(ui, "sample-rate", &mut cfg.audio.sample_rate, &RATES, rate_label),
    );
    changed |= widgets::setting_row(
        ui,
        tokens,
        "Capture delay",
        "How much sound to collect at a time. Lower reacts sooner and wakes the processor more often.",
        |ui| {
            let mut ms = cfg.audio.latency_ms as f32;
            let r = widgets::slider_row(ui, tokens, &mut ms, 5.0..=200.0, 1.0, |v| format!("{v:.0} ms"));
            if r.changed() {
                cfg.audio.latency_ms = ms.round() as u32;
            }
            r.changed()
        },
    );
    let r = &mut cfg.render;
    changed |= widgets::setting_row(
        ui,
        tokens,
        "Wait for the screen (vsync)",
        "Draws in step with the monitor, so pictures don't tear. Applies after a restart.",
        |ui| widgets::toggle(ui, tokens, &mut r.vsync).changed(),
    );
    changed |= widgets::setting_row(
        ui,
        tokens,
        "Listen while resting",
        "How often a second to check whether the music is back. Applies after a restart.",
        |ui| {
            widgets::slider_row(ui, tokens, &mut r.idle_poll_hz, 1.0..=30.0, 1.0, |v| {
                format!("{v:.0}\u{00d7}")
            })
            .changed()
        },
    );
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_read_naturally() {
        assert_eq!(rate_label(44_100), "44.1 kHz");
        assert_eq!(rate_label(48_000), "48 kHz");
        assert_eq!(window_label(8192, 48_000), "8192 samples (171 ms)");
        assert_eq!(window_label(8192, 0), "8192 samples (8192000 ms)", "no division by zero");
    }

    #[test]
    fn every_offered_number_is_valid() {
        let mut cfg = Config::default();
        for rate in RATES {
            cfg.audio.sample_rate = rate;
            cfg.audio.fifo_sample_rate = rate;
            assert!(cfg.validate().is_ok(), "{rate}");
        }
        for n in WINDOWS {
            cfg.analysis.fft_size = n;
            assert!(cfg.validate().is_ok(), "{n}");
        }
    }
}
