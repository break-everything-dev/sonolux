//! Lists the note onsets (time, pitch) and the noise level the analyzer
//! finds in a 16-bit WAV, for tuning the note detector by ear and eye.
//!
//! ```sh
//! python3 tools/gen_test_song.py --rate 48000 --out /tmp/song.wav
//! cargo run --release -p sonolux-audio --example notes -- /tmp/song.wav [from] [to]
//! ```
//!
//! With `tools/gen_test_song.py`'s song it also scores the breakdown's
//! arpeggio (a note every 125 ms from 22 to 30 s).

use sonolux_audio::Analyzer;
use sonolux_core::audio::bin_position_to_hz;
use sonolux_core::config::AnalysisConfig;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(path) = args.get(1) else {
        eprintln!("usage: notes FILE.wav [from] [to]");
        return;
    };
    let from: f64 = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let to: f64 = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(f64::MAX);
    let Ok(bytes) = std::fs::read(path) else {
        eprintln!("cannot read {path}");
        return;
    };
    let Some((rate, channels, data)) = wav(&bytes) else {
        eprintln!("{path} is not a 16-bit PCM WAV");
        return;
    };
    let cfg = AnalysisConfig::default();
    let mut a = Analyzer::new(&cfg, rate);
    let per = (rate / 100) as usize * channels as usize;
    let mut prev = 0.0f32;
    let mut notes = Vec::new();
    let mut noise_line = String::new();
    for (n, chunk) in data.chunks(per).enumerate() {
        let samples: Vec<f32> = chunk.iter().map(|&s| s as f32 / 32768.0).collect();
        a.push_interleaved(&samples, channels);
        let f = a.update(0.01).features;
        let t = (n + 1) as f64 * 0.01;
        if f.note > prev + 0.2 {
            notes.push((t, bin_position_to_hz(f.note_pitch, cfg.min_freq, cfg.max_freq)));
        }
        prev = f.note;
        if n % 50 == 49 && t >= from && t <= to {
            noise_line.push_str(&format!("{t:.1}:{:.2} ", f.noise));
        }
    }
    for &(t, hz) in notes.iter().filter(|(t, _)| *t >= from && *t <= to) {
        let midi = 69.0 + 12.0 * (hz / 440.0).log2();
        println!("{t:7.2} s  {hz:7.1} Hz  midi {midi:5.1}");
    }
    println!("noise (every 0.5 s): {noise_line}");
    let truth: Vec<f64> = (0..64).map(|k| 22.0 + k as f64 * 0.125).collect();
    let near = |g: f64, t: f64| g - t >= -0.01 && g - t <= 0.05;
    let got: Vec<f64> = notes.iter().map(|n| n.0).filter(|&t| (22.0..30.0).contains(&t)).collect();
    let found = truth.iter().filter(|&&t| got.iter().any(|&g| near(g, t))).count();
    let real = got.iter().filter(|&&g| truth.iter().any(|&t| near(g, t))).count();
    println!("arpeggio 22-30 s: found {found}/{}, real {real}/{}", truth.len(), got.len());
}

/// Sample rate, channels and samples of a 16-bit PCM WAV.
fn wav(bytes: &[u8]) -> Option<(u32, u16, Vec<i16>)> {
    let mut pos = 12;
    let (mut rate, mut channels) = (0, 0);
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let len =
            u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        let body = bytes.get(pos + 8..(pos + 8 + len).min(bytes.len()))?;
        if id == b"fmt " && body.len() >= 16 {
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            if u16::from_le_bytes([body[14], body[15]]) != 16 {
                return None;
            }
        } else if id == b"data" && rate > 0 && channels > 0 {
            let samples = body.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            return Some((rate, channels, samples));
        }
        pos += 8 + len + (len & 1);
    }
    None
}
