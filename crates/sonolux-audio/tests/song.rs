//! Integration test on the synthetic test song (`python3 tools/gen_test_song.py`).
//!
//! The song's structure is known (120 BPM; intro 0-6 s, groove 6-22,
//! breakdown 22-30, drop 30-42, digital silence 42-45, outro 45-50), so the
//! analysis can be checked against ground truth. Skipped with a message when
//! the file has not been generated.

#![cfg(feature = "file")]

use std::path::PathBuf;

use sonolux_audio::{decode_file, Analyzer};
use sonolux_core::config::AnalysisConfig;

/// One analysed tick.
#[derive(Debug, Clone, Copy)]
struct Tick {
    t: f64,
    energy: f32,
    bass: f32,
    low_mid: f32,
    mid: f32,
    high_mid: f32,
    treble: f32,
    beat_count: u32,
    bpm: f32,
    silence: f32,
    music_time: f64,
    onset: f32,
}

fn song_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/out/test-song.wav")
}

/// Run the song through the analyzer at `fps` ticks per second.
fn analyse(fps: f64) -> Option<Vec<Tick>> {
    analyse_with_lead_in(fps, 0.0)
}

/// Like [`analyse`], with `lead_in` seconds of digital silence before the
/// song (capture running before the music starts). Tick times are song times.
fn analyse_with_lead_in(fps: f64, lead_in: f64) -> Option<Vec<Tick>> {
    let path = song_path();
    if !path.exists() {
        // CI generates the song first: there a missing song is a failure,
        // not a silently skipped regression test.
        assert!(
            std::env::var_os("CI").is_none(),
            "{} missing in CI; run `python3 tools/gen_test_song.py` before `cargo test`",
            path.display()
        );
        eprintln!("SKIPPED: {} missing; run `python3 tools/gen_test_song.py`", path.display());
        return None;
    }
    let mut audio = decode_file(&path).expect("decode test song");
    let silence = (lead_in * f64::from(audio.sample_rate)) as usize * audio.channels as usize;
    audio.samples.splice(0..0, std::iter::repeat_n(0.0, silence));
    let ch = audio.channels as usize;
    let rate = audio.sample_rate as f64;
    let mut analyzer = Analyzer::new(&AnalysisConfig::default(), audio.sample_rate);
    let frames = audio.samples.len() / ch;
    let mut pushed = 0usize;
    let mut ticks = Vec::new();
    let mut tick = 0u64;
    loop {
        tick += 1;
        let t = tick as f64 / fps;
        let target = ((t * rate) as usize).min(frames);
        analyzer.push_interleaved(&audio.samples[pushed * ch..target * ch], audio.channels);
        pushed = target;
        let f = analyzer.update((1.0 / fps) as f32).features;
        ticks.push(Tick {
            t: t - lead_in,
            energy: f.energy,
            bass: f.bass,
            low_mid: f.low_mid,
            mid: f.mid,
            high_mid: f.high_mid,
            treble: f.treble,
            beat_count: f.beat_count,
            bpm: f.bpm,
            silence: f.silence,
            music_time: f.music_time,
            onset: f.onset,
        });
        if target >= frames {
            break;
        }
    }
    Some(ticks)
}

fn in_range(ticks: &[Tick], a: f64, b: f64) -> impl Iterator<Item = &Tick> {
    ticks.iter().filter(move |t| t.t >= a && t.t < b)
}

fn mean(ticks: &[Tick], a: f64, b: f64, f: impl Fn(&Tick) -> f32) -> f32 {
    let v: Vec<f32> = in_range(ticks, a, b).map(f).collect();
    v.iter().sum::<f32>() / v.len().max(1) as f32
}

/// Times (s) at which a new beat was reported.
fn beat_times(ticks: &[Tick]) -> Vec<f64> {
    ticks.windows(2).filter(|w| w[1].beat_count != w[0].beat_count).map(|w| w[1].t).collect()
}

fn kicks(a: f64, b: f64) -> Vec<f64> {
    (0..).map(|i| a + 0.5 * i as f64).take_while(|&t| t < b).collect()
}

/// (recall, mean latency) of beats against kicks within ±tol.
fn recall(beats: &[f64], kicks: &[f64], tol: f64) -> (f64, f64) {
    let mut hit = 0;
    let mut lat = 0.0;
    for &k in kicks {
        if let Some(b) = beats.iter().find(|&&b| (b - k).abs() <= tol) {
            hit += 1;
            lat += b - k;
        }
    }
    (hit as f64 / kicks.len() as f64, lat / hit.max(1) as f64)
}

