//! Tests for the drum and note detectors and the noise level, on
//! synthetic material whose hits and notes are known.

use std::f32::consts::TAU;

use sonolux_core::audio::bin_position_to_hz;
use sonolux_core::config::AnalysisConfig;

use super::tests::{interleave, RATE};
use super::Analyzer;
use crate::synth::SyntheticSong;

/// Rising edges of the kick, snare and hi-hat pulses (seconds), from
/// interleaved stereo fed at 100 updates a second.
fn drum_hits(stereo: &[f32]) -> [Vec<f32>; 3] {
    let per = RATE as usize / 100;
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    let mut found: [Vec<f32>; 3] = Default::default();
    let mut prev = [0.0f32; 3];
    for (n, chunk) in stereo.chunks_exact(per * 2).enumerate() {
        a.push_interleaved(chunk, 2);
        let f = a.update(0.01).features;
        let now = [f.kick, f.snare, f.hat];
        for k in 0..3 {
            if now[k] > prev[k] + 0.2 {
                found[k].push((n + 1) as f32 * 0.01);
            }
        }
        prev = now;
    }
    found
}

/// Share of `truth` found in `got`, and share of `got` that is in `truth`
/// or `also` (from 10 ms before to 50 ms after), counting from `from` s.
fn recall_precision(got: &[f32], truth: &[f32], also: &[f32], from: f32) -> (f32, f32) {
    let near = |g: f32, t: f32| g - t >= -0.01 && g - t <= 0.05;
    let truth: Vec<f32> = truth.iter().copied().filter(|&t| t >= from).collect();
    let got: Vec<f32> = got.iter().copied().filter(|&t| t >= from).collect();
    let recalled = truth.iter().filter(|&&t| got.iter().any(|&g| near(g, t))).count();
    let real = got.iter().filter(|&&g| truth.iter().chain(also).any(|&t| near(g, t))).count();
    (recalled as f32 / truth.len().max(1) as f32, real as f32 / got.len().max(1) as f32)
}

