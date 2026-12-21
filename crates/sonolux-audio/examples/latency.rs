//! How long after a sound starts the analysis shows it.
//!
//! Simulates a real session: audio arrives in PipeWire-sized chunks at the
//! moment they are captured, the visualizer analyses at each frame, and tone
//! bursts (a 60 Hz bass note with a 6 kHz hi-hat-like tone) start at random
//! moments. For each feature it reports the mean and worst time from the
//! start of a burst to the first frame where the feature has risen halfway
//! to its level 250 ms into the burst, and when the beat fires.
//!
//!   cargo run --release -p sonolux-audio --example latency -- [fps] [quantum] [key=value ...]
//!
//! Keys: fft (FFT size), attack, decay (smoothing factors as in the config).
//! The chunk wait (up to one quantum) and the frame wait (up to one frame)
//! are part of every result; `analysis` subtracts their means.

use sonolux_audio::Analyzer;
use sonolux_core::config::AnalysisConfig;

const RATE: u32 = 48_000;

/// A small deterministic random generator (xorshift).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let fps: f64 = args.first().and_then(|a| a.parse().ok()).unwrap_or(60.0);
    let quantum: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1024);
    let mut cfg = AnalysisConfig::default();
    for kv in args.iter().skip(2) {
        let Some((k, v)) = kv.split_once('=') else { continue };
        match k {
            "fft" => cfg.fft_size = v.parse().expect("fft size"),
            "attack" => cfg.attack = v.parse().expect("attack"),
            "decay" => cfg.decay = v.parse().expect("decay"),
            _ => panic!("unknown key {k}"),
        }
    }

    // 40 bursts of 300 ms, starting at random moments 1.0-1.4 s apart.
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let mut onsets = Vec::new();
    let mut t = 2.0;
    for _ in 0..40 {
        t += 1.0 + 0.4 * rng.next();
        onsets.push(t);
    }
    let total = t + 1.5;
    let n = (total * RATE as f64) as usize;
    let mut samples = vec![0.0f32; n * 2];
    for (i, s) in samples.chunks_mut(2).enumerate() {
        let t = i as f64 / RATE as f64;
        // A quiet floor so the noise gate stays open between bursts.
        let mut v = 0.002 * (2.0 * std::f64::consts::PI * 440.0 * t).sin();
        for &o in &onsets {
            if t >= o && t < o + 0.3 {
                let p = 2.0 * std::f64::consts::PI * (t - o);
                v += 0.25 * (p * 60.0).sin() + 0.05 * (p * 6000.0).sin();
            }
        }
        s[0] = v as f32;
        s[1] = v as f32;
    }

    let mut analyzer = Analyzer::new(&cfg, RATE);
    let frame_dt = 1.0 / fps;
    let mut pushed = 0usize; // stereo frames delivered so far
    let mut ticks: Vec<(f64, [f32; 4], u32)> = Vec::new();
    let mut now = 0.0;
    while now < total {
        // Chunks captured completely by now have arrived.
        let available = ((now * RATE as f64) as usize / quantum) * quantum;
        if available > pushed {
            let end = available.min(n);
            analyzer.push_interleaved(&samples[pushed * 2..end * 2], 2);
            pushed = end;
        }
        let f = analyzer.update(frame_dt as f32);
        let x = &f.features;
        // Spectrum value at 60 Hz (bin position from the display mapping).
        let pos = sonolux_core::audio::hz_to_bin_position(60.0, cfg.min_freq, cfg.max_freq);
        let bin = ((pos * f.spectrum.len() as f32) as usize).min(f.spectrum.len() - 1);
        ticks.push((now, [x.bass, x.treble, x.energy, f.spectrum[bin]], x.beat_count));
        now += frame_dt;
    }

    let names = ["bass", "treble", "energy", "spectrum@60Hz"];
    let mut lat: Vec<Vec<f64>> = vec![Vec::new(); names.len() + 1];
    for &o in &onsets {
        let before = ticks.iter().rev().find(|t| t.0 < o).map(|t| t.1).unwrap_or([0.0; 4]);
        let plateau = ticks.iter().find(|t| t.0 >= o + 0.25).map(|t| t.1).unwrap_or([0.0; 4]);
        for k in 0..names.len() {
            let half = before[k] + 0.5 * (plateau[k] - before[k]);
            if plateau[k] - before[k] < 0.02 {
                continue;
            }
            if let Some(t) = ticks.iter().find(|t| t.0 >= o && t.1[k] >= half) {
                lat[k].push(t.0 - o);
            }
        }
        let beats_before = ticks.iter().rev().find(|t| t.0 < o).map(|t| t.2).unwrap_or(0);
        if let Some(t) = ticks.iter().find(|t| t.0 >= o && t.2 != beats_before) {
            if t.0 - o < 0.3 {
                lat[names.len()].push(t.0 - o);
            }
        }
    }
    let waits = quantum as f64 / RATE as f64 / 2.0 + frame_dt / 2.0;
    println!(
        "fps {fps}, quantum {quantum} ({:.1} ms), fft {}, attack {}, decay {}; mean chunk + frame wait {:.1} ms",
        quantum as f64 / RATE as f64 * 1e3,
        cfg.fft_size,
        cfg.attack,
        cfg.decay,
        waits * 1e3
    );
    steady(&cfg, fps);
    for (k, name) in names.iter().chain(["beat"].iter()).enumerate() {
        let l = &lat[k];
        if l.is_empty() {
            println!("  {name:<14} never");
            continue;
        }
        let mean = l.iter().sum::<f64>() / l.len() as f64;
        let worst = l.iter().cloned().fold(0.0, f64::max);
        println!(
            "  {name:<14} mean {:5.1} ms  worst {:5.1} ms  analysis {:5.1} ms  ({}/{} bursts)",
            mean * 1e3,
            worst * 1e3,
            (mean - waits) * 1e3,
            l.len(),
            onsets.len()
        );
    }
}

