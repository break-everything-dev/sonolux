//! Preset (visualization) manifests and the preset library.
//!
//! A preset is a directory containing `preset.toml` plus GLSL files. Built-in
//! presets live in the repository's `presets/` directory and are embedded in
//! the binary; users can add or override presets in
//! `$XDG_DATA_HOME/sonolux/presets/<id>/`. Directories starting with `_` are
//! special: `_lib/` holds shared GLSL include files and `_palettes.toml`
//! defines the colour palettes.
//!
//! See `docs/dev/presets.md` for the authoring guide.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::config::{InstanceConfig, Mode, PlaylistConfig};
use crate::palette::{Palette, PaletteFile};

pub mod limits;

/// Errors raised while loading or validating presets.
#[derive(Debug, Clone, thiserror::Error, PartialEq)]
pub enum PresetError {
    /// A file could not be read.
    #[error("{path}: {message}")]
    Io {
        /// File involved.
        path: String,
        /// Error text.
        message: String,
    },
    /// `preset.toml` is malformed.
    #[error("{preset}: invalid preset.toml: {message}")]
    Manifest {
        /// Preset id or directory.
        preset: String,
        /// Error text.
        message: String,
    },
    /// The manifest is well-formed but inconsistent.
    #[error("{preset}: {message}")]
    Invalid {
        /// Preset id.
        preset: String,
        /// Error text.
        message: String,
    },
    /// An `#include` could not be resolved.
    #[error("{preset}: cannot resolve #include \"{include}\" in {file}")]
    Include {
        /// Preset id.
        preset: String,
        /// File containing the include.
        file: String,
        /// Requested include.
        include: String,
    },
}

/// Broad family of a preset, used for grouping in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    /// Classic spectrum displays (bars, radial, wave, graph...).
    Classic,
    /// Media-player-era psychedelic visuals (feedback, warps, plasma).
    Retro,
    /// New, modern visualizations.
    #[default]
    Modern,
}

impl fmt::Display for Category {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Classic => "classic",
            Self::Retro => "retro",
            Self::Modern => "modern",
        })
    }
}

/// Rough GPU cost, shown in the UI and used to pick defaults on weak hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cost {
    /// Cheap enough for integrated GPUs at 4K.
    Low,
    /// Typical.
    #[default]
    Medium,
    /// Raymarching / simulations; consider `render_scale` < 1.
    High,
}

/// A parameter value (from `preset.toml`, the config file or IPC).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ParamValue {
    /// Boolean switch.
    Bool(bool),
    /// Integer.
    Int(i64),
    /// Floating point.
    Float(f32),
    /// Text: a colour (`"#rrggbb"`) or a palette id.
    Text(String),
}

impl ParamValue {
    /// Numeric value, if this is a number or bool (bool maps to 0/1).
    pub fn as_f32(&self) -> Option<f32> {
        match *self {
            Self::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
            Self::Int(i) => Some(i as f32),
            Self::Float(f) => Some(f),
            Self::Text(_) => None,
        }
    }
}

impl std::str::FromStr for ParamValue {
    type Err = String;

    /// Parse a value typed by a user (`sonolux param`, `--param`, the GUI):
    /// `true`/`on`/`yes` and `false`/`off`/`no`, integers, finite floats,
    /// and anything else as text (a colour such as `#ff8800`). The preset's
    /// [`ParamSpec::coerce`] then converts it to the parameter's kind.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let t = s.trim();
        if t.is_empty() {
            return Err("empty value".into());
        }
        Ok(match t {
            "true" | "on" | "yes" => Self::Bool(true),
            "false" | "off" | "no" => Self::Bool(false),
            _ => {
                if let Ok(i) = t.parse::<i64>() {
                    Self::Int(i)
                } else if let Some(f) = t.parse::<f32>().ok().filter(|f| f.is_finite()) {
                    Self::Float(f)
                } else {
                    Self::Text(t.to_owned())
                }
            }
        })
    }
}

impl fmt::Display for ParamValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(b) => write!(f, "{b}"),
            Self::Int(i) => write!(f, "{i}"),
            Self::Float(x) => write!(f, "{x}"),
            Self::Text(s) => f.write_str(s),
        }
    }
}

/// Kind of a user-tweakable parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ParamKind {
    /// `uniform float p_<id>`.
    Float,
    /// `uniform int p_<id>`.
    Int,
    /// `uniform bool p_<id>`.
    Bool,
    /// `uniform vec3 p_<id>` (linear-ish RGB 0..1, from `"#rrggbb"`).
    Color,
}

