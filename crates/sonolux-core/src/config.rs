//! User configuration (`$XDG_CONFIG_HOME/sonolux/config.toml`).
//!
//! Every field has a default, so a missing or empty file is a valid
//! configuration. Command-line flags override values loaded from the file.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::preset::ParamValue;

/// Errors raised while loading or saving configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read or written.
    #[error("cannot access config file {path}: {source}")]
    Io {
        /// File involved.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The file is not valid TOML or does not match the schema.
    #[error("invalid config file {path}: {source}")]
    Parse {
        /// File involved.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: Box<toml::de::Error>,
    },
    /// Serialising the configuration failed.
    #[error("cannot serialise config: {0}")]
    Serialize(#[from] toml::ser::Error),
    /// A value is out of range or inconsistent.
    #[error("invalid config value: {0}")]
    Invalid(String),
}

/// Complete Sonolux configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    /// Where audio comes from.
    pub audio: AudioConfig,
    /// How audio is analysed.
    pub analysis: AnalysisConfig,
    /// Rendering, efficiency and post-processing.
    pub render: RenderConfig,
    /// Which presets rotate and how.
    pub playlist: PlaylistConfig,
    /// Visualizer instances started by the daemon (`[[instance]]` tables).
    #[serde(rename = "instance")]
    pub instances: Vec<InstanceConfig>,
    /// Per-preset parameter overrides: `[presets.aurora] speed = 1.2`.
    pub presets: BTreeMap<String, BTreeMap<String, ParamValue>>,
}

impl Config {
    /// Load from `path`. A missing file yields the defaults.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_toml(&text).map_err(|e| match e {
                ConfigError::Parse { source, .. } => ConfigError::Parse { path: path.to_owned(), source },
                other => other,
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(ConfigError::Io { path: path.to_owned(), source }),
        }
    }

    /// Parse from a TOML string and validate.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let cfg: Self = toml::from_str(text)
            .map_err(|e| ConfigError::Parse { path: PathBuf::new(), source: Box::new(e) })?;
        cfg.validate()?;
        Ok(cfg)
    }

    /// Serialise to pretty TOML.
    pub fn to_toml(&self) -> Result<String, ConfigError> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Write atomically (temp file + rename), creating parent directories.
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let io = |source| ConfigError::Io { path: path.to_owned(), source };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, self.to_toml()?).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }

    /// Instances to start: the configured ones, or a single default desktop
    /// instance when none are configured.
    pub fn effective_instances(&self) -> Vec<InstanceConfig> {
        if self.instances.is_empty() {
            vec![InstanceConfig::default()]
        } else {
            self.instances.clone()
        }
    }

    /// Check ranges and consistency.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let r = &self.render;
        if !(1..=360).contains(&r.fps) {
            return Err(ConfigError::Invalid(format!("render.fps must be 1..=360, got {}", r.fps)));
        }
        if !(0.1..=2.0).contains(&r.render_scale) {
            return Err(ConfigError::Invalid(format!(
                "render.render_scale must be 0.1..=2.0, got {}",
                r.render_scale
            )));
        }
        let a = &self.analysis;
        if !a.fft_size.is_power_of_two() || !(256..=16_384).contains(&a.fft_size) {
            return Err(ConfigError::Invalid(format!(
                "analysis.fft_size must be a power of two in 256..=16384, got {}",
                a.fft_size
            )));
        }
        if a.min_freq <= 0.0 || a.max_freq <= a.min_freq {
            return Err(ConfigError::Invalid(
                "analysis.min_freq must be > 0 and below analysis.max_freq".into(),
            ));
        }
        let mut names = std::collections::HashSet::new();
        for inst in &self.instances {
            if !names.insert(inst.name.as_str()) {
                return Err(ConfigError::Invalid(format!("duplicate instance name {:?}", inst.name)));
            }
            if !(0.0..=1.0).contains(&inst.opacity) {
                return Err(ConfigError::Invalid(format!("instance {:?}: opacity must be 0..=1", inst.name)));
            }
        }
        Ok(())
    }
}