/// Deterministic white noise, roughly unit variance.
fn white(i: usize, salt: u32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x9e37_79b9) ^ salt;
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    ((h >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 3.46
}

/// High-passed noise: the noise minus a one-pole low-pass at `cutoff` Hz.
fn high_passed_noise(len: usize, cutoff: f32, salt: u32) -> Vec<f32> {
    let a = (-TAU * cutoff / RATE as f32).exp();
    let mut lp = 0.0;
    (0..len)
        .map(|i| {
            let x = white(i, salt);
            lp = (1.0 - a) * x + a * lp;
            x - lp
        })
        .collect()
}

/// A drum loop like `tools/gen_test_song.py`'s groove: 120 BPM, a kick with
/// a click on every beat, a snare (noise and a 185 Hz tone) on beats 2 and
/// 4, closed hi-hats on the eighths, a bass note on each off-beat and a
/// quiet chord, all at known times, are told apart.
#[test]
fn drums_are_told_apart_in_a_drum_loop() {
    let mono = drum_loop(true);
    let beats: Vec<f32> = (0..24).map(|k| k as f32 * 0.5).collect();
    let found = drum_hits(&interleave(&mono, &mono));
    let snares: Vec<f32> = beats.iter().copied().skip(1).step_by(2).collect();
    let hats: Vec<f32> = beats.iter().flat_map(|&b| [b, b + 0.25]).collect();
    let bass_notes: Vec<f32> = beats.iter().map(|&b| b + 0.25).collect();
    for (k, (name, truth, also)) in
        [("kick", &beats, &bass_notes), ("snare", &snares, &Vec::new()), ("hat", &hats, &Vec::new())]
            .iter()
            .enumerate()
    {
        let (recall, precision) = recall_precision(&found[k], truth, also, 1.0);
        assert!(recall >= 0.9 && precision >= 0.9, "{name}: recall {recall:.2}, precision {precision:.2}");
    }
}

/// Twelve seconds of the loop described at
/// [`drums_are_told_apart_in_a_drum_loop`], mono; with `bass`, the off-beat
/// bass notes and the quiet chord too.
fn drum_loop(bass: bool) -> Vec<f32> {
    let secs = 12.0f32;
    let len = (secs * RATE as f32) as usize;
    let mut mono = vec![0.0f32; len];
    let mut add = |start: f32, sig: &[f32], gain: f32| {
        let i0 = (start * RATE as f32) as usize;
        for (k, &v) in sig.iter().enumerate() {
            if let Some(m) = mono.get_mut(i0 + k) {
                *m += gain * v;
            }
        }
    };
    let t_of = |k: usize| k as f32 / RATE as f32;
    let kick: Vec<f32> = {
        let click = high_passed_noise(RATE as usize * 45 / 100, 20.0, 1);
        let mut phase = 0.0f32;
        (0..RATE as usize * 45 / 100)
            .map(|k| {
                let t = t_of(k);
                phase += TAU * (45.0 + 95.0 * (-t * 28.0).exp()) / RATE as f32;
                phase.sin() * (-t * 9.0).exp() + click[k] * (-t * 300.0).exp() * 0.3
            })
            .collect()
    };
    let snare: Vec<f32> = high_passed_noise(RATE as usize * 3 / 10, 1500.0, 2)
        .iter()
        .enumerate()
        .map(|(k, &n)| {
            let t = t_of(k);
            (n * 0.7 + (TAU * 185.0 * t).sin() * (-t * 30.0).exp() * 0.6) * (-t * 16.0).exp()
        })
        .collect();
    let hat: Vec<f32> = high_passed_noise(RATE as usize * 6 / 100, 7000.0, 3)
        .iter()
        .enumerate()
        .map(|(k, &n)| n * (-t_of(k) * 70.0).exp())
        .collect();
    let bass_note: Vec<f32> = (0..RATE as usize / 4)
        .map(|k| {
            let t = t_of(k);
            (TAU * 55.0 * t).sin() * (t / 0.005).min(1.0) * (-t * 5.0).exp()
        })
        .collect();
    for k in 0..24 {
        let b = k as f32 * 0.5;
        add(b, &kick, 0.85);
        if k % 2 == 1 {
            add(b, &snare, 0.38);
        }
        add(b, &hat, 0.15);
        add(b + 0.25, &hat, 0.22);
        if bass {
            add(b + 0.25, &bass_note, 0.5);
        }
    }
    if bass {
        for (i, m) in mono.iter_mut().enumerate() {
            let t = t_of(i);
            *m += 0.03 * [220.0, 277.2, 329.6].iter().map(|f| (TAU * f * t).sin()).sum::<f32>();
        }
    }
    mono
}

/// In the built-in song's groove and drop, kicks, claps and hi-hats are
/// found within 10 ms before to 50 ms after the real ones, and kicks find
/// nothing but kicks and the off-beat bass notes (down to 33 Hz, which the
/// module allows). The drumless breakdown gives (almost) no kicks or claps.
/// Hats are scored in the groove and drop only: the breakdown's bright
/// arpeggio plucks count as hats, and the build-up's noise riser hides
/// them.
#[test]
fn drums_are_found_in_the_synthetic_song() {
    let mut song = SyntheticSong::new(RATE);
    // The intro (0-8 s), groove (8-24 s), breakdown (24-32 s), build-up
    // (32-40 s, hats only) and the start of the drop (from 40 s).
    let mut stereo = vec![0.0f32; RATE as usize * 46 * 2];
    song.fill(&mut stereo);
    let found = drum_hits(&stereo);
    let beat = 0.5f32;
    let kick_on = |t: f32| (8.0..24.0).contains(&t) || t >= 40.0;
    let in_groove_or_drop = |t: f32| (9.0..24.0).contains(&t) || t >= 40.0;
    let kicks: Vec<f32> = (0..92).map(|k| k as f32 * beat).filter(|&t| kick_on(t)).collect();
    let claps: Vec<f32> = kicks.iter().copied().filter(|&t| (t / beat).round() as i32 % 2 == 1).collect();
    let hats: Vec<f32> = (0..184).map(|k| k as f32 * beat / 2.0).filter(|&t| kick_on(t)).collect();
    let bass: Vec<f32> = kicks.iter().map(|&t| t + beat / 2.0).collect();
    // Scored from 9 s, once the detectors have heard a bar of drums.
    let (recall, precision) = recall_precision(&found[0], &kicks, &bass, 9.0);
    assert!(recall >= 0.9 && precision >= 0.9, "kick: recall {recall:.2}, precision {precision:.2}");
    let (recall, precision) = recall_precision(&found[1], &claps, &[], 9.0);
    assert!(recall >= 0.9 && precision >= 0.9, "snare: recall {recall:.2}, precision {precision:.2}");
    let hats_found: Vec<f32> = found[2].iter().copied().filter(|&t| in_groove_or_drop(t)).collect();
    let (recall, precision) = recall_precision(&hats_found, &hats, &[], 9.0);
    assert!(recall >= 0.9 && precision >= 0.9, "hat: recall {recall:.2}, precision {precision:.2}");
    for (k, name) in ["kick", "snare"].iter().enumerate() {
        let n = found[k].iter().filter(|&&g| (24.3..32.0).contains(&g)).count();
        assert!(n <= 2, "{name}: {n} hits in the drumless breakdown");
    }
}

/// A plucked note: a sawtooth plus a sine, darkened by a one-pole
/// low-pass, decaying like a piano or a pluck.
fn pluck(midi: f32, secs: f32) -> Vec<f32> {
    let hz = 440.0 * 2f32.powf((midi - 69.0) / 12.0);
    let a = (-TAU * 2500.0 / RATE as f32).exp();
    let mut lp = 0.0;
    (0..(secs * RATE as f32) as usize)
        .map(|k| {
            let t = k as f32 / RATE as f32;
            let saw = 2.0 * (hz * t).fract() - 1.0;
            let x = 0.6 * saw + (TAU * hz * t).sin();
            lp = (1.0 - a) * x + a * lp;
            lp * (-t * 7.0).exp()
        })
        .collect()
}

/// Feature trajectory at 100 updates a second: (time, note, note_pitch,
/// noise) after each update.
fn note_track(mono: &[f32]) -> Vec<(f32, f32, f32, f32)> {
    let per = RATE as usize / 100;
    let stereo = interleave(mono, mono);
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    stereo
        .chunks_exact(per * 2)
        .enumerate()
        .map(|(n, chunk)| {
            a.push_interleaved(chunk, 2);
            let f = a.update(0.01).features;
            ((n + 1) as f32 * 0.01, f.note, f.note_pitch, f.noise)
        })
        .collect()
}

/// Times and pitches (Hz) of the note pulse's rising edges.
fn note_hits(track: &[(f32, f32, f32, f32)]) -> Vec<(f32, f32)> {
    let cfg = AnalysisConfig::default();
    let mut prev = 0.0;
    let mut hits = Vec::new();
    for &(t, note, pitch, _) in track {
        if note > prev + 0.2 {
            hits.push((t, bin_position_to_hz(pitch, cfg.min_freq, cfg.max_freq)));
        }
        prev = note;
    }
    hits
}

/// An arpeggio of plucked notes over a soft pad (as in a piano passage) is
/// found note by note, within 10 ms before to 50 ms after each note, with
/// its pitch mostly within two semitones (the ~43 ms window has ~23 Hz
/// bins, and a note's partials overlap the previous note's: close enough to
/// place a note on screen), and the pad alone gives no notes.
#[test]
fn notes_of_an_arpeggio_over_a_pad_are_found_with_their_pitch() {
    let secs = 10.0f32;
    let len = (secs * RATE as f32) as usize;
    let mut mono: Vec<f32> = (0..len)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            // A pad fading in over 1.5 s (A minor, no attack).
            0.05 * (t / 1.5).min(1.0) * [220.0, 261.6, 329.6].iter().map(|f| (TAU * f * t).sin()).sum::<f32>()
        })
        .collect();
    // From 2 s: a note every 125 ms, cycling through four chord tones.
    let tones = [69.0, 72.0, 76.0, 79.0];
    let mut truth = Vec::new();
    for k in 0..64 {
        let start = 2.0 + k as f32 * 0.125;
        let midi = tones[k % 4];
        truth.push((start, midi));
        let i0 = (start * RATE as f32) as usize;
        for (j, v) in pluck(midi, 0.25).iter().enumerate() {
            if let Some(m) = mono.get_mut(i0 + j) {
                *m += 0.25 * v;
            }
        }
    }
    let hits = note_hits(&note_track(&mono));
    assert!(hits.iter().all(|&(t, _)| t >= 2.0), "the pad alone gave notes: {hits:?}");
    let near = |g: f32, t: f32| g - t >= -0.01 && g - t <= 0.05;
    let scored: Vec<(f32, f32)> = truth.iter().copied().filter(|&(t, _)| t >= 2.5).collect();
    let found: Vec<(f32, f32, f32)> = scored
        .iter()
        .filter_map(|&(t, midi)| hits.iter().find(|&&(g, _)| near(g, t)).map(|&(_, hz)| (t, midi, hz)))
        .collect();
    let recall = found.len() as f32 / scored.len() as f32;
    let real = hits.iter().filter(|&&(g, _)| truth.iter().any(|&(t, _)| near(g, t))).count();
    let precision = real as f32 / hits.len().max(1) as f32;
    assert!(recall >= 0.8 && precision >= 0.9, "recall {recall:.2}, precision {precision:.2}");
    let in_tune = found
        .iter()
        .filter(|&&(_, midi, hz)| (69.0 + 12.0 * (hz / 440.0).log2() - midi).abs() <= 2.0)
        .count();
    assert!(
        in_tune as f32 >= 0.8 * found.len() as f32,
        "{in_tune}/{} notes within two semitones",
        found.len()
    );
}