/// A user-tweakable parameter, exposed to GLSL as `uniform <type> p_<id>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamSpec {
    /// Identifier (`[a-z][a-z0-9_]*`).
    pub id: String,
    /// Human-readable label.
    pub label: String,
    /// Kind.
    pub kind: ParamKind,
    /// Default value.
    pub default: ParamValue,
    /// Minimum (numeric kinds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    /// Maximum (numeric kinds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
    /// UI step (numeric kinds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f32>,
    /// Longer help text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl ParamSpec {
    /// GLSL uniform name for this parameter.
    pub fn uniform_name(&self) -> String {
        format!("p_{}", self.id)
    }

    /// The default, in the form [`Self::coerce`] gives values.
    pub fn default_value(&self) -> ParamValue {
        self.coerce(&self.default).unwrap_or_else(|_| self.default.clone())
    }

    /// Convert and clamp `value` to this parameter's kind and range.
    pub fn coerce(&self, value: &ParamValue) -> Result<ParamValue, String> {
        let clamp = |x: f32| {
            let x = self.min.map_or(x, |m| x.max(m));
            self.max.map_or(x, |m| x.min(m))
        };
        if value.as_f32().is_some_and(|x| !x.is_finite()) {
            return Err(format!("{}: expected a finite number, got {value}", self.id));
        }
        match (self.kind, value) {
            (ParamKind::Float, v) => v
                .as_f32()
                .map(|x| ParamValue::Float(clamp(x)))
                .ok_or_else(|| format!("{}: expected a number, got {v}", self.id)),
            (ParamKind::Int, v) => v
                .as_f32()
                .map(|x| ParamValue::Int(clamp(x.round()) as i64))
                .ok_or_else(|| format!("{}: expected an integer, got {v}", self.id)),
            (ParamKind::Bool, ParamValue::Bool(b)) => Ok(ParamValue::Bool(*b)),
            (ParamKind::Bool, ParamValue::Text(s)) => match s.as_str() {
                "true" | "on" | "yes" | "1" => Ok(ParamValue::Bool(true)),
                "false" | "off" | "no" | "0" => Ok(ParamValue::Bool(false)),
                _ => Err(format!("{}: expected true/false, got {s}", self.id)),
            },
            (ParamKind::Bool, v) => v
                .as_f32()
                .map(|x| ParamValue::Bool(x != 0.0))
                .ok_or_else(|| format!("{}: expected true/false", self.id)),
            (ParamKind::Color, ParamValue::Text(s)) => crate::palette::Rgb::from_hex(s)
                .map(|_| ParamValue::Text(s.clone()))
                .ok_or_else(|| format!("{}: expected a colour like \"#ff8800\", got {s}", self.id)),
            (ParamKind::Color, v) => Err(format!("{}: expected a colour like \"#ff8800\", got {v}", self.id)),
        }
    }
}

/// Texture format of an offscreen buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BufferFormat {
    /// 8 bits per channel.
    Rgba8,
    /// Half-float; use for HDR, simulations and trails.
    #[default]
    Rgba16f,
    /// Full float; use only when precision matters (positions, fluid sims).
    Rgba32f,
}

/// Texture filtering for a buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Filter {
    /// Bilinear.
    #[default]
    Linear,
    /// Nearest texel.
    Nearest,
}

/// Texture wrapping for a buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wrap {
    /// Clamp to edge.
    #[default]
    Clamp,
    /// Repeat.
    Repeat,
    /// Mirrored repeat.
    Mirror,
}

/// An offscreen render target a preset can draw into and sample from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BufferSpec {
    /// Identifier; exposed to GLSL as `uniform sampler2D <id>`.
    pub id: String,
    /// Size relative to the output (ignored when `size` is set).
    #[serde(default = "one")]
    pub scale: f32,
    /// Fixed size in texels, e.g. a simulation grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    /// Texture format.
    #[serde(default)]
    pub format: BufferFormat,
    /// Filtering.
    #[serde(default)]
    pub filter: Filter,
    /// Wrapping.
    #[serde(default)]
    pub wrap: Wrap,
    /// Keep contents between frames. A pass that targets this buffer and also
    /// lists it in `inputs` reads the previous frame (ping-pong).
    #[serde(default)]
    pub persistent: bool,
}

fn one() -> f32 {
    1.0
}

/// Primitive type for geometry passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Primitive {
    /// Triangles (default; a full-screen pass uses one big triangle).
    #[default]
    Triangles,
    /// Triangle strip.
    TriangleStrip,
    /// Points (`gl_PointSize` is enabled).
    Points,
    /// Independent lines.
    Lines,
    /// Connected line strip.
    LineStrip,
}

/// Blending for a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Blend {
    /// Overwrite.
    #[default]
    None,
    /// Straight alpha over.
    Alpha,
    /// Premultiplied alpha over.
    Premultiplied,
    /// Additive (glows, particles).
    Add,
    /// Screen.
    Screen,
    /// Per-channel maximum.
    Max,
}

/// One render pass.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassSpec {
    /// Optional label for logs and errors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Vertex shader file. Absent = built-in full-screen triangle providing `vUv`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertex: Option<String>,
    /// Fragment shader file.
    pub fragment: String,
    /// Buffer id to draw into; absent = the preset's output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Buffers sampled by this pass (bound as `uniform sampler2D <id>`).
    #[serde(default)]
    pub inputs: Vec<String>,
    /// Primitive type (geometry passes).
    #[serde(default)]
    pub primitive: Primitive,
    /// Vertices per instance (default 3 for the full-screen triangle).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertices: Option<u32>,
    /// Instance count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instances: Option<u32>,
    /// Take the instance count from an int parameter instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instances_param: Option<String>,
    /// Blending.
    #[serde(default)]
    pub blend: Blend,
    /// Clear the target to this RGBA before drawing. Default: output and
    /// non-persistent buffers are cleared to transparent black; persistent
    /// buffers are not cleared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear: Option<[f32; 4]>,
    /// Run this pass only when this bool parameter is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_param: Option<String>,
    /// Run the pass this many times in a row each frame (1..=64). A pass
    /// that reads its own target ping-pongs between runs, so `repeat = 8`
    /// is eight simulation steps per frame.
    #[serde(default = "one_u32", skip_serializing_if = "is_one_u32")]
    pub repeat: u32,
}

