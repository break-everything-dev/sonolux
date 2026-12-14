//! Terminal level meter for the Sonolux audio pipeline.
//!
//! ```text
//! cargo run -p sonolux-audio --example meter -- --backend synthetic
//! cargo run -p sonolux-audio --example meter -- --backend pulse --seconds 10 --plain
//! cargo run -p sonolux-audio --example meter -- --backend fifo --fifo /tmp/mpd.fifo
//! cargo run -p sonolux-audio --example meter -- --backend file --file song.flac
//! cargo run -p sonolux-audio --example meter -- --list
//! ```
//!
//! Options: `--backend auto|pipewire|pulse|fifo|file|synthetic`, `--device NAME`,
//! `--file PATH`, `--fifo PATH`, `--rate HZ`, `--seconds N` (stop after N s),
//! `--plain` (one summary line every half second instead of a live display),
//! `--list` (print backends and sources and exit).

use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use sonolux_audio::{available_backends, list_sources, AudioEngine};
use sonolux_core::audio::AudioFrame;
use sonolux_core::config::{AnalysisConfig, AudioBackendKind, AudioConfig};

fn usage() -> ! {
    eprintln!(
        "usage: meter [--backend auto|pipewire|pulse|fifo|file|synthetic] [--device NAME] [--file PATH]\n\
         \x20            [--fifo PATH] [--rate HZ] [--seconds N] [--plain] [--list]"
    );
    std::process::exit(2)
}

fn parse_backend(s: &str) -> AudioBackendKind {
    match s {
        "auto" => AudioBackendKind::Auto,
        "pipewire" => AudioBackendKind::Pipewire,
        "pulse" => AudioBackendKind::Pulse,
        "fifo" => AudioBackendKind::Fifo,
        "file" => AudioBackendKind::File,
        "synthetic" => AudioBackendKind::Synthetic,
        _ => usage(),
    }
}

fn bar(v: f32, width: usize) -> String {
    let filled = (v.clamp(0.0, 1.0) * width as f32).round() as usize;
    format!("{}{}", "█".repeat(filled), "·".repeat(width - filled))
}

fn sparkline(frame: &AudioFrame, columns: usize) -> String {
    const LEVELS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let per = frame.spectrum.len() / columns;
    (0..columns)
        .map(|c| {
            let slice = &frame.spectrum[c * per..(c + 1) * per];
            let v = slice.iter().cloned().fold(0.0, f32::max);
            if v < 0.02 {
                ' '
            } else {
                LEVELS[((v * 7.99) as usize).min(7)]
            }
        })
        .collect()
}

fn main() {
    let mut audio = AudioConfig::default();
    let mut seconds: Option<f64> = None;
    let mut plain = !std::io::stdout().is_terminal();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match arg.as_str() {
            "--backend" => audio.backend = parse_backend(&value()),
            "--device" => audio.device = Some(value()),
            "--file" => {
                audio.file = Some(PathBuf::from(value()));
                if audio.backend == AudioBackendKind::Auto {
                    audio.backend = AudioBackendKind::File;
                }
            }
            "--fifo" => audio.fifo_path = PathBuf::from(value()),
            "--rate" => audio.sample_rate = value().parse().unwrap_or_else(|_| usage()),
            "--seconds" => seconds = Some(value().parse().unwrap_or_else(|_| usage())),
            "--plain" => plain = true,
            "--list" => {
                for b in available_backends() {
                    let mark = if b.available { "yes" } else { "no " };
                    println!("{:<10} compiled={:<5} available={mark} {}", b.name, b.compiled, b.detail);
                }
                match list_sources() {
                    Ok(list) => {
                        for s in list {
                            let tags = format!(
                                "{}{}",
                                if s.is_monitor { " [monitor]" } else { "" },
                                if s.is_default { " [default]" } else { "" }
                            );
                            println!("source: {}{tags}  ({})", s.name, s.description);
                        }
                    }
                    Err(e) => println!("sources: {e}"),
                }
                return;
            }
            "-h" | "--help" => usage(),
            _ => usage(),
        }
    }

    let mut engine = match AudioEngine::start(&audio, &AnalysisConfig::default()) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("cannot start audio: {e}");
            std::process::exit(1);
        }
    };
    let start = Instant::now();
    let mut last = start;
    let mut next_line = start;
    let mut beats_seen = 0;
    loop {
        std::thread::sleep(Duration::from_millis(16));
        let now = Instant::now();
        let dt = (now - last).as_secs_f32();
        last = now;
        engine.tick(dt);
        let frame = engine.frame();
        let f = frame.features;
        let st = engine.status();
        let elapsed = (now - start).as_secs_f64();
        if plain {
            if now >= next_line {
                next_line += Duration::from_millis(500);
                let new_beats = f.beat_count.wrapping_sub(beats_seen);
                beats_seen = f.beat_count;
                let peak = frame.spectrum.iter().cloned().fold(0.0, f32::max);
                println!(
                    "t={elapsed:5.1}s {}:{:?} {}Hz/{}ch dev={:?} energy={:.2} bass={:.2} mid={:.2} treble={:.2} \
                     spectrum_max={peak:.2} beats+={new_beats} total_beats={} bpm={:.1} silence={:.2} rms={:.4}",
                    st.backend,
                    st.state,
                    st.sample_rate,
                    st.channels,
                    st.device,
                    f.energy,
                    f.bass,
                    f.mid,
                    f.treble,
                    f.beat_count,
                    f.bpm,
                    f.silence,
                    f.rms
                );
            }
        } else {
            let beat = if f.beat > 0.5 {
                "●"
            } else if f.beat > 0.05 {
                "•"
            } else {
                " "
            };
            print!(
                "\r{} {:?} | {} | E {} B {} M {} T {} | {beat} {:5.1} bpm | silence {:.2} ",
                st.backend,
                st.state,
                sparkline(frame, 32),
                bar(f.energy, 10),
                bar(f.bass, 6),
                bar(f.mid, 6),
                bar(f.treble, 6),
                f.bpm,
                f.silence
            );
            let _ = std::io::stdout().flush();
        }
        if seconds.is_some_and(|s| elapsed >= s) {
            if !plain {
                println!();
            }
            break;
        }
    }
}
