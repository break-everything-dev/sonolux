//! Behavioural tests of the complete analyzer.

use std::f32::consts::TAU;

use sonolux_core::audio::{hz_to_bin_position, AudioFrame, SPECTRUM_BINS};
use sonolux_core::config::AnalysisConfig;

use super::Analyzer;
use crate::synth::SyntheticSong;

pub(super) const RATE: u32 = 48_000;

fn sine(freq: f32, amp: f32, secs: f32, phase0: f32) -> Vec<f32> {
    (0..(secs * RATE as f32) as usize)
        .map(|i| amp * (TAU * freq * i as f32 / RATE as f32 + phase0).sin())
        .collect()
}

pub(super) fn interleave(l: &[f32], r: &[f32]) -> Vec<f32> {
    l.iter().zip(r).flat_map(|(&a, &b)| [a, b]).collect()
}

/// Feed interleaved stereo in render-tick sized pieces; returns the last frame.
fn run(a: &mut Analyzer, stereo: &[f32], fps: f32) -> AudioFrame {
    let per_tick = (RATE as f32 / fps) as usize * 2;
    for chunk in stereo.chunks(per_tick) {
        a.push_interleaved(chunk, 2);
        a.update(chunk.len() as f32 / 2.0 / RATE as f32);
    }
    a.frame().clone()
}

fn argmax(v: &[f32]) -> usize {
    v.iter().enumerate().fold((0, f32::MIN), |(bi, bv), (i, &x)| if x > bv { (i, x) } else { (bi, bv) }).0
}

#[test]
fn sine_peaks_at_its_bin_position() {
    let cfg = AnalysisConfig::default();
    for freq in [60.0, 1_000.0, 8_000.0] {
        let mut a = Analyzer::new(&cfg, RATE);
        let s = sine(freq, 0.5, 1.0, 0.0);
        let f = run(&mut a, &interleave(&s, &s), 60.0);
        let expected = hz_to_bin_position(freq, cfg.min_freq, cfg.max_freq) * SPECTRUM_BINS as f32 - 0.5;
        let got = argmax(&f.spectrum) as f32;
        // Within 1.5 display bins (about 1 Hz at 60 Hz): between FFT bins
        // the interpolated curve peaks slightly towards the nearer one.
        assert!((got - expected).abs() <= 1.5, "{freq} Hz: bin {got}, expected {expected}");
        assert!(f.spectrum[argmax(&f.spectrum)] > 0.7, "{freq} Hz peak too low");
    }
}

#[test]
fn stereo_channels_are_separate() {
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let l = sine(440.0, 0.5, 1.0, 0.0);
    let r = vec![0.0; l.len()];
    let f = run(&mut a, &interleave(&l, &r), 60.0);
    let peak = argmax(&f.spectrum_left);
    assert!(f.spectrum_left[peak] > 0.7);
    assert!(f.spectrum_right.iter().all(|&x| x < 0.02), "right channel shows {}", f.spectrum_right[peak]);
    assert!(f.spectrum[peak] > 0.5 && f.spectrum[peak] < f.spectrum_left[peak]);
    assert!(f.waveform_left.iter().any(|x| x.abs() > 0.5));
    assert!(f.waveform_right.iter().all(|&x| x == 0.0));
}

#[test]
fn waveform_starts_at_rising_zero_crossing() {
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let s = sine(110.0, 0.3, 0.5, 1.0);
    let f = run(&mut a, &interleave(&s, &s), 60.0);
    // The trigger runs on a low-passed copy (small phase lag), so allow a few samples.
    assert!(f.waveform_left[0].abs() < 0.1, "starts at {}", f.waveform_left[0]);
    assert!(f.waveform_left[8] > f.waveform_left[0], "not rising");
    assert!(f.waveform_left.iter().cloned().fold(0.0, f32::max) > 0.8, "not gain-normalised");
}

