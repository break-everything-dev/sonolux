//! A small built-in song synthesizer for demos, screenshots and tests.
//!
//! [`SyntheticSong`] generates a 120 BPM electronic loop in real time: kick,
//! clap, hi-hats, a bass line, a chord pad and an arpeggio, arranged in a
//! 32-bar cycle with a calm intro, a groove, a breakdown, a build-up and a
//! drop, so the visuals get to show both calm and energetic music. Written
//! from scratch for Sonolux (MIT); deterministic for a given sample rate.

use std::f32::consts::{PI, TAU};

/// Tempo of the synthetic song.
pub const SYNTH_BPM: f32 = 120.0;
/// Length of the arrangement cycle in bars (4/4).
pub const SYNTH_CYCLE_BARS: u32 = 32;

/// A-minor progression (Am, F, C, G), one chord per two bars, as MIDI roots
/// and whether the chord is minor.
const PROGRESSION: [(f32, bool); 4] = [(57.0, true), (53.0, false), (48.0, false), (55.0, false)];

/// Which instruments play, per section of the cycle.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Section {
    kick: bool,
    clap: bool,
    hats: f32,
    bass: f32,
    pad: f32,
    arp: f32,
    riser: bool,
}

fn section_at(bar: u32) -> Section {
    let off = Section { kick: false, clap: false, hats: 0.0, bass: 0.0, pad: 0.0, arp: 0.0, riser: false };
    match bar % SYNTH_CYCLE_BARS {
        // Intro: pad and a soft arpeggio.
        0..=3 => Section { pad: 0.8, arp: 0.35, ..off },
        // Groove.
        4..=11 => Section { kick: true, clap: true, hats: 0.7, bass: 0.8, pad: 0.5, arp: 0.0, ..off },
        // Breakdown: no drums, arpeggio up front.
        12..=15 => Section { pad: 0.9, arp: 0.8, bass: 0.0, ..off },
        // Build-up with riser.
        16..=19 => Section { hats: 0.5, pad: 0.7, arp: 0.6, riser: true, ..off },
        // Drop.
        _ => Section { kick: true, clap: true, hats: 1.0, bass: 1.0, pad: 0.6, arp: 0.6, ..off },
    }
}

fn midi_hz(n: f32) -> f32 {
    440.0 * 2f32.powf((n - 69.0) / 12.0)
}

/// Deterministic white noise (xorshift32).
#[derive(Debug, Clone)]
struct Noise(u32);

impl Noise {
    #[inline]
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// One-pole low-pass.
#[derive(Debug, Clone, Default)]
struct OnePole {
    y: f32,
}

impl OnePole {
    #[inline]
    fn lowpass(&mut self, x: f32, coef: f32) -> f32 {
        self.y += (x - self.y) * coef;
        self.y
    }
}

fn lp_coef(cutoff: f32, rate: f32) -> f32 {
    1.0 - (-TAU * cutoff / rate).exp()
}

/// Real-time generator of a musically plausible test signal.
#[derive(Debug, Clone)]
pub struct SyntheticSong {
    rate: f32,
    /// Absolute sample position.
    pos: u64,
    noise: Noise,
    kick_phase: f32,
    bass_phase: f32,
    bass_lp: OnePole,
    pad_phases: [f32; 8],
    pad_lp: [OnePole; 2],
    hat_hp: OnePole,
    clap_hp: OnePole,
    arp_phase: f32,
    arp_lp: OnePole,
    riser_hp: OnePole,
}

impl SyntheticSong {
    /// A generator producing audio at `sample_rate` Hz.
    pub fn new(sample_rate: u32) -> Self {
        Self {
            rate: sample_rate.max(8_000) as f32,
            pos: 0,
            noise: Noise(0x9E37_79B9),
            kick_phase: 0.0,
            bass_phase: 0.0,
            bass_lp: OnePole::default(),
            pad_phases: [0.0; 8],
            pad_lp: Default::default(),
            hat_hp: OnePole::default(),
            clap_hp: OnePole::default(),
            arp_phase: 0.0,
            arp_lp: OnePole::default(),
            riser_hp: OnePole::default(),
        }
    }

    /// Sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.rate as u32
    }

    /// Seconds generated so far.
    pub fn position_secs(&self) -> f64 {
        self.pos as f64 / f64::from(self.rate)
    }

    /// Fill `out` with interleaved stereo samples (length must be even).
    pub fn fill(&mut self, out: &mut [f32]) {
        for frame in out.as_chunks_mut::<2>().0 {
            let (l, r) = self.next_frame();
            frame[0] = l;
            frame[1] = r;
        }
    }

