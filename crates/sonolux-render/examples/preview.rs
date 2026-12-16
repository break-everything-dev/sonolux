//! Preset preview tool for shader artists.
//!
//! Renders a preset at chosen song times with deterministic audio analysis
//! and writes one PNG per time plus `strip.png` (all times side by side).
//! Transparent output is shown over a checkerboard *and* a photo-like
//! wallpaper so alpha problems are obvious.
//!
//! ```text
//! cargo run -p sonolux-render --example preview -- --preset bars \
//!     --audio tools/out/test-song.wav --times 4,14,25.5,33,38.5,43.5,47 \
//!     --size 640x360 --out /tmp/preview-bars/ [--transparent]
//! cargo run -p sonolux-render --example preview -- --dump-shaders target/shaders [--preset bars]
//! ```
//!
//! Presets are read from `./presets` when it exists (edit and re-run, no
//! rebuild needed), otherwise the built-in set is used.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sonolux_core::config::AnalysisConfig;
use sonolux_core::preset::{ParamValue, PresetError, PresetLibrary};
use sonolux_render::{
    shader, FrameInfo, OfflineRenderer, PaletteSelector, RenderSettings, RgbaImage, Transition,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TICK_HZ: f64 = 60.0;
const FONT: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.otf");

const USAGE: &str = "\
usage: preview --preset <id> --audio <file.wav> [options]
       preview --dump-shaders <dir> [--preset <id>]

options:
  --times 4,14,25.5        song times to capture, seconds (default: the review times)
  --size 640x360           output size (default 640x360)
  --out <dir>              output directory (default /tmp/preview-<id>)
  --transparent            render as a transparent desktop layer
  --param name=value       set a preset parameter (repeatable)
  --palette <id|auto|#hex> palette override
  --bloom <x>              bloom override (0 = off)
  --scale <x>              render scale (default 1)
  --warmup <secs>          frames rendered before each capture (default 2)
  --presets <dir>          preset directory (default ./presets, else built-ins)
  --seed <n>               uSeed / randomness seed (default 1)
";

#[derive(Debug)]
struct Args {
    preset: Option<String>,
    audio: Option<PathBuf>,
    times: Vec<f64>,
    size: (u32, u32),
    out: Option<PathBuf>,
    transparent: bool,
    params: Vec<(String, ParamValue)>,
    palette: Option<String>,
    bloom: Option<f32>,
    scale: f32,
    warmup: f64,
    presets: Option<PathBuf>,
    seed: u64,
    dump_shaders: Option<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut a = Args {
        preset: None,
        audio: None,
        times: vec![4.0, 14.0, 25.5, 33.0, 38.5, 43.5, 47.0],
        size: (640, 360),
        out: None,
        transparent: false,
        params: Vec::new(),
        palette: None,
        bloom: None,
        scale: 1.0,
        warmup: 2.0,
        presets: None,
        seed: 1,
        dump_shaders: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--preset" => a.preset = Some(value()?),
            "--audio" => a.audio = Some(value()?.into()),
            "--times" => {
                a.times = value()?
                    .split(',')
                    .map(|t| t.trim().parse::<f64>())
                    .collect::<std::result::Result<_, _>>()?
            }
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').ok_or("--size expects WxH")?;
                a.size = (w.parse()?, h.parse()?);
            }
            "--out" => a.out = Some(value()?.into()),
            "--transparent" => a.transparent = true,
            "--param" => {
                let v = value()?;
                let (k, val) = v.split_once('=').ok_or("--param expects name=value")?;
                a.params.push((k.trim().to_owned(), parse_value(val.trim())));
            }
            "--palette" => a.palette = Some(value()?),
            "--bloom" => a.bloom = Some(value()?.parse()?),
            "--scale" => a.scale = value()?.parse()?,
            "--warmup" => a.warmup = value()?.parse()?,
            "--presets" => a.presets = Some(value()?.into()),
            "--seed" => a.seed = value()?.parse()?,
            "--dump-shaders" => a.dump_shaders = Some(value()?.into()),
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other:?}\n\n{USAGE}").into()),
        }
    }
    a.times.sort_by(f64::total_cmp);
    Ok(a)
}