/// Sample a feature trajectory at fixed times while ticking at `fps`.
fn trajectory(fps: f32, secs: f32) -> Vec<(f32, f32, f32, f64, u32)> {
    let mut song = SyntheticSong::new(RATE);
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let mut out = Vec::new();
    let mut buf = vec![0.0; 2 * RATE as usize];
    let mut t = 0.0f32;
    let mut next_sample = 0.0f32;
    let dt = 1.0 / fps;
    let mut produced = 0usize;
    while t < secs {
        t += dt;
        let target = (t * RATE as f32) as usize;
        let n = target - produced;
        song.fill(&mut buf[..2 * n]);
        produced = target;
        a.push_interleaved(&buf[..2 * n], 2);
        let f = a.update(dt);
        if t >= next_sample {
            let mid = f.spectrum[SPECTRUM_BINS / 2];
            out.push((f.features.energy, f.features.bass, mid, f.features.music_time, f.features.beat_count));
            next_sample += 0.1;
        }
    }
    out
}

#[test]
fn smoothing_is_frame_rate_independent() {
    let slow = trajectory(30.0, 20.0);
    let fast = trajectory(144.0, 20.0);
    let n = slow.len().min(fast.len());
    let mean_diff = |f: fn(&(f32, f32, f32, f64, u32)) -> f32| {
        (0..n).map(|i| (f(&slow[i]) - f(&fast[i])).abs()).sum::<f32>() / n as f32
    };
    let (de, db, dm) = (mean_diff(|x| x.0), mean_diff(|x| x.1), mean_diff(|x| x.2));
    assert!(de < 0.05 && db < 0.06 && dm < 0.06, "envelope differences energy {de} bass {db} mid {dm}");
    let (mt_slow, mt_fast) = (slow[n - 1].3, fast[n - 1].3);
    assert!((mt_slow - mt_fast).abs() / mt_fast < 0.05, "music_time {mt_slow} vs {mt_fast}");
    let (b_slow, b_fast) = (slow[n - 1].4 as i64, fast[n - 1].4 as i64);
    assert!((b_slow - b_fast).abs() <= 1, "beats {b_slow} vs {b_fast}");
    assert!(b_fast > 10, "the synthetic song has beats ({b_fast})");
}

#[test]
fn pathological_input_stays_finite() {
    let n = RATE as usize;
    let cases: Vec<(&str, Vec<f32>)> = vec![
        ("silence", vec![0.0; 2 * n]),
        ("dc", vec![0.7; 2 * n]),
        ("clipping", (0..2 * n).map(|i| if (i / 200) % 2 == 0 { 1.5 } else { -1.5 }).collect()),
        ("denormals", vec![1e-40; 2 * n]),
        ("nan/inf", (0..2 * n).map(|i| [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.5][i % 4]).collect()),
        ("huge", vec![1e30; 2 * n]),
    ];
    for (name, samples) in cases {
        let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
        for fps in [60.0, 1000.0] {
            let f = run(&mut a, &samples, fps);
            assert!(f.is_well_formed(), "{name}: malformed frame");
            let ft = f.features;
            for v in [ft.bass, ft.energy, ft.rms, ft.beat, ft.onset, ft.bpm, ft.silence, ft.treble] {
                assert!(v.is_finite(), "{name}: non-finite feature");
            }
            assert!(
                f.spectrum.iter().chain(&f.peaks).all(|&x| (0.0..=1.0).contains(&x)),
                "{name}: out of range"
            );
            assert!(
                f.waveform_left.iter().all(|&x| (-1.0..=1.0).contains(&x)),
                "{name}: waveform out of range"
            );
        }
    }
    // Zero dt and absurd dt are harmless too.
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    assert!(a.update(0.0).is_well_formed());
    assert!(a.update(f32::NAN).is_well_formed());
    assert!(a.update(1e9).is_well_formed());
}

#[test]
fn silence_gives_dark_frame_and_silence_flag() {
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let f = run(&mut a, &vec![0.0; 2 * 4 * RATE as usize], 60.0);
    assert!(f.spectrum.iter().all(|&x| x == 0.0));
    assert_eq!(f.features.energy, 0.0);
    assert!(f.features.silence > 0.99);
}

#[test]
fn starved_input_counts_as_silence() {
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let s = sine(200.0, 0.5, 1.0, 0.0);
    run(&mut a, &interleave(&s, &s), 60.0);
    assert!(a.frame().features.silence < 0.01);
    // No samples at all for 5 s (e.g. a suspended PipeWire sink).
    for _ in 0..300 {
        a.update(1.0 / 60.0);
    }
    assert!(a.frame().features.silence > 0.99);
    assert!(a.frame().features.energy < 0.01);
}