fn rate_between(ticks: &[Tick], a: f64, b: f64) -> f64 {
    let first = in_range(ticks, a, b).next().expect("ticks");
    let last = in_range(ticks, a, b).last().expect("ticks");
    (last.music_time - first.music_time) / (last.t - first.t)
}

const SECTIONS: [(&str, f64, f64); 6] = [
    ("intro", 0.0, 6.0),
    ("groove", 6.0, 22.0),
    ("breakdown", 22.0, 30.0),
    ("drop", 30.0, 42.0),
    ("silence", 42.0, 45.0),
    ("outro", 45.0, 50.0),
];

#[test]
fn test_song_analysis() {
    let Some(ticks) = analyse(60.0) else { return };
    let beats = beat_times(&ticks);

    eprintln!("section      energy  bass  lowm   mid  himd  treb  onset  rate  beats/s  bpm(min..max)");
    for (name, a, b) in SECTIONS {
        let n_beats = beats.iter().filter(|&&t| t >= a && t < b).count();
        let bpms: Vec<f32> = in_range(&ticks, a, b).map(|t| t.bpm).collect();
        let (bmin, bmax) = bpms.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
        eprintln!(
            "{name:<10} {:7.3} {:5.2} {:5.2} {:5.2} {:5.2} {:5.2} {:6.2} {:5.2} {:8.2}  {bmin:.1}..{bmax:.1}",
            mean(&ticks, a, b, |t| t.energy),
            mean(&ticks, a, b, |t| t.bass),
            mean(&ticks, a, b, |t| t.low_mid),
            mean(&ticks, a, b, |t| t.mid),
            mean(&ticks, a, b, |t| t.high_mid),
            mean(&ticks, a, b, |t| t.treble),
            mean(&ticks, a, b, |t| t.onset),
            rate_between(&ticks, a, b),
            n_beats as f64 / (b - a),
        );
    }

    // Energy ordering.
    let e = |a, b| mean(&ticks, a, b, |t| t.energy);
    let (intro, groove, breakdown, drop) = (e(0.0, 6.0), e(6.0, 22.0), e(22.0, 30.0), e(30.0, 42.0));
    assert!(
        drop > groove && groove > breakdown && breakdown > intro,
        "energy order {intro} {groove} {breakdown} {drop}"
    );

    // Beats: recall at kicks, few false positives where there is no kick.
    let tol = 0.060;
    let groove_kicks = kicks(6.0, 22.0);
    let drop_kicks = kicks(30.0, 42.0);
    let (rg, lg) = recall(&beats, &groove_kicks, tol);
    let (rd, ld) = recall(&beats, &drop_kicks, tol);
    let all_kicks: Vec<f64> = groove_kicks.iter().chain(&drop_kicks).cloned().collect();
    let extra_in_music = beats
        .iter()
        .filter(|&&b| (6.0..22.0).contains(&b) || (30.0..42.0).contains(&b))
        .filter(|&&b| all_kicks.iter().all(|k| (b - k).abs() > tol))
        .count();
    let fp_intro = beats.iter().filter(|&&b| b < 6.0).count();
    let fp_breakdown = beats.iter().filter(|&&b| (22.2..30.0).contains(&b)).count();
    eprintln!(
        "beats: groove recall {:.0}% (latency {:.0} ms), drop recall {:.0}% (latency {:.0} ms), \
         off-kick beats in groove+drop {extra_in_music}, intro {fp_intro}, breakdown {fp_breakdown}",
        rg * 100.0,
        lg * 1000.0,
        rd * 100.0,
        ld * 1000.0
    );
    let missed: Vec<f64> =
        all_kicks.iter().filter(|&&k| beats.iter().all(|b| (b - k).abs() > tol)).cloned().collect();
    let off_kick: Vec<f64> = beats
        .iter()
        .filter(|&&b| (6.0..22.0).contains(&b) || (30.0..42.0).contains(&b))
        .filter(|&&b| all_kicks.iter().all(|k| (b - k).abs() > tol))
        .cloned()
        .collect();
    eprintln!("missed kicks at {missed:?}; off-kick beats at {off_kick:.2?}");
    assert!(rg >= 0.9 && rd >= 0.9, "beat recall groove {rg} drop {rd}");
    assert!(fp_intro <= 2 && fp_breakdown <= 3, "false beats: intro {fp_intro}, breakdown {fp_breakdown}");

    // Tempo during groove (after a few seconds to lock on) and drop.
    let bpm_ticks: Vec<&Tick> = in_range(&ticks, 12.0, 22.0).chain(in_range(&ticks, 30.0, 42.0)).collect();
    let bad = bpm_ticks.iter().filter(|t| !(118.0..=122.0).contains(&t.bpm)).count();
    let first_lock = ticks.iter().find(|t| (118.0..=122.0).contains(&t.bpm)).map(|t| t.t);
    eprintln!("bpm: first locked at {first_lock:?} s, {bad} of {} ticks outside 118..122", bpm_ticks.len());
    assert_eq!(bad, 0, "bpm outside 118..122");

    // Silence: up by 44.9 s, gone by 45.5 s.
    let at = |t: f64| ticks.iter().find(|x| x.t >= t).expect("tick").silence;
    eprintln!(
        "silence: 42.5 {:.2}, 44.0 {:.2}, 44.9 {:.2}, 45.1 {:.2}, 45.5 {:.2}",
        at(42.5),
        at(44.0),
        at(44.9),
        at(45.1),
        at(45.5)
    );
    assert!(at(44.9) >= 0.9, "silence at 44.9 = {}", at(44.9));
    assert!(at(45.5) <= 0.05, "silence at 45.5 = {}", at(45.5));

    // Music time runs much faster in the drop than in the intro.
    let (ri, rd2) = (rate_between(&ticks, 0.5, 6.0), rate_between(&ticks, 30.0, 42.0));
    eprintln!("music_time rate: intro {ri:.2}, drop {rd2:.2} ({:.1}x)", rd2 / ri);
    assert!(rd2 >= 2.5 * ri, "music_time rate drop {rd2} vs intro {ri}");

    // Beat recall does not depend on the render rate (fast displays see beats
    // a little earlier; at 30 fps tick quantisation adds up to 33 ms).
    for (fps, tol) in [(30.0, 0.075), (144.0, 0.060)] {
        let other = analyse(fps).expect("song present");
        let b = beat_times(&other);
        let (r1, l1) = recall(&b, &groove_kicks, tol);
        let (r2, l2) = recall(&b, &drop_kicks, tol);
        eprintln!(
            "{fps} fps: groove recall {:.0}% ({:.0} ms), drop recall {:.0}% ({:.0} ms)",
            r1 * 100.0,
            l1 * 1e3,
            r2 * 100.0,
            l2 * 1e3
        );
        assert!(r1 >= 0.9 && r2 >= 0.9, "{fps} fps recall {r1} {r2}");
    }

    // Capture started before the music: no tempo from the intro pads, and
    // the same beats and tempo once the groove starts.
    let late = analyse_with_lead_in(60.0, 5.0).expect("song present");
    let intro_bpm = in_range(&late, 0.0, 6.0).map(|t| t.bpm).fold(0.0, f32::max);
    let late_bad = in_range(&late, 12.0, 22.0)
        .chain(in_range(&late, 30.0, 42.0))
        .filter(|t| !(118.0..=122.0).contains(&t.bpm))
        .count();
    let lb = beat_times(&late);
    let (lr1, _) = recall(&lb, &groove_kicks, tol);
    let (lr2, _) = recall(&lb, &drop_kicks, tol);
    eprintln!(
        "with 5 s lead-in: intro bpm max {intro_bpm:.1}, {late_bad} bad bpm ticks, recall {:.0}% / {:.0}%",
        lr1 * 100.0,
        lr2 * 100.0
    );
    assert_eq!(intro_bpm, 0.0, "tempo during the beatless intro");
    assert_eq!(late_bad, 0, "bpm outside 118..122 with lead-in");
    assert!(lr1 >= 0.9 && lr2 >= 0.9, "recall with lead-in {lr1} {lr2}");

    // Treble is visible in the drop.
    let treble_max = in_range(&ticks, 30.0, 42.0).map(|t| t.treble).fold(0.0, f32::max);
    eprintln!("treble max in drop: {treble_max:.2}");
    assert!(treble_max > 0.3, "treble max in drop {treble_max}");
}