fn parse_value(s: &str) -> ParamValue {
    match s {
        "true" | "on" | "yes" => ParamValue::Bool(true),
        "false" | "off" | "no" => ParamValue::Bool(false),
        _ => {
            if let Ok(i) = s.parse::<i64>() {
                ParamValue::Int(i)
            } else if let Ok(f) = s.parse::<f32>() {
                ParamValue::Float(f)
            } else {
                ParamValue::Text(s.to_owned())
            }
        }
    }
}

fn load_library(dir: Option<&Path>) -> PresetLibrary {
    let dir = dir.map(Path::to_owned).or_else(|| Some(PathBuf::from("presets")).filter(|p| p.is_dir()));
    let lib = match &dir {
        Some(d) => {
            let mut lib = PresetLibrary::empty();
            lib.add_dir(d);
            eprintln!("presets from {}: {} found", d.display(), lib.len());
            lib
        }
        None => {
            eprintln!("using built-in presets");
            PresetLibrary::builtin()
        }
    };
    for e in lib.errors() {
        eprintln!("warning: {e}");
    }
    lib
}

/// Whether a load error is about preset `id`.
fn concerns(error: &PresetError, id: &str) -> bool {
    match error {
        PresetError::Manifest { preset, .. }
        | PresetError::Invalid { preset, .. }
        | PresetError::Include { preset, .. } => preset == id,
        PresetError::Io { path, .. } => Path::new(path).components().any(|c| c.as_os_str() == id),
    }
}

/// Fail (with its load errors) when the named preset did not load.
fn require_preset(library: &PresetLibrary, id: &str) -> Result<()> {
    if library.get(id).is_some() {
        return Ok(());
    }
    let errors: Vec<String> =
        library.errors().iter().filter(|e| concerns(e, id)).map(|e| format!("  {e}")).collect();
    if errors.is_empty() {
        Err(format!("no preset {id:?} (found: {})", library.ids().collect::<Vec<_>>().join(", ")).into())
    } else {
        Err(format!("preset {id:?} failed to load:\n{}", errors.join("\n")).into())
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args = parse_args()?;
    let library = load_library(args.presets.as_deref());
    if let Some(id) = &args.preset {
        require_preset(&library, id)?;
    }
    if let Some(dir) = &args.dump_shaders {
        return dump_shaders(&library, args.preset.as_deref(), dir);
    }
    let id = args.preset.clone().ok_or("--preset is required")?;
    let audio_path = args.audio.clone().ok_or("--audio is required")?;
    let out = args.out.clone().unwrap_or_else(|| PathBuf::from(format!("/tmp/preview-{id}")));
    std::fs::create_dir_all(&out)?;

    let decoded = sonolux_audio::decode_file(&audio_path)?;
    let sections = load_sections(&audio_path);
    let mut feeder = Feeder::new(decoded);

    let mut settings =
        RenderSettings { seed: Some(args.seed), render_scale: args.scale, ..Default::default() };
    if let Some(p) = &args.palette {
        settings.palette = PaletteSelector::from_config_str(p);
    }
    settings.post.bloom = args.bloom;
    let (w, h) = args.size;
    let mut off = OfflineRenderer::new(w, h, Arc::new(library), settings)?;
    let renderer = off.renderer();
    renderer.set_preset(&id, Transition::Cut)?;
    for (k, v) in &args.params {
        renderer.set_param(k, v.clone())?;
    }

    let checker = checkerboard(w, h);
    let wallpaper = wallpaper(w, h);
    let font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default())?;
    let mut panels = Vec::new();
    let mut image = RgbaImage::new(w, h);
    let started = std::time::Instant::now();
    let mut frames = 0u32;
    for &t in &args.times {
        let target = (t * TICK_HZ).round() as u64;
        let warm_from = target.saturating_sub((args.warmup * TICK_HZ).round() as u64);
        let mut stats = String::new();
        while feeder.tick < target {
            let render = feeder.tick + 1 >= warm_from;
            let last = feeder.tick + 1 == target;
            let (frame, time) = feeder.advance();
            if last {
                stats = audio_stats(frame);
            }
            if render {
                let info = FrameInfo {
                    time,
                    delta: (1.0 / TICK_HZ) as f32,
                    width: w,
                    height: h,
                    opacity: 1.0,
                    transparent: args.transparent,
                    backdrop: 0.0,
                    background_opacity: 1.0,
                };
                off.render_frame_into(frame, &info, &mut image)?;
                frames += 1;
            }
        }
        let panel = if args.transparent {
            let top = image.over(&checker);
            let bottom = image.over(&wallpaper);
            stack_vertical(&top, &bottom)
        } else {
            image.clone()
        };
        let label = match section_at(&sections, t) {
            Some(s) => format!("{t}s  {s}"),
            None => format!("{t}s"),
        };
        let path = out.join(format!("{id}-{t}s.png"));
        panel.save_png(&path)?;
        if args.transparent {
            image.save_png(&out.join(format!("{id}-{t}s-alpha.png")))?;
        }
        eprintln!("wrote {}  [{stats}]", path.display());
        panels.push((label, panel));
    }
    let strip = make_strip(&panels, &font);
    strip.save_png(&out.join("strip.png"))?;
    let secs = started.elapsed().as_secs_f64();
    eprintln!(
        "wrote {} ({} frames in {:.1} s, {:.1} ms/frame incl. readback)",
        out.join("strip.png").display(),
        frames,
        secs,
        secs * 1000.0 / f64::from(frames.max(1))
    );
    Ok(())
}