/// Audio capture backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AudioBackendKind {
    /// Native PipeWire if available, else PulseAudio (which also works on
    /// PipeWire systems through pipewire-pulse).
    #[default]
    Auto,
    /// PulseAudio protocol (PulseAudio or pipewire-pulse).
    Pulse,
    /// Native PipeWire.
    Pipewire,
    /// Raw PCM from a named pipe (e.g. MPD's fifo output).
    Fifo,
    /// Decode an audio file (used by `sonolux render` and tests).
    File,
    /// Built-in generated test signal; no audio system needed.
    Synthetic,
}

/// Where audio comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// Capture backend.
    pub backend: AudioBackendKind,
    /// Source/device name. `None` means "monitor of the default output", i.e.
    /// whatever is playing on the speakers.
    pub device: Option<String>,
    /// FIFO path for the `fifo` backend.
    pub fifo_path: PathBuf,
    /// Sample rate of FIFO data (FIFO carries no header).
    pub fifo_sample_rate: u32,
    /// Audio file for the `file` backend.
    pub file: Option<PathBuf>,
    /// Requested capture sample rate.
    pub sample_rate: u32,
    /// Requested capture latency in milliseconds (lower = snappier, more wakeups).
    pub latency_ms: u32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            backend: AudioBackendKind::Auto,
            device: None,
            fifo_path: PathBuf::from("/tmp/mpd.fifo"),
            fifo_sample_rate: 44_100,
            file: None,
            sample_rate: 48_000,
            latency_ms: 15,
        }
    }
}

/// How samples become an [`crate::audio::AudioFrame`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalysisConfig {
    /// FFT window size in samples (power of two).
    pub fft_size: usize,
    /// Lowest frequency shown, Hz.
    pub min_freq: f32,
    /// Highest frequency shown, Hz.
    pub max_freq: f32,
    /// Overall gain multiplier applied after automatic gain control.
    pub sensitivity: f32,
    /// Automatic gain control: keep visuals lively at any volume.
    pub auto_gain: bool,
    /// Rise smoothing 0..1 (0 = instant).
    pub attack: f32,
    /// Fall smoothing 0..1 (higher = slower fall).
    pub decay: f32,
    /// Beat detector sensitivity multiplier (higher = more beats).
    pub beat_sensitivity: f32,
    /// How strongly music energy speeds up `music_time` (0 = plain clock).
    pub music_time_reactivity: f32,
    /// Seconds below the noise floor before `silence` starts rising.
    pub silence_threshold_secs: f32,
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self {
            fft_size: 4096,
            min_freq: 30.0,
            max_freq: 16_000.0,
            sensitivity: 1.0,
            auto_gain: true,
            attack: 0.35,
            decay: 0.82,
            beat_sensitivity: 1.0,
            music_time_reactivity: 1.0,
            silence_threshold_secs: 2.0,
        }
    }
}

/// Global post-processing settings (presets may suggest their own defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostConfig {
    /// Bloom (glow) strength, 0 disables. `None` = use the preset's default.
    pub bloom: Option<f32>,
    /// Vignette strength 0..1 (opaque modes only).
    pub vignette: Option<f32>,
    /// Film grain strength 0..1.
    pub grain: Option<f32>,
    /// Chromatic aberration strength 0..1.
    pub chromatic_aberration: Option<f32>,
    /// Saturation multiplier (1 = unchanged).
    pub saturation: f32,
}

impl Default for PostConfig {
    fn default() -> Self {
        Self { bloom: None, vignette: None, grain: None, chromatic_aberration: None, saturation: 1.0 }
    }
}

/// Rendering, efficiency and look.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderConfig {
    /// Frame-rate cap.
    pub fps: u32,
    /// Wait for vertical sync.
    pub vsync: bool,
    /// Render resolution relative to the surface (lower = cheaper).
    pub render_scale: f32,
    /// Seconds of silence before fading out and idling. 0 disables idling.
    pub silence_timeout: f32,
    /// Poll rate while idle (checks whether sound came back).
    pub idle_poll_hz: f32,
    /// Pause desktop instances while a full-screen application is focused (X11).
    pub pause_on_fullscreen_app: bool,
    /// Palette override: `"preset"` (preset's choice), `"auto"` (slowly
    /// cycling), `"accent"` (desktop accent colour) or a palette id.
    pub palette: String,
    /// Default transition length between presets, seconds.
    pub transition_secs: f32,
    /// Show the preset name briefly when it changes (window/full-screen modes).
    pub osd: bool,
    /// Post-processing.
    pub post: PostConfig,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            fps: 60,
            vsync: true,
            render_scale: 1.0,
            silence_timeout: 10.0,
            idle_poll_hz: 4.0,
            pause_on_fullscreen_app: true,
            palette: "preset".into(),
            transition_secs: 2.0,
            osd: true,
            post: PostConfig::default(),
        }
    }
}