    /// Generate one stereo frame.
    pub fn next_frame(&mut self) -> (f32, f32) {
        let rate = self.rate;
        let t = self.pos as f32 / rate;
        self.pos += 1;
        let beat_len = 60.0 / SYNTH_BPM;
        let beats = t / beat_len;
        let beat = beats.floor();
        let in_beat = (beats - beat) * beat_len; // seconds since the beat
        let bar = (beat / 4.0) as u32;
        let beat_in_bar = (beat as u32) % 4;
        let sec = section_at(bar);
        let (root, minor) = PROGRESSION[((bar / 2) % 4) as usize];
        let chord = [root, root + if minor { 3.0 } else { 4.0 }, root + 7.0, root + 12.0];
        let (mut l, mut r) = (0.0f32, 0.0f32);

        // Kick: pitch-swept sine with a click.
        if sec.kick {
            let f = 48.0 + 110.0 * (-in_beat * 30.0).exp();
            self.kick_phase = (self.kick_phase + f / rate).fract();
            let k = (TAU * self.kick_phase).sin() * (-in_beat * 7.0).exp() * 0.9
                + self.noise.next() * (-in_beat * 400.0).exp() * 0.15;
            l += k;
            r += k;
        } else {
            self.kick_phase = 0.0;
        }

        // Sidechain: duck the rest of the mix after each kick.
        let duck = if sec.kick { 1.0 - 0.5 * (-in_beat * 8.0).exp() } else { 1.0 };

        // Clap on beats 2 and 4: high-passed noise bursts.
        if sec.clap && beat_in_bar % 2 == 1 {
            let n = self.noise.next();
            let hp = n - self.clap_hp.lowpass(n, lp_coef(1_200.0, rate));
            let env = (-in_beat * 18.0).exp() * (1.0 + 0.6 * (-(in_beat - 0.012).abs() * 600.0).exp());
            let c = hp * env * 0.35;
            l += c;
            r += c;
        }

        // Hi-hats on eighths (open on the off-beat in full sections), panned.
        if sec.hats > 0.0 {
            let eighth = beat_len / 2.0;
            let since = in_beat % eighth;
            let off_beat = in_beat >= eighth;
            let decay = if off_beat && sec.hats >= 1.0 { 12.0 } else { 60.0 };
            let n = self.noise.next();
            let hp = n - self.hat_hp.lowpass(n, lp_coef(7_000.0, rate));
            let h = hp * (-since * decay).exp() * 0.22 * sec.hats * duck;
            let pan = if off_beat { 0.35 } else { -0.35 };
            l += h * (1.0 - pan);
            r += h * (1.0 + pan);
        }

        // Bass: off-beat eighths, saw through a low-pass, one octave below the root.
        if sec.bass > 0.0 {
            let eighth = beat_len / 2.0;
            if in_beat >= eighth {
                let since = in_beat - eighth;
                let f = midi_hz(root - 24.0);
                self.bass_phase = (self.bass_phase + f / rate).fract();
                let saw = 2.0 * self.bass_phase - 1.0;
                let env = (since / 0.005).min(1.0) * (-since * 5.0).exp();
                let b = self.bass_lp.lowpass(saw, lp_coef(380.0, rate)) * env * 0.7 * sec.bass * duck;
                l += b;
                r += b;
            }
        }

        // Pad: detuned sines on the chord, slow swell, slightly wide.
        if sec.pad > 0.0 {
            let bar_t = t % (4.0 * beat_len * 2.0);
            let swell = (bar_t / 1.0).min(1.0) * (0.75 + 0.25 * (TAU * 0.25 * t).sin());
            let (mut pl, mut pr) = (0.0, 0.0);
            for (i, phase) in self.pad_phases.iter_mut().enumerate() {
                let note = chord[i % 4];
                let detune = if i < 4 { 0.997 } else { 1.003 };
                *phase = (*phase + midi_hz(note) * detune / rate).fract();
                let s = (TAU * *phase).sin();
                if i < 4 {
                    pl += s;
                } else {
                    pr += s;
                }
            }
            let gain = 0.09 * sec.pad * swell * duck;
            l += self.pad_lp[0].lowpass(pl, lp_coef(2_500.0, rate)) * gain;
            r += self.pad_lp[1].lowpass(pr, lp_coef(2_500.0, rate)) * gain;
        }

        // Arpeggio: sixteenth-note plucks, alternating left/right.
        if sec.arp > 0.0 {
            let sixteenth = beat_len / 4.0;
            let step = (beats * 4.0).floor() as u32;
            let since = in_beat % sixteenth;
            let note = chord[(step % 4) as usize] + 12.0;
            self.arp_phase = (self.arp_phase + midi_hz(note) / rate).fract();
            let tone = (2.0 * self.arp_phase - 1.0) * 0.5 + (TAU * self.arp_phase).sin();
            let a = self.arp_lp.lowpass(tone, lp_coef(1_800.0, rate))
                * (-since * 14.0).exp()
                * 0.16
                * sec.arp
                * duck;
            let pan = if step.is_multiple_of(2) { 0.6 } else { -0.6 };
            l += a * (1.0 - pan);
            r += a * (1.0 + pan);
        }

        // Riser: noise swelling over the build-up.
        if sec.riser {
            let progress = ((bar % SYNTH_CYCLE_BARS) as f32 - 16.0 + (beats % 4.0) / 4.0) / 4.0;
            let n = self.noise.next();
            let hp = n - self.riser_hp.lowpass(n, lp_coef(400.0 + 6_000.0 * progress, rate));
            let s = hp * progress * progress * 0.25;
            l += s;
            r += s;
        }

        // Gentle saturation keeps the mix below full scale.
        (soft_clip(l * 0.8), soft_clip(r * 0.8))
    }
}

#[inline]
fn soft_clip(x: f32) -> f32 {
    (x * PI / 4.0).tanh() * 4.0 / PI * 0.9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_deterministic_bounded_and_not_silent() {
        let mut a = SyntheticSong::new(48_000);
        let mut b = SyntheticSong::new(48_000);
        let mut buf_a = vec![0.0; 48_000 * 2];
        let mut buf_b = vec![0.0; 48_000 * 2];
        for _ in 0..12 {
            a.fill(&mut buf_a);
            b.fill(&mut buf_b);
            assert_eq!(buf_a, buf_b);
            assert!(buf_a.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
            let rms = (buf_a.iter().map(|x| x * x).sum::<f32>() / buf_a.len() as f32).sqrt();
            assert!(rms > 0.01, "rms {rms}");
        }
    }
}