#[test]
fn agc_makes_quiet_and_loud_material_similar() {
    let level = |gain_db: f32| {
        let gain = 10f32.powf(gain_db / 20.0);
        let mut song = SyntheticSong::new(RATE);
        let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
        let mut buf = vec![0.0; 2 * 800];
        let (mut sum, mut n) = (0.0, 0);
        for tick in 0..(60 * 40) {
            song.fill(&mut buf);
            buf.iter_mut().for_each(|x| *x *= gain);
            a.push_interleaved(&buf, 2);
            let e = a.update(1.0 / 60.0).features.energy;
            // Measure in the second half (after adaptation, groove + breakdown + build).
            if tick >= 60 * 20 {
                sum += e;
                n += 1;
            }
        }
        sum / n as f32
    };
    let (quiet, loud) = (level(-30.0), level(-6.0));
    assert!(loud > 0.3, "loud energy {loud}");
    assert!((quiet - loud).abs() / loud < 0.15, "quiet {quiet} vs loud {loud}");
}

#[test]
fn chunking_does_not_matter() {
    let mut song = SyntheticSong::new(RATE);
    let mut audio = vec![0.0; 2 * RATE as usize];
    song.fill(&mut audio);
    let mut whole = Analyzer::new(&AnalysisConfig::default(), RATE);
    whole.push_interleaved(&audio, 2);
    let a = whole.update(1.0).clone();
    let mut pieces = Analyzer::new(&AnalysisConfig::default(), RATE);
    for chunk in audio.chunks(777) {
        pieces.push_interleaved(chunk, 2);
    }
    let b = pieces.update(1.0).clone();
    assert_eq!(a, b);
}

#[test]
fn mono_and_surround_inputs_work() {
    let s = sine(300.0, 0.5, 1.0, 0.0);
    let mut mono = Analyzer::new(&AnalysisConfig::default(), RATE);
    mono.push_interleaved(&s, 1);
    let m = mono.update(1.0).clone();
    let surround: Vec<f32> = s.iter().flat_map(|&x| [x; 6]).collect();
    let mut six = Analyzer::new(&AnalysisConfig::default(), RATE);
    six.push_interleaved(&surround, 6);
    let f = six.update(1.0).clone();
    assert_eq!(m.spectrum_left, m.spectrum_right);
    let (pm, pf) = (argmax(&m.spectrum), argmax(&f.spectrum));
    assert_eq!(pm, pf);
    assert!((m.spectrum[pm] - f.spectrum[pf]).abs() < 0.02);
}

#[test]
fn config_and_rate_changes_are_safe() {
    let mut a = Analyzer::new(&AnalysisConfig::default(), 44_100);
    let s = sine(1_000.0, 0.5, 0.5, 0.0);
    a.push_interleaved(&s, 1);
    a.update(0.5);
    for fft_size in [256, 1000, 16_384, 1 << 20] {
        let cfg =
            AnalysisConfig { fft_size, min_freq: -5.0, max_freq: f32::NAN, ..AnalysisConfig::default() };
        a.set_config(&cfg);
        a.push_interleaved(&s, 1);
        assert!(a.update(0.1).is_well_formed());
    }
    for rate in [8_000, 96_000, 192_000, 0] {
        a.set_sample_rate(rate);
        a.push_interleaved(&s, 1);
        assert!(a.update(0.1).is_well_formed());
    }
    a.reset();
    assert_eq!(a.frame().sequence, 0);
}

#[test]
fn beatless_music_has_no_tempo() {
    // A chord pad swelling at 0.25 Hz with slow chord changes: periodic, but no beats.
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let secs = 30.0;
    let n = (secs * RATE as f32) as usize;
    let chords = [[220.0, 261.6, 329.6], [174.6, 220.0, 261.6], [130.8, 164.8, 196.0], [196.0, 246.9, 293.7]];
    let pad: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let chord = chords[((t / 4.0) as usize) % 4];
            let swell = 0.6 + 0.4 * (TAU * 0.25 * t).sin();
            swell * chord.iter().map(|f| (TAU * f * t).sin()).sum::<f32>() * 0.1
        })
        .collect();
    let f = run(&mut a, &interleave(&pad, &pad), 60.0);
    assert_eq!(f.features.bpm, 0.0, "tempo {} from a beatless pad", f.features.bpm);
    // The chords switch abruptly every 4 s; those switches are real onsets
    // and may register, but never more than one per change.
    assert!(f.features.beat_count <= 8, "{} beats in a pad", f.features.beat_count);
}