/// Preset rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistConfig {
    /// Presets to rotate through; empty = all suitable presets.
    pub presets: Vec<String>,
    /// Presets never to use.
    pub exclude: Vec<String>,
    /// Random order instead of list order.
    pub shuffle: bool,
    /// Seconds per preset; 0 = never change automatically.
    pub duration_secs: f32,
    /// When the time is up, wait (up to a few seconds) for a beat to switch on.
    pub switch_on_beat: bool,
}

impl Default for PlaylistConfig {
    fn default() -> Self {
        Self {
            presets: Vec::new(),
            exclude: Vec::new(),
            shuffle: true,
            duration_secs: 60.0,
            switch_on_beat: true,
        }
    }
}

/// How an instance is presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Transparent, click-through layer on the desktop, below normal windows.
    #[default]
    Desktop,
    /// A normal resizable window.
    Window,
    /// Opaque full-screen visualizer.
    Fullscreen,
}

/// Stacking layer for desktop-mode instances.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layer {
    /// With the wallpaper (may be hidden by desktop shells that draw their own wallpaper).
    Background,
    /// Above the wallpaper, below all windows. Recommended.
    #[default]
    Bottom,
    /// Above normal windows, below full-screen windows.
    Top,
    /// Above everything.
    Overlay,
}

/// Where a desktop-mode instance sits on its output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    /// Whole output.
    Fill,
    /// Top edge, full width.
    Top,
    /// Bottom edge, full width.
    #[default]
    Bottom,
    /// Left edge, full height.
    Left,
    /// Right edge, full height.
    Right,
    /// Centred.
    Center,
    /// Top-left corner.
    TopLeft,
    /// Top-right corner.
    TopRight,
    /// Bottom-left corner.
    BottomLeft,
    /// Bottom-right corner.
    BottomRight,
}

/// X11 window type strategy for desktop mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum X11WindowType {
    /// Pick per window manager (detected at runtime).
    #[default]
    Auto,
    /// `_NET_WM_WINDOW_TYPE_DESKTOP`.
    Desktop,
    /// Normal window kept below others (`_NET_WM_STATE_BELOW`).
    NormalBelow,
    /// `_NET_WM_WINDOW_TYPE_DOCK`.
    Dock,
    /// Unmanaged override-redirect window (for window managers without EWMH).
    OverrideRedirect,
}

/// A length: pixels, percent of the output, or the full output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dimension {
    /// Logical pixels.
    Px(u32),
    /// Percent of the output's size (0..=100).
    Percent(f32),
    /// The full size of the output.
    Full,
}

impl Dimension {
    /// Resolve against an output length in logical pixels.
    pub fn resolve(self, full: u32) -> u32 {
        match self {
            Self::Px(px) => px.min(full),
            Self::Percent(p) => ((full as f32) * p.clamp(0.0, 100.0) / 100.0).round() as u32,
            Self::Full => full,
        }
    }
}

impl fmt::Display for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Px(px) => write!(f, "{px}px"),
            Self::Percent(p) => write!(f, "{p}%"),
            Self::Full => f.write_str("full"),
        }
    }
}

impl FromStr for Dimension {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("full") {
            return Ok(Self::Full);
        }
        if let Some(p) = s.strip_suffix('%') {
            return p
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|p| (0.0..=100.0).contains(p))
                .map(Self::Percent)
                .ok_or_else(|| format!("invalid percentage {s:?}"));
        }
        s.strip_suffix("px")
            .unwrap_or(s)
            .trim()
            .parse::<u32>()
            .map(Self::Px)
            .map_err(|_| format!("invalid dimension {s:?}: use e.g. 300, \"300px\", \"35%\" or \"full\""))
    }
}