fn one_u32() -> u32 {
    1
}

fn is_one_u32(v: &u32) -> bool {
    *v == 1
}

/// Look settings a preset suggests; global config can override them.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetDefaults {
    /// Palette id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<String>,
    /// Bloom strength.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bloom: Option<f32>,
    /// Vignette strength.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vignette: Option<f32>,
    /// Film grain strength.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grain: Option<f32>,
    /// Chromatic aberration strength.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chromatic_aberration: Option<f32>,
}

/// Contents of `preset.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetManifest {
    /// Unique id; must equal the directory name (`[a-z0-9][a-z0-9-]*`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// One-sentence description.
    pub description: String,
    /// Author.
    #[serde(default = "default_author")]
    pub author: String,
    /// SPDX licence of the preset's files.
    #[serde(default = "default_license")]
    pub license: String,
    /// Family.
    #[serde(default)]
    pub category: Category,
    /// Free-form tags (e.g. "calm", "energetic", "particles").
    #[serde(default)]
    pub tags: Vec<String>,
    /// Output has meaningful alpha, so it works as a transparent desktop layer.
    #[serde(default)]
    pub transparent: bool,
    /// GPU cost hint.
    #[serde(default)]
    pub cost: Cost,
    /// Manifest format version (currently 1).
    #[serde(default = "manifest_version")]
    pub version: u32,
    /// Suggested look.
    #[serde(default)]
    pub defaults: PresetDefaults,
    /// Seconds into the test song at which `sonolux render --thumbnails`
    /// takes this preset's gallery thumbnail (default: a lively moment of
    /// the song chosen by the renderer). Finite and at least 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_time: Option<f32>,
    /// Parameters (`[[param]]`).
    #[serde(default, rename = "param")]
    pub params: Vec<ParamSpec>,
    /// Offscreen buffers (`[[buffer]]`).
    #[serde(default, rename = "buffer")]
    pub buffers: Vec<BufferSpec>,
    /// Passes in execution order (`[[pass]]`); the last one must target the output.
    #[serde(rename = "pass")]
    pub passes: Vec<PassSpec>,
}

fn default_author() -> String {
    "Sonolux contributors".into()
}
fn default_license() -> String {
    "MIT".into()
}
fn manifest_version() -> u32 {
    1
}

/// Where a preset was loaded from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "path")]
pub enum PresetOrigin {
    /// Embedded in the binary.
    Builtin,
    /// Loaded from a user directory.
    User(PathBuf),
}

