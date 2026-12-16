//! CPU-side cost of rendering a preset.
//!
//! ```text
//! cargo run -p sonolux-render --example bench -- --preset bars --size 1920x1080 --frames 600 [--transparent]
//! ```
//!
//! Reports, per frame: wall time of `render()` (without waiting for the
//! GPU), CPU time of the calling thread (from `/proc/thread-self/schedstat`)
//! and, separately, the time until `glFinish` returns. With a software GL
//! driver (llvmpipe) the calling thread also does the driver's vertex and
//! binning work, and glFinish time is rasterisation, so only the first two
//! numbers say anything about real-GPU systems.

use std::sync::Arc;
use std::time::Instant;

use sonolux_core::audio::{AudioFeatures, AudioFrame, SPECTRUM_BINS, WAVEFORM_SAMPLES};
use sonolux_core::preset::PresetLibrary;
use sonolux_render::{FrameInfo, OfflineRenderer, RenderSettings, Transition};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn thread_cpu_ns() -> u64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()
        .and_then(|s| s.split_whitespace().next().and_then(|v| v.parse().ok()))
        .unwrap_or(0)
}

fn synth(i: usize) -> AudioFrame {
    let t = i as f32 / 60.0;
    let beat = (-((i % 30) as f32) / 8.0).exp();
    let spectrum: Vec<f32> = (0..SPECTRUM_BINS)
        .map(|b| {
            let x = b as f32 / SPECTRUM_BINS as f32;
            ((1.0 - x) * 0.6 + 0.2 * ((x * 37.0 + t * 4.0).sin() * 0.5 + 0.5) + beat * 0.2).min(1.0)
        })
        .collect();
    let wave: Vec<f32> =
        (0..WAVEFORM_SAMPLES).map(|s| (s as f32 / 1024.0 * 40.0 + t * 7.0).sin() * 0.7).collect();
    AudioFrame {
        peaks: spectrum.clone(),
        spectrum_left: spectrum.clone(),
        spectrum_right: spectrum.clone(),
        spectrum,
        waveform_left: wave.clone(),
        waveform_right: wave,
        features: AudioFeatures {
            bass: 0.5 + 0.4 * beat,
            energy: 0.6,
            beat,
            beat_count: (i / 30) as u32,
            music_time: f64::from(t),
            ..AudioFeatures::default()
        },
        sequence: i as u64,
    }
}

fn main() -> Result<()> {
    let mut preset = "bars".to_owned();
    let mut size = (1920u32, 1080u32);
    let mut frames = 600usize;
    let mut transparent = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--preset" => preset = args.next().ok_or("--preset needs a value")?,
            "--size" => {
                let v = args.next().ok_or("--size needs WxH")?;
                let (w, h) = v.split_once('x').ok_or("--size needs WxH")?;
                size = (w.parse()?, h.parse()?);
            }
            "--frames" => frames = args.next().ok_or("--frames needs a value")?.parse()?,
            "--transparent" => transparent = true,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    let library = if std::path::Path::new("presets").is_dir() {
        let mut l = PresetLibrary::empty();
        l.add_dir(std::path::Path::new("presets"));
        l
    } else {
        PresetLibrary::builtin()
    };
    let settings = RenderSettings { seed: Some(1), ..Default::default() };
    let mut off = OfflineRenderer::new(size.0, size.1, Arc::new(library), settings)?;
    off.renderer().set_preset(&preset, Transition::Cut)?;
    // Pre-built audio so the loop measures rendering only.
    let audio: Vec<AudioFrame> = (0..120).map(synth).collect();
    let info = |i: usize| FrameInfo {
        time: i as f64 / 60.0,
        delta: 1.0 / 60.0,
        width: size.0,
        height: size.1,
        opacity: 1.0,
        transparent,
        backdrop: 0.0,
        background_opacity: 1.0,
    };
    // Warm up (shader compilation, first allocations).
    for i in 0..30 {
        off.render(&audio[i % audio.len()], &info(i))?;
    }
    off.finish();

    let (mut wall, mut cpu, mut finish) = (0.0f64, 0u64, 0.0f64);
    let mut worst = 0.0f64;
    for i in 30..30 + frames {
        let c0 = thread_cpu_ns();
        let t0 = Instant::now();
        off.render(&audio[i % audio.len()], &info(i))?;
        let dt = t0.elapsed().as_secs_f64();
        cpu += thread_cpu_ns().saturating_sub(c0);
        wall += dt;
        worst = worst.max(dt);
        let t1 = Instant::now();
        off.finish();
        finish += t1.elapsed().as_secs_f64();
    }
    let n = frames as f64;
    println!(
        "{preset} {}x{} {}: render() wall {:.3} ms/frame (worst {:.3}), calling-thread CPU {:.3} ms/frame, glFinish wait {:.2} ms/frame",
        size.0,
        size.1,
        if transparent { "transparent" } else { "opaque" },
        wall * 1e3 / n,
        worst * 1e3,
        cpu as f64 / 1e6 / n,
        finish * 1e3 / n
    );
    Ok(())
}