/// Sharpness and steadiness: how many display bins a pure 60 Hz or 1 kHz
/// tone lights up to at least half its peak, and how much the display
/// flickers from frame to frame on steady noise.
fn steady(cfg: &AnalysisConfig, fps: f64) {
    let secs = 3.0;
    let n = (secs * RATE as f64) as usize;
    let per_frame = (RATE as f64 / fps) as usize;
    let run = |gen: &dyn Fn(usize) -> f32| -> (Vec<f32>, f64) {
        let mut a = Analyzer::new(cfg, RATE);
        let mut prev: Option<Vec<f32>> = None;
        let (mut change, mut count) = (0.0, 0);
        let mut i = 0;
        let mut last = Vec::new();
        while i + per_frame <= n {
            let chunk: Vec<f32> = (i..i + per_frame).flat_map(|k| [gen(k), gen(k)]).collect();
            a.push_interleaved(&chunk, 2);
            let f = a.update(1.0 / fps as f32);
            if i as f64 > 1.5 * RATE as f64 {
                if let Some(p) = &prev {
                    change += f.spectrum.iter().zip(p).map(|(x, y)| (x - y).abs() as f64).sum::<f64>()
                        / p.len() as f64;
                    count += 1;
                }
                prev = Some(f.spectrum.clone());
            }
            last = f.spectrum.clone();
            i += per_frame;
        }
        (last, change / count.max(1) as f64)
    };
    let width = |hz: f64| {
        let (spec, _) =
            run(&|k| (0.3 * (2.0 * std::f64::consts::PI * hz * k as f64 / RATE as f64).sin()) as f32);
        let peak = spec.iter().cloned().fold(0.0, f32::max);
        spec.iter().filter(|v| **v >= 0.5 * peak).count()
    };
    let mut seed = 0x1234_5678_9abc_def1u64;
    let noise: Vec<f32> = (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ((seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.3
        })
        .collect();
    let (_, flicker) = run(&|k| noise[k]);
    println!(
        "  steady: 60 Hz lights {} bins, 1 kHz lights {} bins; noise flicker {:.4} per frame",
        width(60.0),
        width(1000.0),
        flicker
    );
}