/// Drums alone give (almost) no notes, and their noise barely moves the
/// noise level; a riser (high-passed noise swelling over four seconds, as
/// before a drop) raises it, and gives no notes either.
#[test]
fn drums_and_a_riser_are_not_notes_and_only_the_riser_is_noise() {
    let drums = note_track(&drum_loop(false));
    let notes = note_hits(&drums).iter().filter(|&&(t, _)| t >= 1.0).count();
    assert!(notes <= 3, "{notes} notes in 11 s of drums");
    let loudest = drums.iter().filter(|s| s.0 >= 1.0).map(|s| s.3).fold(0.0f32, f32::max);
    assert!(loudest < 0.35, "drums alone raised the noise level to {loudest:.2}");

    let secs = 6.0f32;
    let noise = high_passed_noise((secs * RATE as f32) as usize, 300.0, 9);
    let riser: Vec<f32> = noise
        .iter()
        .enumerate()
        .map(|(i, &n)| {
            let t = i as f32 / RATE as f32;
            // Silent for 1 s, then swelling over 4 s, then held.
            0.3 * n * ((t - 1.0) / 4.0).clamp(0.0, 1.0).powi(2)
        })
        .collect();
    let track = note_track(&riser);
    let hits = note_hits(&track);
    assert!(hits.len() <= 2, "{} notes in a riser: {hits:?}", hits.len());
    let at = |secs: f32| track.iter().find(|s| s.0 >= secs).map_or(0.0, |s| s.3);
    assert!(at(2.0) < at(4.0) && at(4.0) < at(5.5), "noise level does not build with the riser");
    assert!(at(5.5) > 0.6, "noise level {:.2} at the end of the riser", at(5.5));
}