/// A loaded, validated preset.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    /// The manifest.
    pub manifest: PresetManifest,
    /// Shader sources by file name (as referenced from the manifest).
    pub files: BTreeMap<String, String>,
    /// Where it came from.
    pub origin: PresetOrigin,
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn is_preset_id(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Preset {
    /// Parse and validate a preset from its manifest text and files.
    pub fn from_parts(
        dir_name: &str,
        manifest_toml: &str,
        files: BTreeMap<String, String>,
        origin: PresetOrigin,
    ) -> Result<Self, PresetError> {
        let manifest: PresetManifest = toml::from_str(manifest_toml)
            .map_err(|e| PresetError::Manifest { preset: dir_name.to_owned(), message: e.to_string() })?;
        let preset = Self { manifest, files, origin };
        preset.validate(dir_name)?;
        Ok(preset)
    }

    /// Load a preset from a directory on disk.
    pub fn load_dir(dir: &Path) -> Result<Self, PresetError> {
        let dir_name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
        let io = |path: &Path, e: std::io::Error| PresetError::Io {
            path: path.display().to_string(),
            message: e.to_string(),
        };
        let manifest_path = dir.join("preset.toml");
        let manifest = std::fs::read_to_string(&manifest_path).map_err(|e| io(&manifest_path, e))?;
        let mut files = BTreeMap::new();
        for entry in std::fs::read_dir(dir).map_err(|e| io(dir, e))? {
            let path = entry.map_err(|e| io(dir, e))?.path();
            let is_shader =
                matches!(path.extension().and_then(|e| e.to_str()), Some("frag" | "vert" | "glsl"));
            if is_shader {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
                // Do not read an absurdly large file into memory to reject it later.
                let len = std::fs::metadata(&path).map_err(|e| io(&path, e))?.len();
                if len > limits::MAX_FILE_BYTES {
                    return Err(PresetError::Invalid {
                        preset: dir_name,
                        message: format!(
                            "{name}: {} KiB is over the {} KiB file limit",
                            len >> 10,
                            limits::MAX_FILE_BYTES >> 10
                        ),
                    });
                }
                files.insert(name, std::fs::read_to_string(&path).map_err(|e| io(&path, e))?);
            }
        }
        Self::from_parts(&dir_name, &manifest, files, PresetOrigin::User(dir.to_owned()))
    }

    /// The preset id.
    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    /// Look up a parameter by id.
    pub fn param(&self, id: &str) -> Option<&ParamSpec> {
        self.manifest.params.iter().find(|p| p.id == id)
    }

    /// Default values of all parameters.
    pub fn default_params(&self) -> BTreeMap<String, ParamValue> {
        self.manifest.params.iter().map(|p| (p.id.clone(), p.default.clone())).collect()
    }

    fn invalid(&self, message: impl Into<String>) -> PresetError {
        PresetError::Invalid { preset: self.manifest.id.clone(), message: message.into() }
    }

    fn validate(&self, dir_name: &str) -> Result<(), PresetError> {
        let m = &self.manifest;
        if m.id != dir_name {
            return Err(self.invalid(format!("id {:?} must match directory name {dir_name:?}", m.id)));
        }
        if !is_preset_id(&m.id) {
            return Err(self.invalid("id must be lowercase letters, digits and dashes"));
        }
        if m.version != 1 {
            return Err(self.invalid(format!("unsupported manifest version {}", m.version)));
        }
        if let Some(t) = m.thumbnail_time {
            if !t.is_finite() || t < 0.0 {
                return Err(self.invalid(format!("thumbnail_time must be a number of seconds >= 0, got {t}")));
            }
        }
        let mut param_ids = BTreeSet::new();
        for p in &m.params {
            if !is_identifier(&p.id) {
                return Err(self.invalid(format!("param id {:?} must match [a-z][a-z0-9_]*", p.id)));
            }
            if !param_ids.insert(p.id.as_str()) {
                return Err(self.invalid(format!("duplicate param {:?}", p.id)));
            }
            if let (Some(lo), Some(hi)) = (p.min, p.max) {
                if lo > hi {
                    return Err(self.invalid(format!("param {:?}: min > max", p.id)));
                }
            }
            p.coerce(&p.default).map_err(|e| self.invalid(format!("default: {e}")))?;
        }
        let mut buffer_ids = BTreeSet::new();
        for b in &m.buffers {
            if !is_identifier(&b.id) {
                return Err(self.invalid(format!("buffer id {:?} must match [a-z][a-z0-9_]*", b.id)));
            }
            if b.id.starts_with("u") && b.id.chars().nth(1).is_some_and(|c| c.is_ascii_uppercase()) {
                return Err(self.invalid("buffer ids must not shadow built-in u* names"));
            }
            if !buffer_ids.insert(b.id.as_str()) {
                return Err(self.invalid(format!("duplicate buffer {:?}", b.id)));
            }
            if !(0.05..=2.0).contains(&b.scale) {
                return Err(self.invalid(format!("buffer {:?}: scale must be 0.05..=2", b.id)));
            }
            if let Some([w, h]) = b.size {
                if w == 0 || h == 0 || w > 8192 || h > 8192 {
                    return Err(self.invalid(format!("buffer {:?}: size out of range", b.id)));
                }
            }
        }
        let Some(last) = m.passes.last() else {
            return Err(self.invalid("at least one [[pass]] is required"));
        };
        if last.target.is_some() {
            return Err(self.invalid("the last pass must draw to the output (no `target`)"));
        }
        for (i, pass) in m.passes.iter().enumerate() {
            let label = pass.name.clone().unwrap_or_else(|| format!("pass {i}"));
            for file in pass.vertex.iter().chain(std::iter::once(&pass.fragment)) {
                if !self.files.contains_key(file) {
                    return Err(self.invalid(format!("{label}: missing shader file {file:?}")));
                }
            }
            if let Some(t) = &pass.target {
                if !buffer_ids.contains(t.as_str()) {
                    return Err(self.invalid(format!("{label}: unknown target buffer {t:?}")));
                }
            }
            for input in &pass.inputs {
                if !buffer_ids.contains(input.as_str()) {
                    return Err(self.invalid(format!("{label}: unknown input buffer {input:?}")));
                }
            }
            if pass.instances.is_some() && pass.instances_param.is_some() {
                return Err(self.invalid(format!("{label}: use `instances` or `instances_param`, not both")));
            }
            if let Some(p) = &pass.instances_param {
                match self.param(p) {
                    Some(spec) if spec.kind == ParamKind::Int => {}
                    _ => {
                        return Err(
                            self.invalid(format!("{label}: instances_param {p:?} must name an int param"))
                        )
                    }
                }
            }
            if let Some(p) = &pass.enabled_param {
                match self.param(p) {
                    Some(spec) if spec.kind == ParamKind::Bool => {}
                    _ => {
                        return Err(
                            self.invalid(format!("{label}: enabled_param {p:?} must name a bool param"))
                        )
                    }
                }
            }
            if pass.vertex.is_none() && (pass.vertices.is_some() || pass.instances.is_some()) {
                return Err(
                    self.invalid(format!("{label}: `vertices`/`instances` need a custom `vertex` shader"))
                );
            }
        }
        limits::check(self).map_err(|e| self.invalid(e))
    }

    /// Return the source of `file` with `#include "name"` lines expanded.
    /// Includes resolve against this preset's files first, then the shared
    /// `_lib` files. Each include is expanded at most once (include guards are
    /// unnecessary).
    pub fn expand_source(
        &self,
        file: &str,
        shared: &BTreeMap<String, String>,
    ) -> Result<String, PresetError> {
        let mut seen = BTreeSet::new();
        let mut out = String::new();
        self.expand_into(file, shared, &mut seen, &mut out, 0)?;
        Ok(out)
    }

    fn expand_into(
        &self,
        file: &str,
        shared: &BTreeMap<String, String>,
        seen: &mut BTreeSet<String>,
        out: &mut String,
        depth: usize,
    ) -> Result<(), PresetError> {
        let source =
            self.files.get(file).or_else(|| shared.get(file)).ok_or_else(|| PresetError::Include {
                preset: self.manifest.id.clone(),
                file: file.to_owned(),
                include: file.to_owned(),
            })?;
        for line in source.lines() {
            let trimmed = line.trim_start();
            if let Some(rest) = trimmed.strip_prefix("#include") {
                let name = rest.trim().trim_matches(|c| c == '"' || c == '<' || c == '>');
                if depth > 16 {
                    return Err(self.invalid(format!("#include nesting too deep at {name:?}")));
                }
                if !self.files.contains_key(name) && !shared.contains_key(name) {
                    return Err(PresetError::Include {
                        preset: self.manifest.id.clone(),
                        file: file.to_owned(),
                        include: name.to_owned(),
                    });
                }
                if seen.insert(name.to_owned()) {
                    self.expand_into(name, shared, seen, out, depth + 1)?;
                }
                out.push('\n');
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        Ok(())
    }
}

/// All presets, shared GLSL includes and palettes available to the renderer.
#[derive(Debug, Clone, Default)]
pub struct PresetLibrary {
    presets: BTreeMap<String, Arc<Preset>>,
    includes: BTreeMap<String, String>,
    palettes: BTreeMap<String, Palette>,
    /// Curated default playlists by kind (`desktop`, `fullscreen`), from `_playlists.toml`.
    playlists: BTreeMap<String, Vec<String>>,
    errors: Vec<PresetError>,
}

/// `playlist.presets = ["all"]`: every suitable preset, not the curated list.
pub const ALL_PRESETS: &str = "all";

/// `_playlists.toml`: the curated presets an instance rotates through when
/// `playlist.presets` is empty. Window instances use the `fullscreen` list.
///
/// ```toml
/// [desktop]
/// presets = ["radial", "silk", "bars"]
/// [fullscreen]
/// presets = ["aurora", "hyperspace"]
/// ```
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlaylistsFile {
    #[serde(default)]
    desktop: Option<CuratedList>,
    #[serde(default)]
    fullscreen: Option<CuratedList>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CuratedList {
    presets: Vec<String>,
}

#[cfg(feature = "builtin-presets")]
static BUILTIN: include_dir::Dir<'static> = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../../presets");

impl PresetLibrary {
    /// An empty library (for tests and tools).
    pub fn empty() -> Self {
        Self::default()
    }

    /// The presets compiled into the binary. Broken built-in presets are
    /// reported in [`PresetLibrary::errors`] (and fail the test suite).
    #[cfg(feature = "builtin-presets")]
    pub fn builtin() -> Self {
        let mut lib = Self::default();
        for entry in BUILTIN.entries() {
            match entry {
                include_dir::DirEntry::File(f) if f.path() == Path::new("_palettes.toml") => {
                    lib.add_palettes_text(f.contents_utf8().unwrap_or_default(), "builtin _palettes.toml");
                }
                include_dir::DirEntry::File(f) if f.path() == Path::new("_playlists.toml") => {
                    lib.add_playlists_text(f.contents_utf8().unwrap_or_default(), "builtin _playlists.toml");
                }
                include_dir::DirEntry::Dir(d) => {
                    let name = d.path().file_name().and_then(|n| n.to_str()).unwrap_or_default();
                    if name == "_lib" {
                        for f in d.files() {
                            let fname = f.path().file_name().and_then(|n| n.to_str()).unwrap_or_default();
                            lib.includes
                                .insert(fname.to_owned(), f.contents_utf8().unwrap_or_default().to_owned());
                        }
                    } else if !name.starts_with('_') {
                        lib.add_result(Self::builtin_preset(name, d));
                    }
                }
                include_dir::DirEntry::File(_) => {}
            }
        }
        lib
    }

    #[cfg(feature = "builtin-presets")]
    fn builtin_preset(name: &str, dir: &include_dir::Dir<'_>) -> Result<Preset, PresetError> {
        let manifest = dir
            .get_file(dir.path().join("preset.toml"))
            .and_then(|f| f.contents_utf8())
            .ok_or_else(|| PresetError::Io {
                path: format!("presets/{name}/preset.toml"),
                message: "missing or not UTF-8".into(),
            })?;
        let files = dir
            .files()
            .filter(|f| {
                matches!(f.path().extension().and_then(|e| e.to_str()), Some("frag" | "vert" | "glsl"))
            })
            .map(|f| {
                let fname = f.path().file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
                (fname, f.contents_utf8().unwrap_or_default().to_owned())
            })
            .collect();
        Preset::from_parts(name, manifest, files, PresetOrigin::Builtin)
    }

    /// Built-in presets plus presets from `user_dirs` (later directories
    /// override earlier ones and built-ins with the same id). Each user dir
    /// may also contain `_lib/` includes, a `_palettes.toml` and a
    /// `_playlists.toml` (its lists replace the built-in ones of the same
    /// kind). Unknown ids in the curated playlists are logged and skipped.
    #[cfg(feature = "builtin-presets")]
    pub fn load(user_dirs: &[PathBuf]) -> Self {
        let mut lib = Self::builtin();
        for dir in user_dirs {
            lib.add_dir(dir);
        }
        for (kind, id) in lib.unknown_curated() {
            tracing::warn!("_playlists.toml [{kind}]: unknown preset {id:?} (skipped)");
        }
        lib
    }

    /// `(kind, id)` of curated playlist entries that name no loaded preset.
    pub fn unknown_curated(&self) -> Vec<(String, String)> {
        self.playlists
            .iter()
            .flat_map(|(kind, ids)| ids.iter().map(move |id| (kind, id)))
            .filter(|(_, id)| self.get(id).is_none())
            .map(|(kind, id)| (kind.clone(), id.clone()))
            .collect()
    }

    /// The curated list for an instance mode (window instances use the
    /// `fullscreen` list), if one is defined.
    pub fn curated(&self, mode: Mode) -> Option<&[String]> {
        let kind = if mode == Mode::Desktop { "desktop" } else { "fullscreen" };
        self.playlists.get(kind).map(Vec::as_slice)
    }

    /// Is `id` in one of the curated lists?
    pub fn is_curated(&self, id: &str) -> bool {
        self.playlists.values().flatten().any(|p| p == id)
    }

    /// Replace the curated list of `kind` (`desktop` or `fullscreen`).
    pub fn set_curated(&mut self, kind: &str, presets: Vec<String>) {
        self.playlists.insert(kind.to_owned(), presets);
    }

    fn add_playlists_text(&mut self, text: &str, origin: &str) {
        match toml::from_str::<PlaylistsFile>(text) {
            Ok(file) => {
                for (kind, list) in [("desktop", file.desktop), ("fullscreen", file.fullscreen)] {
                    if let Some(list) = list {
                        self.playlists.insert(kind.to_owned(), list.presets);
                    }
                }
            }
            Err(e) => {
                tracing::warn!("{origin}: {e}");
                self.errors.push(PresetError::Io { path: origin.to_owned(), message: e.to_string() });
            }
        }
    }

    /// Add every preset found under `dir` (missing directory is fine).
    pub fn add_dir(&mut self, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        for path in paths {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
            if path.is_file() && (name == "_palettes.toml" || name == "_playlists.toml") {
                match std::fs::read_to_string(&path) {
                    Ok(text) if name == "_palettes.toml" => {
                        self.add_palettes_text(&text, &path.display().to_string());
                    }
                    Ok(text) => self.add_playlists_text(&text, &path.display().to_string()),
                    Err(e) => self
                        .errors
                        .push(PresetError::Io { path: path.display().to_string(), message: e.to_string() }),
                }
            } else if path.is_dir() && name == "_lib" {
                if let Ok(files) = std::fs::read_dir(&path) {
                    for f in files.filter_map(Result::ok) {
                        let p = f.path();
                        if let (Some(n), Ok(text)) =
                            (p.file_name().and_then(|n| n.to_str()), std::fs::read_to_string(&p))
                        {
                            self.includes.insert(n.to_owned(), text);
                        }
                    }
                }
            } else if path.is_dir() && !name.starts_with('_') && !name.starts_with('.') {
                self.add_result(Preset::load_dir(&path));
            }
        }
    }

    fn add_result(&mut self, result: Result<Preset, PresetError>) {
        match result {
            Ok(p) => self.insert(p),
            Err(e) => {
                tracing::warn!("skipping preset: {e}");
                self.errors.push(e);
            }
        }
    }

    fn add_palettes_text(&mut self, text: &str, origin: &str) {
        match PaletteFile::parse(text) {
            Ok(palettes) => {
                for p in palettes {
                    self.palettes.insert(p.id.clone(), p);
                }
            }
            Err(message) => {
                tracing::warn!("{origin}: {message}");
                self.errors.push(PresetError::Io { path: origin.to_owned(), message });
            }
        }
    }

    /// Insert or replace a preset.
    pub fn insert(&mut self, preset: Preset) {
        self.presets.insert(preset.manifest.id.clone(), Arc::new(preset));
    }

    /// Insert or replace a shared include file.
    pub fn insert_include(&mut self, name: impl Into<String>, source: impl Into<String>) {
        self.includes.insert(name.into(), source.into());
    }

    /// Insert or replace a palette.
    pub fn insert_palette(&mut self, palette: Palette) {
        self.palettes.insert(palette.id.clone(), palette);
    }

    /// Preset by id.
    pub fn get(&self, id: &str) -> Option<&Arc<Preset>> {
        self.presets.get(id)
    }

    /// All presets, sorted by id.
    pub fn iter(&self) -> impl Iterator<Item = &Arc<Preset>> {
        self.presets.values()
    }

    /// All preset ids, sorted.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.presets.keys().map(String::as_str)
    }

    /// Number of presets.
    pub fn len(&self) -> usize {
        self.presets.len()
    }

    /// True when there are no presets.
    pub fn is_empty(&self) -> bool {
        self.presets.is_empty()
    }

    /// Shared include files (`_lib/`).
    pub fn includes(&self) -> &BTreeMap<String, String> {
        &self.includes
    }

    /// Palette by id.
    pub fn palette(&self, id: &str) -> Option<&Palette> {
        self.palettes.get(id)
    }

    /// All palettes, sorted by id.
    pub fn palettes(&self) -> impl Iterator<Item = &Palette> {
        self.palettes.values()
    }

    /// Problems found while loading (bad user presets are skipped, not fatal).
    pub fn errors(&self) -> &[PresetError] {
        &self.errors
    }

    /// Expand a preset file's includes using this library's shared files.
    pub fn expand(&self, preset: &Preset, file: &str) -> Result<String, PresetError> {
        preset.expand_source(file, &self.includes)
    }

    /// Presets an instance may rotate through, minus exclusions, and for
    /// desktop mode only transparent presets unless the instance allows
    /// opaque ones. Which presets:
    ///
    /// * `playlist.presets` lists them (in that order);
    /// * `["all"]` ([`ALL_PRESETS`]): every preset, in library order;
    /// * empty: the curated list for the instance's mode (`_playlists.toml`),
    ///   falling back to every preset when there is none or nothing in it
    ///   suits the instance.
    pub fn candidates(&self, playlist: &PlaylistConfig, instance: &InstanceConfig) -> Vec<String> {
        // Desktop layers show what is behind them, and so does a picture
        // under the visuals: opaque presets would hide it.
        let see_through = (instance.mode == Mode::Desktop || instance.background_image.is_some())
            && !instance.allow_opaque_presets;
        let suitable = |ids: &mut dyn Iterator<Item = &str>| -> Vec<String> {
            ids.filter(|id| self.get(id).is_some())
                .filter(|id| !playlist.exclude.iter().any(|x| x == id))
                .filter(|id| !see_through || self.get(id).is_some_and(|p| p.manifest.transparent))
                .map(str::to_owned)
                .collect()
        };
        if playlist.presets.iter().any(|p| p == ALL_PRESETS) {
            return suitable(&mut self.ids());
        }
        if !playlist.presets.is_empty() {
            return suitable(&mut playlist.presets.iter().map(String::as_str));
        }
        let curated = self
            .curated(if see_through { Mode::Desktop } else { instance.mode })
            .map(|list| suitable(&mut list.iter().map(String::as_str)))
            .unwrap_or_default();
        if curated.is_empty() {
            suitable(&mut self.ids())
        } else {
            curated
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"
        id = "demo"
        name = "Demo"
        description = "Test preset"
        transparent = true
        [[param]]
        id = "speed"
        label = "Speed"
        kind = "float"
        default = 1.0
        min = 0.0
        max = 2.0
        [[buffer]]
        id = "trail"
        persistent = true
        [[pass]]
        fragment = "trail.frag"
        target = "trail"
        inputs = ["trail"]
        [[pass]]
        fragment = "main.frag"
        inputs = ["trail"]
    "#;

    fn files() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("trail.frag".into(), "#include \"noise.glsl\"\nvoid main(){}".into()),
            ("main.frag".into(), "#include \"noise.glsl\"\n#include \"noise.glsl\"\nvoid main(){}".into()),
        ])
    }

    #[test]
    fn parses_and_validates() {
        let p = Preset::from_parts("demo", MANIFEST, files(), PresetOrigin::Builtin).unwrap();
        assert_eq!(p.manifest.passes.len(), 2);
        assert_eq!(p.param("speed").unwrap().uniform_name(), "p_speed");
    }

    #[test]
    fn id_must_match_directory() {
        let err = Preset::from_parts("other", MANIFEST, files(), PresetOrigin::Builtin).unwrap_err();
        assert!(matches!(err, PresetError::Invalid { .. }));
    }

    #[test]
    fn missing_file_is_rejected() {
        let mut f = files();
        f.remove("main.frag");
        assert!(Preset::from_parts("demo", MANIFEST, f, PresetOrigin::Builtin).is_err());
    }

    #[test]
    fn includes_expand_once() {
        let p = Preset::from_parts("demo", MANIFEST, files(), PresetOrigin::Builtin).unwrap();
        let shared = BTreeMap::from([("noise.glsl".to_owned(), "float noise(){return 0.0;}".to_owned())]);
        let src = p.expand_source("main.frag", &shared).unwrap();
        assert_eq!(src.matches("float noise").count(), 1);
        assert!(p.expand_source("main.frag", &BTreeMap::new()).is_err());
    }

    #[test]
    fn coerce_clamps_and_converts() {
        let p = Preset::from_parts("demo", MANIFEST, files(), PresetOrigin::Builtin).unwrap();
        let speed = p.param("speed").unwrap();
        assert_eq!(speed.coerce(&ParamValue::Int(5)).unwrap(), ParamValue::Float(2.0));
        assert!(speed.coerce(&ParamValue::Text("fast".into())).is_err());
        assert!(speed.coerce(&ParamValue::Float(f32::NAN)).is_err());
        assert!(speed.coerce(&ParamValue::Float(f32::INFINITY)).is_err());
    }

    #[test]
    fn thumbnail_time_is_optional_and_validated() {
        let p = Preset::from_parts("demo", MANIFEST, files(), PresetOrigin::Builtin).unwrap();
        assert_eq!(p.manifest.thumbnail_time, None);
        let with = |t: &str| {
            let manifest = MANIFEST.replacen(
                "transparent = true",
                &format!("transparent = true\nthumbnail_time = {t}"),
                1,
            );
            Preset::from_parts("demo", &manifest, files(), PresetOrigin::Builtin)
        };
        assert_eq!(with("33.5").unwrap().manifest.thumbnail_time, Some(33.5));
        for bad in ["-1.0", "nan", "inf"] {
            assert!(with(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn param_values_parse_from_user_text() {
        let parse = |s: &str| s.parse::<ParamValue>();
        assert_eq!(parse("off"), Ok(ParamValue::Bool(false)));
        assert_eq!(parse(" yes "), Ok(ParamValue::Bool(true)));
        assert_eq!(parse("-3"), Ok(ParamValue::Int(-3)));
        assert_eq!(parse("2.5"), Ok(ParamValue::Float(2.5)));
        assert_eq!(parse("#ff8800"), Ok(ParamValue::Text("#ff8800".into())));
        assert_eq!(parse("nan"), Ok(ParamValue::Text("nan".into())), "never a NaN float");
        assert!(parse("  ").is_err());
    }

    fn library_of(presets: &[(&str, bool)]) -> PresetLibrary {
        let mut lib = PresetLibrary::empty();
        for (id, transparent) in presets {
            let manifest = format!(
                "id = \"{id}\"\nname = \"{id}\"\ndescription = \"t\"\ntransparent = {transparent}\n\
                 [[pass]]\nfragment = \"m.frag\"\n"
            );
            let files = BTreeMap::from([("m.frag".to_owned(), String::new())]);
            lib.insert(Preset::from_parts(id, &manifest, files, PresetOrigin::Builtin).unwrap());
        }
        lib
    }

    #[test]
    fn curated_playlists_pick_the_defaults() {
        let mut lib = library_of(&[("a", true), ("b", true), ("c", false), ("d", false)]);
        let desktop = InstanceConfig::default();
        let full = InstanceConfig { mode: Mode::Fullscreen, ..InstanceConfig::default() };
        let window = InstanceConfig { mode: Mode::Window, ..InstanceConfig::default() };
        let mut playlist = PlaylistConfig::default();
        // No curated lists: everything that suits the instance.
        assert_eq!(lib.candidates(&playlist, &desktop), ["a", "b"]);
        assert_eq!(lib.candidates(&playlist, &full), ["a", "b", "c", "d"]);

        lib.add_playlists_text(
            "[desktop]\npresets = [\"b\", \"ghost\"]\n[fullscreen]\npresets = [\"d\", \"a\"]\n",
            "test",
        );
        assert_eq!(lib.unknown_curated(), [("desktop".to_owned(), "ghost".to_owned())]);
        assert_eq!(lib.candidates(&playlist, &desktop), ["b"], "unknown ids are skipped");
        let pictured = InstanceConfig { background_image: Some("sky.png".into()), ..full.clone() };
        assert_eq!(
            lib.candidates(&playlist, &pictured),
            ["b"],
            "a picture under the visuals: see-through only"
        );
        assert_eq!(lib.candidates(&playlist, &full), ["d", "a"], "in the curated order");
        assert_eq!(lib.candidates(&playlist, &window), ["d", "a"], "windows use the fullscreen list");

        // Exclusions apply; a curated list with nothing suitable left falls back to all.
        playlist.exclude = vec!["b".into()];
        assert_eq!(lib.candidates(&playlist, &desktop), ["a"]);
        playlist.exclude.clear();

        // "all" and explicit lists override the curated ones.
        playlist.presets = vec![ALL_PRESETS.into()];
        assert_eq!(lib.candidates(&playlist, &full), ["a", "b", "c", "d"]);
        playlist.presets = vec!["c".into(), "a".into(), "nope".into()];
        assert_eq!(lib.candidates(&playlist, &full), ["c", "a"]);
        assert_eq!(lib.candidates(&playlist, &desktop), ["a"]);

        // A user file replaces only the lists it defines; bad files are reported.
        lib.add_playlists_text("[fullscreen]\npresets = [\"c\"]\n", "user");
        playlist.presets.clear();
        assert_eq!(lib.candidates(&playlist, &full), ["c"]);
        assert_eq!(lib.candidates(&playlist, &desktop), ["b"]);
        lib.add_playlists_text("[party]\npresets = []\n", "bad");
        assert_eq!(lib.errors().len(), 1);
    }

    #[cfg(feature = "builtin-presets")]
    #[test]
    fn builtin_curated_playlists_are_valid() {
        let lib = PresetLibrary::builtin();
        assert!(lib.unknown_curated().is_empty(), "{:?}", lib.unknown_curated());
        let desktop = lib.curated(Mode::Desktop).unwrap();
        assert!(!desktop.is_empty() && !lib.curated(Mode::Fullscreen).unwrap().is_empty());
        for id in desktop {
            assert!(lib.get(id).unwrap().manifest.transparent, "{id} in [desktop] is not desktop-ready");
        }
    }

    #[cfg(feature = "builtin-presets")]
    #[test]
    fn builtin_presets_all_load() {
        let lib = PresetLibrary::builtin();
        assert!(lib.errors().is_empty(), "broken built-in presets: {:#?}", lib.errors());
        for preset in lib.iter() {
            for pass in &preset.manifest.passes {
                for file in pass.vertex.iter().chain(std::iter::once(&pass.fragment)) {
                    lib.expand(preset, file).unwrap();
                }
            }
            if let Some(pal) = &preset.manifest.defaults.palette {
                assert!(lib.palette(pal).is_some(), "{}: unknown palette {pal}", preset.id());
            }
        }
    }
}
