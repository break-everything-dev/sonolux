//! The live light meter: three columns of light (bass, mids, treble) and a
//! beat orb ringed by overall energy.
//!
//! Levels arrive at about 15 Hz; the meter eases toward them (fast attack,
//! slower release), keeps falling peak caps, and asks for repaints only while
//! something is still moving, so a silent meter costs nothing.

use std::time::Duration;

use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, Ui};

use crate::paint;
use crate::theme::{fade, font, Tokens};
use crate::worker::Levels;

/// Frame interval while animating (30 fps is plenty for a meter).
pub const FRAME: Duration = Duration::from_millis(33);
/// Frame interval while the window is in the background (the ~15 Hz data rate).
pub const FRAME_BACKGROUND: Duration = Duration::from_millis(66);

/// Rise time constant, seconds.
const ATTACK: f32 = 0.045;
/// Fall time constant, seconds.
const RELEASE: f32 = 0.22;
/// Beat glow decay time constant, seconds.
const BEAT_DECAY: f32 = 0.28;
/// Peak caps hold, then fall at this rate (per second).
const PEAK_HOLD: f32 = 0.5;
const PEAK_FALL: f32 = 0.7;

/// Smoothed meter state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meter {
    /// Displayed bass, mids, treble.
    pub bands: [f32; 3],
    /// Displayed energy.
    pub energy: f32,
    /// Displayed beat glow.
    pub beat: f32,
    peaks: [f32; 3],
    peak_age: [f32; 3],
}

fn ease(current: f32, target: f32, dt: f32) -> f32 {
    let tau = if target > current { ATTACK } else { RELEASE };
    current + (target - current) * (1.0 - (-dt / tau).exp())
}