/// Every note makes the note pulse jump, also a soft note right after a
/// loud one (presets find notes by such jumps): a loud note, then three
/// soft ones 125 ms apart, each found.
#[test]
fn a_soft_note_right_after_a_loud_one_still_jumps() {
    let secs = 4.0f32;
    // A quiet pad keeps the noise gate open, as music would.
    let mut mono: Vec<f32> = (0..(secs * RATE as f32) as usize)
        .map(|i| 0.03 * (TAU * 220.0 * i as f32 / RATE as f32).sin())
        .collect();
    let notes = [(2.0f32, 69.0f32, 0.5f32), (2.125, 72.0, 0.12), (2.25, 76.0, 0.12), (2.375, 79.0, 0.12)];
    for &(start, midi, gain) in &notes {
        let i0 = (start * RATE as f32) as usize;
        for (j, v) in pluck(midi, 0.3).iter().enumerate() {
            if let Some(m) = mono.get_mut(i0 + j) {
                *m += gain * v;
            }
        }
    }
    let hits = note_hits(&note_track(&mono));
    for &(start, _, _) in &notes {
        assert!(
            hits.iter().any(|&(t, _)| t - start >= -0.01 && t - start <= 0.05),
            "no jump for the note at {start} s: {hits:?}"
        );
    }
}

