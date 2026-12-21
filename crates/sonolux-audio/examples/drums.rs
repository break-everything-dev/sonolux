//! How well kick, snare and hi-hat hits are found in tools/gen_test_song.py's
//! song, whose drums are known: kicks on every beat and snares on beats 2
//! and 4 in the groove (6-22 s) and the drop (30-42 s), hats on eighths.
//!
//!   python3 tools/gen_test_song.py --out /tmp/song.wav --rate 48000
//!   cargo run --release -p sonolux-audio --example drums -- /tmp/song.wav
//!
//! Prints, per drum, how many hits were found within 50 ms of a real one
//! (recall), how many found hits were real (precision), and the mean delay.

use sonolux_audio::Analyzer;
use sonolux_core::config::AnalysisConfig;

fn read_wav(path: &str) -> (u32, Vec<f32>) {
    let bytes = std::fs::read(path).expect("read the WAV file");
    // Walk the chunks for "fmt " and "data" (16-bit PCM, stereo).
    let mut pos = 12;
    let (mut rate, mut data) = (48_000, Vec::new());
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let len =
            u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        let body = &bytes[pos + 8..(pos + 8 + len).min(bytes.len())];
        if id == b"fmt " {
            rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
        } else if id == b"data" {
            data = body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        }
        pos += 8 + len + (len & 1);
    }
    (rate, data)
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: drums SONG.wav");
    let (rate, samples) = read_wav(&path);
    let mut a = Analyzer::new(&AnalysisConfig::default(), rate);
    let fps = 100.0;
    let per = (rate as f64 / fps) as usize;
    let mut found: [Vec<f64>; 3] = Default::default();
    let mut prev = [0.0f32; 3];
    let mut i = 0;
    while (i + per) * 2 <= samples.len() {
        a.push_interleaved(&samples[i * 2..(i + per) * 2], 2);
        i += per;
        let f = a.update((1.0 / fps) as f32).features;
        let now = [f.kick, f.snare, f.hat];
        for k in 0..3 {
            if now[k] > prev[k] + 0.2 {
                found[k].push(i as f64 / rate as f64);
            }
        }
        prev = now;
    }
    let drums_on = |t: f64| (6.0..22.0).contains(&t) || (30.0..42.0).contains(&t);
    let beats: Vec<f64> = (0..100).map(|k| k as f64 * 0.5).filter(|&t| drums_on(t)).collect();
    let kicks = beats.clone();
    let snares: Vec<f64> = beats
        .iter()
        .copied()
        .filter(|t| (t / 0.5).round() as i64 % 4 == 1 || (t / 0.5).round() as i64 % 4 == 3)
        .collect();
    let hats: Vec<f64> = (0..200).map(|k| k as f64 * 0.25).filter(|&t| drums_on(t)).collect();
    for (k, (name, truth)) in [("kick", &kicks), ("snare", &snares), ("hat", &hats)].iter().enumerate() {
        let got = &found[k];
        let hit = |t: f64, set: &[f64]| set.iter().any(|&x| (x - t) >= -0.01 && (x - t) <= 0.05);
        let recalled = truth.iter().filter(|&&t| hit(t, got)).count();
        let real =
            got.iter().filter(|&&g| truth.iter().any(|&t| (g - t) >= -0.01 && (g - t) <= 0.05)).count();
        let delays: Vec<f64> = truth
            .iter()
            .filter_map(|&t| got.iter().find(|&&g| g >= t - 0.01 && g <= t + 0.05).map(|g| g - t))
            .collect();
        let mean = delays.iter().sum::<f64>() / delays.len().max(1) as f64;
        if std::env::var_os("DRUMS_DEBUG").is_some() {
            let false_hits: Vec<String> = got
                .iter()
                .filter(|&&g| !truth.iter().any(|&t| (g - t) >= -0.01 && (g - t) <= 0.05))
                .map(|g| format!("{g:.2}"))
                .collect();
            let missed: Vec<String> =
                truth.iter().filter(|&&t| !hit(t, got)).map(|t| format!("{t:.2}")).collect();
            println!("  false: {}\n  missed: {}", false_hits.join(" "), missed.join(" "));
        }
        println!(
            "{name:<6} recall {recalled}/{} ({:.0}%)  precision {real}/{} ({:.0}%)  mean delay {:.0} ms",
            truth.len(),
            100.0 * recalled as f64 / truth.len() as f64,
            got.len(),
            100.0 * real as f64 / got.len().max(1) as f64,
            mean * 1000.0
        );
    }
}