#[test]
fn balance_and_channel_energy_follow_a_panned_sound() {
    let cfg = AnalysisConfig::default();
    let s = sine(440.0, 0.5, 1.0, 0.0);
    let silent = vec![0.0; s.len()];
    for (l, r, want) in [(&s, &silent, -1.0f32), (&silent, &s, 1.0), (&s, &s, 0.0)] {
        let mut a = Analyzer::new(&cfg, RATE);
        let f = run(&mut a, &interleave(l, r), 60.0).features;
        assert!((f.balance - want).abs() < 0.05, "want {want}, balance {}", f.balance);
        assert!(f.width < 0.05, "a single sound is not wide: {}", f.width);
        // One channel alone is at least as loud as the mono mix of it.
        let (on, off) =
            if want < 0.0 { (f.energy_left, f.energy_right) } else { (f.energy_right, f.energy_left) };
        if want != 0.0 {
            assert!(on > 0.01 && on >= f.energy && off < 1e-3, "{on} / {off}, mono {}", f.energy);
        } else {
            assert!((f.energy_left - f.energy_right).abs() < 1e-4 && (f.energy - f.energy_left).abs() < 0.05);
        }
    }
}

#[test]
fn balance_swings_with_a_sound_alternating_between_the_ears() {
    // Plucks alternating left and right every 250 ms, as in a ping-pong
    // intro; sampled at the end of each pluck's first 150 ms.
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let pluck = sine(660.0, 0.5, 0.25, 0.0);
    let quiet = vec![0.0; pluck.len()];
    let mut seen = Vec::new();
    for i in 0..8 {
        let (l, r) = if i % 2 == 0 { (&pluck, &quiet) } else { (&quiet, &pluck) };
        let stereo = interleave(l, r);
        let (head, tail) = stereo.split_at((0.15 * RATE as f32) as usize * 2);
        seen.push(run(&mut a, head, 60.0).features.balance);
        run(&mut a, tail, 60.0);
    }
    for (i, b) in seen.iter().enumerate().skip(1) {
        let want = if i % 2 == 0 { -1.0 } else { 1.0 };
        assert!((b - want).abs() < 0.1, "pluck {i}: balance {b}, want {want} ({seen:?})");
    }
}

#[test]
fn width_rises_for_unrelated_channels_and_balance_rests_in_silence() {
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let (l, r) = (sine(440.0, 0.4, 1.0, 0.0), sine(587.0, 0.4, 1.0, 0.0));
    let f = run(&mut a, &interleave(&l, &r), 60.0).features;
    assert!(f.width > 0.8, "width {}", f.width);
    assert!(f.balance.abs() < 0.05, "balance {}", f.balance);
    // A left-only sound, then silence: the balance returns to the centre.
    run(&mut a, &interleave(&l, &vec![0.0; l.len()]), 60.0);
    let f = run(&mut a, &vec![0.0; RATE as usize * 2], 60.0).features;
    assert!(f.balance.abs() < 0.01 && f.width < 0.01, "silence: {} / {}", f.balance, f.width);
}

#[test]
fn mono_input_is_centred() {
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let f = run_mono(&mut a, &sine(220.0, 0.5, 1.0, 0.0));
    assert!(f.balance.abs() < 1e-3 && f.width < 1e-3, "{} / {}", f.balance, f.width);
    assert!((f.energy_left - f.energy_right).abs() < 1e-4);
}

fn run_mono(a: &mut Analyzer, mono: &[f32]) -> sonolux_core::audio::AudioFeatures {
    for chunk in mono.chunks(800) {
        a.push_interleaved(chunk, 1);
        a.update(chunk.len() as f32 / RATE as f32);
    }
    a.frame().features
}