impl Serialize for Dimension {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Dimension {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Int(u32),
            Str(String),
        }
        match Raw::deserialize(d)? {
            Raw::Int(px) => Ok(Self::Px(px)),
            Raw::Str(s) => s.parse().map_err(serde::de::Error::custom),
        }
    }
}

/// Which output(s) an instance uses: `"all"`, `"primary"` or a connector
/// name such as `"DP-1"`.
pub type OutputSelector = String;

/// One visualizer instance (a surface per selected output).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstanceConfig {
    /// Unique name used by the CLI (`sonolux next --instance desktop`).
    pub name: String,
    /// Presentation mode.
    pub mode: Mode,
    /// Output selection.
    pub output: OutputSelector,
    /// Fixed preset; `None` follows the playlist.
    pub preset: Option<String>,
    /// Desktop mode: stacking layer.
    pub layer: Layer,
    /// Desktop mode: placement on the output.
    pub anchor: Anchor,
    /// Desktop mode: width (ignored for full-width anchors).
    pub width: Dimension,
    /// Desktop mode: height (ignored for full-height anchors).
    pub height: Dimension,
    /// Desktop mode: margins in logical pixels, `[top, right, bottom, left]`.
    pub margin: [i32; 4],
    /// Overall opacity 0..1 (desktop mode).
    pub opacity: f32,
    /// Let mouse clicks pass through to whatever is behind (desktop mode).
    pub click_through: bool,
    /// Allow presets without transparency support in desktop mode.
    pub allow_opaque_presets: bool,
    /// X11 only: window type strategy.
    pub x11_window_type: X11WindowType,
    /// Start this instance when the daemon starts.
    pub autostart: bool,
}

impl Default for InstanceConfig {
    fn default() -> Self {
        Self {
            name: "desktop".into(),
            mode: Mode::Desktop,
            output: "all".into(),
            preset: None,
            layer: Layer::Bottom,
            anchor: Anchor::Bottom,
            width: Dimension::Full,
            height: Dimension::Percent(35.0),
            margin: [0, 0, 0, 0],
            opacity: 1.0,
            click_through: true,
            allow_opaque_presets: false,
            x11_window_type: X11WindowType::Auto,
            autostart: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_config_is_default() {
        assert_eq!(Config::from_toml("").unwrap(), Config::default());
    }

    #[test]
    fn default_config_round_trips() {
        let cfg = Config { instances: vec![InstanceConfig::default()], ..Config::default() };
        let text = cfg.to_toml().unwrap();
        assert_eq!(Config::from_toml(&text).unwrap(), cfg);
    }

    #[test]
    fn dimensions_parse() {
        assert_eq!("300".parse::<Dimension>().unwrap(), Dimension::Px(300));
        assert_eq!("300px".parse::<Dimension>().unwrap(), Dimension::Px(300));
        assert_eq!("35%".parse::<Dimension>().unwrap(), Dimension::Percent(35.0));
        assert_eq!("full".parse::<Dimension>().unwrap(), Dimension::Full);
        assert!("abc".parse::<Dimension>().is_err());
        assert!("150%".parse::<Dimension>().is_err());
        assert_eq!(Dimension::Percent(50.0).resolve(1080), 540);
    }

    #[test]
    fn instances_and_overrides_parse() {
        let cfg = Config::from_toml(
            r#"
            [render]
            fps = 30
            [[instance]]
            name = "bar"
            mode = "desktop"
            anchor = "top"
            height = 200
            [presets.aurora]
            speed = 1.5
            mirror = true
            "#,
        )
        .unwrap();
        assert_eq!(cfg.render.fps, 30);
        assert_eq!(cfg.instances[0].height, Dimension::Px(200));
        assert_eq!(cfg.instances[0].anchor, Anchor::Top);
        assert_eq!(cfg.presets["aurora"]["speed"], ParamValue::Float(1.5));
        assert_eq!(cfg.presets["aurora"]["mirror"], ParamValue::Bool(true));
    }

    #[test]
    fn rejects_bad_values() {
        assert!(Config::from_toml("[render]\nfps = 0").is_err());
        assert!(Config::from_toml("[analysis]\nfft_size = 1000").is_err());
        assert!(Config::from_toml("[[instance]]\nname='a'\n[[instance]]\nname='a'").is_err());
    }
}