/// Feeds decoded audio to the analyzer at a fixed 60 Hz tick from t = 0, so
/// results are identical on every run.
struct Feeder {
    samples: Vec<f32>,
    channels: usize,
    rate: f64,
    analyzer: sonolux_audio::Analyzer,
    silence: Vec<f32>,
    tick: u64,
}

impl Feeder {
    fn new(audio: sonolux_audio::DecodedAudio) -> Self {
        let analyzer = sonolux_audio::Analyzer::new(&AnalysisConfig::default(), audio.sample_rate);
        Self {
            channels: usize::from(audio.channels.max(1)),
            rate: f64::from(audio.sample_rate),
            samples: audio.samples,
            analyzer,
            silence: Vec::new(),
            tick: 0,
        }
    }

    /// Push the next 1/60 s of audio and analyse it. Returns the frame and
    /// its time (end of the analysed audio).
    fn advance(&mut self) -> (&sonolux_core::audio::AudioFrame, f64) {
        let start = ((self.tick as f64) * self.rate / TICK_HZ).round() as usize * self.channels;
        self.tick += 1;
        let end = ((self.tick as f64) * self.rate / TICK_HZ).round() as usize * self.channels;
        let channels = self.channels as u16;
        if end <= self.samples.len() {
            self.analyzer.push_interleaved(&self.samples[start..end], channels);
        } else {
            // Past the end of the file: feed silence.
            self.silence.resize(end - start, 0.0);
            let avail = self.samples.len().saturating_sub(start);
            self.silence[..avail].copy_from_slice(&self.samples[start.min(self.samples.len())..]);
            self.silence[avail..].fill(0.0);
            self.analyzer.push_interleaved(&self.silence, channels);
        }
        let time = self.tick as f64 / TICK_HZ;
        (self.analyzer.update((1.0 / TICK_HZ) as f32), time)
    }
}

/// One-line summary of the analysed audio, printed per capture.
fn audio_stats(frame: &sonolux_core::audio::AudioFrame) -> String {
    let f = &frame.features;
    let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len().max(1) as f32).sqrt();
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
    format!(
        "energy {:.2} bass {:.2} mid {:.2} treble {:.2} beat {:.2} bpm {:.0} silence {:.2} | spectrum mean {:.2} | wave rms {:.2}",
        f.energy,
        f.bass,
        f.mid,
        f.treble,
        f.beat,
        f.bpm,
        f.silence,
        mean(&frame.spectrum),
        rms(&frame.waveform_left)
    )
}