/// Mean time from the start of a sound (a bass note and a hiss) to the first
/// 60 fps frame where the spectrum at 60 Hz, `bass` and `treble` have risen
/// halfway: the frame wait (8 ms on average) plus the analysis. A symmetric
/// 4096-sample Hann window with 30 ms of rise smoothing took about 50, 34 and
/// 32 ms.
#[test]
fn sounds_show_within_a_frame_or_two() {
    let cfg = AnalysisConfig::default();
    let fps = 60.0;
    let tick = (RATE as f32 / fps) as usize;
    let mut a = Analyzer::new(&cfg, RATE);
    let pos = hz_to_bin_position(60.0, cfg.min_freq, cfg.max_freq);
    let bin = (pos * SPECTRUM_BINS as f32) as usize;
    // 20 bursts of 300 ms, 1.1 s apart, each starting at a different point
    // within a frame.
    let onsets: Vec<usize> =
        (0..20).map(|k| RATE as usize * 2 + k * (RATE as usize * 11 / 10) + k * 37 % tick).collect();
    let total = onsets[19] + RATE as usize;
    let burst = RATE as usize * 3 / 10;
    let sample = |i: usize| -> f32 {
        let floor = 0.002 * (TAU * 440.0 * i as f32 / RATE as f32).sin();
        match onsets.iter().find(|&&o| i >= o && i < o + burst) {
            Some(&o) => {
                let t = (i - o) as f32 / RATE as f32;
                // A bass note and a hiss (hi-hat-like noise from a hash).
                let mut h = i as u32 ^ 0x9e37_79b9;
                h ^= h >> 16;
                h = h.wrapping_mul(0x7feb_352d);
                h ^= h >> 15;
                h = h.wrapping_mul(0x846c_a68b);
                h ^= h >> 16;
                let noise = (h >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
                floor + 0.25 * (TAU * 60.0 * t).sin() + 0.1 * noise
            }
            None => floor,
        }
    };
    let mut frames: Vec<(usize, [f32; 3])> = Vec::new();
    let mut i = 0;
    while i + tick <= total {
        let chunk: Vec<f32> = (i..i + tick).flat_map(|k| [sample(k), sample(k)]).collect();
        a.push_interleaved(&chunk, 2);
        let f = a.update(1.0 / fps);
        i += tick;
        frames.push((i, [f.spectrum[bin], f.features.bass, f.features.treble]));
    }
    // Broadband hiss fills the long window's power more slowly than a tone.
    for (k, (name, limit)) in
        [("spectrum at 60 Hz", 25.0), ("bass", 25.0), ("treble", 30.0)].iter().enumerate()
    {
        let mut total_ms = 0.0;
        for &o in &onsets {
            let before = frames.iter().rev().find(|f| f.0 <= o).map_or(0.0, |f| f.1[k]);
            let plateau = frames.iter().find(|f| f.0 >= o + RATE as usize / 4).map_or(0.0, |f| f.1[k]);
            assert!(plateau > before + 0.05, "{name}: no rise ({before} -> {plateau})");
            let half = before + 0.5 * (plateau - before);
            let shown = frames.iter().find(|f| f.0 > o && f.1[k] >= half).expect("rises").0;
            total_ms += (shown - o) as f32 / RATE as f32 * 1000.0;
        }
        let mean = total_ms / onsets.len() as f32;
        assert!(mean < *limit, "{name}: shows {mean:.1} ms after the sound starts");
    }
}

#[test]
fn low_latency_window_shape() {
    use super::spectrum::low_latency_window;
    let w = low_latency_window(8192, 512);
    assert_eq!(w.len(), 8192);
    assert!(w[0] < 1e-6 && w[8191] < 0.001, "tapers at both ends");
    let peak = w.iter().cloned().enumerate().fold((0, 0.0f32), |a, (i, v)| if v > a.1 { (i, v) } else { a });
    assert!((7670..=7690).contains(&peak.0) && peak.1 > 0.999, "{peak:?}");
    // The newest quarter carries far more weight than with a Hann window.
    let recent: f32 = w[6144..].iter().sum::<f32>() / w.iter().sum::<f32>();
    assert!(recent > 0.35, "{recent}");
    // Degenerate sizes do not panic and stay finite.
    for (n, fall) in [(0, 0), (1, 0), (1, 5), (2, 0), (2, 100), (64, 64), (64, 1000)] {
        let w = low_latency_window(n, fall);
        assert_eq!(w.len(), n);
        assert!(w.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)), "{n} {fall}: {w:?}");
    }
}