/// The pulse after a hit is at least `HIT_JUMP` above the one it replaces
/// (up to 1) and keeps louder hits higher.
#[test]
fn a_hit_always_raises_its_pulse() {
    use super::drums::{pulse_at_hit, HIT_JUMP};
    for &before in &[0.0f32, 0.3, 0.6, 0.66, 0.9, 1.0] {
        for &accent in &[0.0f32, 0.5, 1.0] {
            let after = pulse_at_hit(before, accent);
            assert!(after <= 1.0 && after >= 0.4 + 0.6 * accent - 1e-6);
            assert!(after >= (before + HIT_JUMP).min(1.0) - 1e-6, "{before} -> {after}");
        }
    }
    assert!(pulse_at_hit(0.0, 1.0) > pulse_at_hit(0.0, 0.0));
}

/// At 30 frames a second, a steady run of notes 125 ms apart (so that each
/// note barely clears the detector's adaptive bar) makes the note pulse jump
/// by more than 0.2 from one frame to the next at nearly every note found,
/// wherever the frames fall between the notes.
#[test]
fn notes_jump_between_frames_at_30_fps() {
    let secs = 8.0f32;
    let mut mono: Vec<f32> = (0..(secs * RATE as f32) as usize)
        .map(|i| 0.03 * (TAU * 220.0 * i as f32 / RATE as f32).sin())
        .collect();
    let mut starts = Vec::new();
    for k in 0..48 {
        let start = 1.5 + k as f32 * 0.125;
        starts.push(start);
        let i0 = (start * RATE as f32) as usize;
        let gain = 0.25;
        for (j, v) in pluck([69.0, 72.0, 76.0, 79.0][k % 4], 0.25).iter().enumerate() {
            if let Some(m) = mono.get_mut(i0 + j) {
                *m += gain * v;
            }
        }
    }
    let stereo = interleave(&mono, &mono);
    // Frames 1/30 s apart, offset from the notes by a third of a frame.
    let per = (RATE as f32 / 30.0) as usize;
    let mut a = Analyzer::new(&AnalysisConfig::default(), RATE);
    a.push_interleaved(&stereo[..per / 3 * 2], 2);
    let mut prev = 0.0f32;
    let mut jumps = Vec::new();
    for (n, chunk) in stereo[per / 3 * 2..].chunks_exact(per * 2).enumerate() {
        a.push_interleaved(chunk, 2);
        let note = a.update(1.0 / 30.0).features.note;
        let t = (per / 3 + (n + 1) * per) as f32 / RATE as f32;
        if note > prev + 0.2 {
            jumps.push(t);
        }
        prev = note;
    }
    // The analyzer's own note count over the scored run, from 10 ms steps.
    let hits = note_hits(&note_track(&mono));
    let scored = |t: f32| (3.0..7.5).contains(&t);
    let detected = starts
        .iter()
        .filter(|&&s| scored(s) && hits.iter().any(|&(t, _)| t - s >= -0.01 && t - s <= 0.05))
        .count();
    let jumped = starts
        .iter()
        .filter(|&&s| scored(s) && jumps.iter().any(|&t| t - s >= -0.01 && t - s <= 0.07))
        .count();
    assert!(detected >= 20, "only {detected} notes detected");
    assert!(
        jumped as f32 >= 0.95 * detected as f32,
        "{jumped} of {detected} detected notes jumped between 30 fps frames"
    );
}