impl Meter {
    /// Advance by `dt` seconds toward `target`. Returns true while still moving.
    pub fn step(&mut self, target: &Levels, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.25);
        let goals = [target.bass, target.mid, target.treble];
        let mut moving = false;
        for (i, goal) in goals.iter().enumerate() {
            let goal = goal.clamp(0.0, 1.0);
            self.bands[i] = ease(self.bands[i], goal, dt);
            // Snap when close: exponential easing never quite arrives, and the
            // meter must come to rest to stop repainting.
            if (self.bands[i] - goal).abs() < 0.002 {
                self.bands[i] = goal;
            } else {
                moving = true;
            }
            if self.bands[i] >= self.peaks[i] - 0.001 {
                self.peaks[i] = self.bands[i];
                self.peak_age[i] = 0.0;
            } else {
                self.peak_age[i] += dt;
                if self.peak_age[i] > PEAK_HOLD {
                    self.peaks[i] = (self.peaks[i] - PEAK_FALL * dt).max(self.bands[i]);
                }
                moving = true;
            }
        }
        let energy = target.energy.clamp(0.0, 1.0);
        self.energy = ease(self.energy, energy, dt);
        if (self.energy - energy).abs() < 0.002 {
            self.energy = energy;
        } else {
            moving = true;
        }
        let beat = target.beat.clamp(0.0, 1.0);
        self.beat = if beat > self.beat { beat } else { self.beat * (-dt / BEAT_DECAY).exp() };
        if self.beat < 0.01 {
            self.beat = 0.0;
        }
        moving | (self.beat > 0.0)
    }

    /// Peak caps.
    #[cfg(test)]
    pub fn peaks(&self) -> [f32; 3] {
        self.peaks
    }

    /// Draw the meter filling `ui`'s available width at `height`.
    pub fn ui(&self, ui: &mut Ui, tokens: &Tokens, height: f32, live: bool) -> egui::Response {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let painter = ui.painter_at(rect.expand(24.0));

        let labels = ["Bass", "Mids", "Treble"];
        let colors = [tokens.aurora(0.0), tokens.aurora(0.5), tokens.aurora(1.0)];
        let label_h = 22.0;
        let orb_side = (height - label_h).min(width * 0.42);
        let columns_w = (width - orb_side - 24.0).max(120.0);
        let col_w = (columns_w / 3.0 * 0.38).clamp(14.0, 30.0);
        let gap = columns_w / 3.0;
        let top = rect.top() + 6.0;
        let bottom = rect.bottom() - label_h;

        for i in 0..3 {
            let cx = rect.left() + gap * (i as f32 + 0.5);
            let track = Rect::from_min_max(pos2(cx - col_w / 2.0, top), pos2(cx + col_w / 2.0, bottom));
            let r = col_w / 2.0;
            painter.rect_filled(track, r, if tokens.dark { fade(tokens.raised, 0.9) } else { tokens.raised });
            let v = self.bands[i];
            if v > 0.003 {
                let fill_h = (track.height() * v).max(col_w);
                let fill =
                    Rect::from_min_max(pos2(track.left(), track.bottom() - fill_h), track.right_bottom());
                // Glow first, then the column itself with a brighter core toward the top.
                let glow = fade(colors[i], 0.18 + 0.55 * v);
                paint::soft_rect(&painter, fill, r as u8, (10.0 + 22.0 * v) as u8, 0, glow);
                let c = colors[i];
                let hi = crate::theme::lerp_color(c, Color32::WHITE, 0.35);
                paint::fill_rounded(&painter, fill, r, move |p| {
                    let t = ((fill.bottom() - p.y) / fill.height().max(1.0)).clamp(0.0, 1.0);
                    crate::theme::lerp_color(fade(c, 0.85), hi, t * t)
                });
            }
            let peak = self.peaks[i];
            if peak > 0.02 {
                let y = (track.bottom() - track.height() * peak).max(track.top() + 2.0);
                painter.line_segment(
                    [pos2(track.left() + 3.0, y), pos2(track.right() - 3.0, y)],
                    Stroke::new(2.0_f32, fade(colors[i], 0.9)),
                );
            }
            painter.text(
                pos2(cx, rect.bottom() - 2.0),
                Align2::CENTER_BOTTOM,
                labels[i],
                font::caption(),
                tokens.text_dim,
            );
        }

        // Beat orb with an energy ring.
        let center = pos2(rect.right() - orb_side / 2.0, top + (bottom - top) / 2.0);
        let ring_r = (orb_side / 2.0 - 6.0).min((bottom - top) / 2.0);
        let orb_r = ring_r * 0.5;
        let beat = self.beat;
        paint::radial_glow(
            &painter,
            center,
            ring_r * (1.05 + 0.5 * beat),
            fade(tokens.pink, 0.12 + 0.45 * beat),
        );
        painter.circle_stroke(center, ring_r, Stroke::new(5.0_f32, fade(tokens.raised, 0.9)));
        if self.energy > 0.003 {
            let sweep = std::f32::consts::TAU * self.energy;
            let start = -std::f32::consts::FRAC_PI_2;
            let n = (64.0 * self.energy).ceil().max(2.0) as usize;
            for s in 0..n {
                let a0 = start + sweep * s as f32 / n as f32;
                let a1 = start + sweep * (s + 1) as f32 / n as f32;
                let c = tokens.aurora(s as f32 / 64.0);
                painter.line_segment(
                    [center + ring_r * vec2(a0.cos(), a0.sin()), center + ring_r * vec2(a1.cos(), a1.sin())],
                    Stroke::new(5.0_f32, c),
                );
            }
        }
        let core = crate::theme::lerp_color(fade(tokens.violet, 0.35), tokens.pink, beat);
        painter.circle_filled(center, orb_r * (0.82 + 0.25 * beat), core);
        paint::radial_glow(
            &painter,
            center,
            orb_r * (0.9 + 0.4 * beat),
            fade(Color32::WHITE, 0.15 + 0.6 * beat),
        );
        painter.text(
            pos2(center.x, rect.bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            if live { "Beat and energy" } else { "Waiting for sound" },
            font::caption(),
            tokens.text_dim,
        );
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rises_fast_and_falls_slowly() {
        let mut m = Meter::default();
        let loud = Levels { bass: 1.0, mid: 1.0, treble: 1.0, energy: 1.0, beat: 0.0 };
        m.step(&loud, 0.1);
        let risen = m.bands[0];
        assert!(risen > 0.8, "attack too slow: {risen}");
        m.step(&Levels::default(), 0.1);
        let fallen = m.bands[0];
        assert!(fallen > 0.3 && fallen < risen, "release should be gentle: {fallen}");
        assert!(m.peaks()[0] >= risen - 1e-6, "peak holds");
    }

    #[test]
    fn settles_and_stops_animating() {
        let mut m = Meter::default();
        m.step(&Levels { bass: 0.7, beat: 1.0, ..Levels::default() }, 0.05);
        let mut frames = 0;
        while m.step(&Levels::default(), 1.0 / 30.0) {
            frames += 1;
            assert!(frames < 200, "meter never settles");
        }
        assert_eq!(m.beat, 0.0);
        assert!(m.bands.iter().all(|b| *b < 0.01));
    }

    #[test]
    fn beat_jumps_then_decays() {
        let mut m = Meter::default();
        m.step(&Levels { beat: 1.0, ..Levels::default() }, 0.03);
        assert_eq!(m.beat, 1.0);
        m.step(&Levels { beat: 0.2, ..Levels::default() }, 0.1);
        assert!(m.beat < 1.0 && m.beat > 0.5);
    }
}