fn load_sections(audio: &Path) -> Vec<(f64, f64, String)> {
    let Ok(text) = std::fs::read_to_string(audio.with_extension("json")) else { return Vec::new() };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    json["sections"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    Some((s["start"].as_f64()?, s["end"].as_f64()?, s["name"].as_str()?.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn section_at(sections: &[(f64, f64, String)], t: f64) -> Option<&str> {
    sections.iter().find(|s| t >= s.0 && t < s.1).map(|s| s.2.as_str())
}

fn dump_shaders(library: &PresetLibrary, only: Option<&str>, dir: &Path) -> Result<()> {
    let mut count = 0;
    let mut failed = false;
    for preset in library.iter().filter(|p| only.is_none_or(|id| p.id() == id)) {
        let pdir = dir.join(preset.id());
        std::fs::create_dir_all(&pdir)?;
        match shader::assemble_preset(library, preset) {
            Ok(passes) => {
                for pass in passes {
                    let label: String =
                        pass.label.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                    for s in [&pass.vertex, &pass.fragment] {
                        let path = pdir.join(format!("{:02}-{label}.{}", pass.index, s.stage.extension()));
                        std::fs::write(&path, &s.source)?;
                        count += 1;
                    }
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                failed = true;
            }
        }
    }
    eprintln!("wrote {count} shader files to {}", dir.display());
    if failed {
        return Err("some presets could not be assembled".into());
    }
    // Checking all presets: any that failed to load fails the run too.
    if only.is_none() && !library.errors().is_empty() {
        return Err(format!("{} preset load error(s), see the warnings above", library.errors().len()).into());
    }
    if count == 0 {
        return Err("no shader files were written (no presets found?)".into());
    }
    Ok(())
}

// --- Backgrounds ---------------------------------------------------------------

fn checkerboard(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let v = if ((x / 16) + (y / 16)) % 2 == 0 { 204 } else { 153 };
            let i = ((y * w + x) * 4) as usize;
            img.data[i..i + 4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    img
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

/// A procedural "photo": dusk sky with a low sun, hazy mountain ranges and a
/// dark foreground, so overlays are checked over bright and dark areas.
fn wallpaper(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::new(w, h);
    let aspect = w as f32 / h as f32;
    let ridge = |x: f32, seed: f32, base: f32, amp: f32| {
        let mut y = base;
        let mut a = amp;
        let mut f = 1.5;
        for k in 0..5 {
            y += a * ((x * f + seed * (k as f32 + 1.3)).sin() * 0.6 + (x * f * 1.7 + seed).cos() * 0.4);
            a *= 0.5;
            f *= 2.1;
        }
        y
    };
    let mut rng = 0x1234_5678_u32;
    for py in 0..h {
        for px in 0..w {
            let x = px as f32 / w as f32 * aspect;
            let y = 1.0 - py as f32 / h as f32; // 0 = bottom
                                                // Sky: night blue at the top, violet, warm orange at the horizon.
            let mut c = mix3([0.05, 0.07, 0.20], [0.38, 0.20, 0.45], smooth(1.0, 0.55, y));
            c = mix3(c, [0.98, 0.55, 0.28], smooth(0.62, 0.36, y));
            c = mix3(c, [1.0, 0.86, 0.62], smooth(0.45, 0.33, y));
            // Sun with a soft halo.
            let (sx, sy) = (0.68 * aspect, 0.43);
            let d = ((x - sx).powi(2) + (y - sy).powi(2)).sqrt();
            let halo = (-d * 9.0).exp() * 0.8 + smooth(0.06, 0.045, d);
            c = mix3(c, [1.0, 0.97, 0.88], halo.min(1.0));
            // Mountain ranges, lighter (hazier) in the distance.
            let layers: [(f32, f32, f32, [f32; 3]); 3] = [
                (1.7, 0.40, 0.07, [0.52, 0.36, 0.50]),
                (4.1, 0.31, 0.08, [0.24, 0.17, 0.30]),
                (7.3, 0.18, 0.10, [0.05, 0.07, 0.09]),
            ];
            for (seed, base, amp, col) in layers {
                let top = ridge(x, seed, base, amp);
                if y < top {
                    let shade = smooth(top, top - 0.25, y) * 0.35;
                    c = mix3(col, [col[0] * 0.6, col[1] * 0.6, col[2] * 0.7], shade);
                }
            }
            // Fine sensor noise.
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            let n = (rng as f32 / u32::MAX as f32 - 0.5) * 0.02;
            let i = ((py * w + px) * 4) as usize;
            for (k, v) in c.iter().enumerate() {
                img.data[i + k] = ((v + n).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            img.data[i + 3] = 255;
        }
    }
    img
}

// --- Layout ---------------------------------------------------------------------

fn stack_vertical(top: &RgbaImage, bottom: &RgbaImage) -> RgbaImage {
    let mut out = RgbaImage::new(top.width, top.height + bottom.height);
    out.data[..top.data.len()].copy_from_slice(&top.data);
    out.data[top.data.len()..].copy_from_slice(&bottom.data);
    out
}

fn downscale2(img: &RgbaImage) -> RgbaImage {
    let (w, h) = ((img.width / 2).max(1), (img.height / 2).max(1));
    let mut out = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = img.pixel((2 * x + dx).min(img.width - 1), (2 * y + dy).min(img.height - 1));
                for k in 0..4 {
                    acc[k] += u32::from(p[k]);
                }
            }
            let i = ((y * w + x) * 4) as usize;
            for (k, v) in acc.iter().enumerate() {
                out.data[i + k] = ((v + 2) / 4) as u8;
            }
        }
    }
    out
}

/// Panels side by side, each with a label bar on top. Halved when wide.
fn make_strip(panels: &[(String, RgbaImage)], font: &fontdue::Font) -> RgbaImage {
    let Some((_, first)) = panels.first() else { return RgbaImage::new(1, 1) };
    let half = first.width as usize * panels.len() > 3200;
    let scaled: Vec<(String, RgbaImage)> =
        panels.iter().map(|(l, p)| (l.clone(), if half { downscale2(p) } else { p.clone() })).collect();
    let (pw, ph) = (scaled[0].1.width, scaled[0].1.height);
    let label_h = 28;
    let gap = 4;
    let n = scaled.len() as u32;
    let width = n * pw + (n - 1) * gap;
    let mut strip = RgbaImage::new(width, ph + label_h);
    for px in strip.data.as_chunks_mut::<4>().0.iter_mut() {
        px.copy_from_slice(&[18, 18, 24, 255]);
    }
    for (i, (label, panel)) in scaled.iter().enumerate() {
        let x0 = i as u32 * (pw + gap);
        draw_text(&mut strip, font, label, x0 + 8, 20, 15.0);
        for y in 0..panel.height {
            let src = &panel.data[(y * pw * 4) as usize..((y + 1) * pw * 4) as usize];
            let d = (((y + label_h) * width + x0) * 4) as usize;
            strip.data[d..d + src.len()].copy_from_slice(src);
        }
    }
    strip
}

/// Draw light text with its baseline at `baseline`.
fn draw_text(img: &mut RgbaImage, font: &fontdue::Font, text: &str, x: u32, baseline: u32, size: f32) {
    let mut pen = x as f32;
    for ch in text.chars() {
        let (m, bitmap) = font.rasterize(ch, size);
        let gx = (pen + m.xmin as f32).round() as i64;
        let gy = baseline as i64 - m.height as i64 - i64::from(m.ymin);
        for row in 0..m.height {
            for col in 0..m.width {
                let (px, py) = (gx + col as i64, gy + row as i64);
                if px < 0 || py < 0 || px >= i64::from(img.width) || py >= i64::from(img.height) {
                    continue;
                }
                let cov = u32::from(bitmap[row * m.width + col]);
                let i = ((py as u32 * img.width + px as u32) * 4) as usize;
                for k in 0..3 {
                    let v = u32::from(img.data[i + k]);
                    img.data[i + k] = ((v * (255 - cov) + 235 * cov) / 255) as u8;
                }
            }
        }
        pen += m.advance_width;
    }
}
