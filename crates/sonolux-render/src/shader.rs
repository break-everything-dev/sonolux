//! Shader assembly: prelude, shared library, `#include` expansion and
//! `#line` mapping.
//!
//! Every preset shader is compiled as
//!
//! ```text
//! #version 330 core
//! <prelude: defines, SonoluxFrame block, samplers, p_<param> uniforms, stage I/O>
//! <_lib/sonolux.glsl>
//! <the preset file, with #include "x.glsl" expanded>
//! ```
//!
//! Each piece starts with a `#line 1 <n>` directive, where `n` is a GLSL
//! *source-string number* that identifies the file. [`AssembledShader::map_log`]
//! turns compiler messages such as `2:14(7): error: ...` back into
//! `main.frag:14:7: error: ...`.
//!
//! This module needs no GL context, so tools can dump assembled sources (see
//! the `preview` example's `--dump-shaders`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use sonolux_core::preset::{ParamKind, Preset, PresetLibrary};

use crate::RenderError;

/// File name of the shared library that is included in every shader.
pub const LIBRARY_FILE: &str = "sonolux.glsl";

/// Built-in copy of `presets/_lib/sonolux.glsl`, used when a library does not
/// provide one (e.g. [`PresetLibrary::empty`] in tests).
const FALLBACK_LIBRARY: &str = include_str!("../../../presets/_lib/sonolux.glsl");

/// The vertex shader of full-screen passes: one oversized triangle
/// (`vertices = 3`) providing `vUv` in 0..1 across the target.
pub const FULLSCREEN_VERTEX: &str = "#version 330 core
out vec2 vUv;
void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    vUv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

/// The `SonoluxFrame` uniform block, exactly as documented in
/// `docs/dev/presets.md`. Its layout must match `FrameUniforms` (checked by a
/// GL test against `GL_UNIFORM_OFFSET`).
pub const FRAME_BLOCK: &str = "layout(std140) uniform SonoluxFrame {
    vec2  uResolution;
    vec2  uOutputResolution;
    float uTime;
    float uDelta;
    float uMusicTime;
    float uFrame;
    float uBass;
    float uLowMid;
    float uMid;
    float uHighMid;
    float uTreble;
    float uEnergy;
    float uBeat;
    float uBeatCount;
    float uOnset;
    float uBpm;
    float uSilence;
    float uOpacity;
    float uHistoryHead;
    float uSeed;
    float uTransparent;
    float uAspect;
    float uMusicRate;
    float uEnergyL;
    float uEnergyR;
    float uBalance;
    float uWidth;
    float uKick;
    float uSnare;
    float uHat;
    float uNote;
    float uNotePitch;
    float uNoise;
};
";

/// Texture units of the built-in samplers; buffer inputs follow from
/// [`FIRST_INPUT_UNIT`].
pub(crate) const UNIT_SPECTRUM: u32 = 0;
pub(crate) const UNIT_WAVEFORM: u32 = 1;
pub(crate) const UNIT_HISTORY: u32 = 2;
pub(crate) const UNIT_PALETTE: u32 = 3;
pub(crate) const FIRST_INPUT_UNIT: u32 = 4;

/// Shader stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Vertex shader.
    Vertex,
    /// Fragment shader.
    Fragment,
}

impl Stage {
    /// Conventional file extension (`vert` / `frag`), as glslangValidator expects.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Vertex => "vert",
            Self::Fragment => "frag",
        }
    }
}

/// A complete shader source plus the table needed to map compiler messages
/// back to files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledShader {
    /// Stage.
    pub stage: Stage,
    /// Full GLSL source, starting with `#version 330 core`.
    pub source: String,
    /// File label for each GLSL source-string number (index = number).
    pub files: Vec<String>,
}

impl AssembledShader {
    /// The preset file this shader was built from (the main file, not an include).
    pub fn main_file(&self) -> &str {
        self.files.get(2).or(self.files.first()).map(String::as_str).unwrap_or("?")
    }

    /// Rewrite a compiler log so locations name files instead of
    /// source-string numbers. Understands the Mesa (`0:12(5):`), glslang /
    /// AMD (`ERROR: 0:12:`) and NVIDIA (`0(12) :`) formats; other lines are
    /// kept unchanged.
    pub fn map_log(&self, log: &str) -> String {
        let mut out = String::with_capacity(log.len());
        for line in log.lines() {
            out.push_str(&self.map_line(line));
            out.push('\n');
        }
        out
    }

    fn file_name(&self, index: &str) -> Option<&str> {
        index.parse::<usize>().ok().and_then(|i| self.files.get(i)).map(String::as_str)
    }

    fn map_line(&self, line: &str) -> String {
        // Optional severity prefix (glslang / AMD style).
        let (prefix, rest) = ["ERROR: ", "WARNING: ", "error: ", "warning: "]
            .iter()
            .find_map(|p| line.strip_prefix(p).map(|r| (*p, r)))
            .unwrap_or(("", line));
        let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
        let n = digits(rest);
        if n == 0 {
            return line.to_owned();
        }
        let (src, after) = rest.split_at(n);
        let Some(file) = self.file_name(src) else {
            return line.to_owned();
        };
        // Mesa "S:L(C): msg" and glslang "S:L: msg".
        if let Some(after) = after.strip_prefix(':') {
            let m = digits(after);
            if m > 0 {
                let (lineno, tail) = after.split_at(m);
                if let Some(t) = tail.strip_prefix('(') {
                    let c = digits(t);
                    if c > 0 && t[c..].starts_with(')') {
                        return format!("{prefix}{file}:{lineno}:{}{}", &t[..c], &t[c + 1..]);
                    }
                }
                return format!("{prefix}{file}:{lineno}{tail}");
            }
        }
        // NVIDIA "S(L) : msg".
        if let Some(after) = after.strip_prefix('(') {
            let m = digits(after);
            if m > 0 && after[m..].starts_with(')') {
                return format!("{prefix}{file}:{}{}", &after[..m], &after[m + 1..]);
            }
        }
        line.to_owned()
    }
}

/// Both stages of one pass, ready to compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledPass {
    /// Index in the manifest's `[[pass]]` list.
    pub index: usize,
    /// Label for messages: the pass `name`, or `pass <index>`.
    pub label: String,
    /// Vertex stage (the engine's full-screen triangle for full-screen passes).
    pub vertex: AssembledShader,
    /// Fragment stage.
    pub fragment: AssembledShader,
}

/// Label used for a pass in logs and errors.
pub fn pass_label(preset: &Preset, index: usize) -> String {
    preset.manifest.passes.get(index).and_then(|p| p.name.clone()).unwrap_or_else(|| format!("pass {index}"))
}

/// Assemble every pass of `preset`.
pub fn assemble_preset(library: &PresetLibrary, preset: &Preset) -> Result<Vec<AssembledPass>, RenderError> {
    (0..preset.manifest.passes.len()).map(|i| assemble_pass(library, preset, i)).collect()
}

/// Assemble both stages of pass `index` of `preset`.
pub fn assemble_pass(
    library: &PresetLibrary,
    preset: &Preset,
    index: usize,
) -> Result<AssembledPass, RenderError> {
    let pass = preset.manifest.passes.get(index).ok_or_else(|| RenderError::Preset {
        preset: preset.id().to_owned(),
        message: format!("no pass {index}"),
    })?;
    let label = pass_label(preset, index);
    let geometry = pass.vertex.is_some();
    let vertex = match &pass.vertex {
        Some(file) => assemble_stage(library, preset, file, Stage::Vertex, geometry, &pass.inputs)?,
        None => AssembledShader {
            stage: Stage::Vertex,
            source: FULLSCREEN_VERTEX.to_owned(),
            files: vec!["<engine full-screen vertex shader>".into()],
        },
    };
    let fragment = assemble_stage(library, preset, &pass.fragment, Stage::Fragment, geometry, &pass.inputs)?;
    Ok(AssembledPass { index, label, vertex, fragment })
}

fn assemble_stage(
    library: &PresetLibrary,
    preset: &Preset,
    file: &str,
    stage: Stage,
    geometry: bool,
    inputs: &[String],
) -> Result<AssembledShader, RenderError> {
    let mut source = String::with_capacity(16 * 1024);
    let mut files = vec!["<prelude>".to_owned()];
    source.push_str("#version 330 core\n#line 1 0\n");
    write_prelude(&mut source, preset, stage, geometry, inputs);

    let includes = library.includes();
    let lib_source = includes.get(LIBRARY_FILE).map_or(FALLBACK_LIBRARY, String::as_str);
    files.push(format!("_lib/{LIBRARY_FILE}"));
    source.push_str("#line 1 1\n");
    source.push_str(lib_source);
    if !lib_source.ends_with('\n') {
        source.push('\n');
    }

    let mut expander = Expander { preset, includes, files, seen: BTreeSet::new(), out: source };
    expander.seen.insert(LIBRARY_FILE.to_owned());
    expander.seen.insert(file.to_owned());
    expander.expand(file, 0)?;
    Ok(AssembledShader { stage, source: expander.out, files: expander.files })
}

fn write_prelude(out: &mut String, preset: &Preset, stage: Stage, geometry: bool, inputs: &[String]) {
    // `write!` to a String cannot fail; the results are ignored on purpose.
    out.push_str("#define SONOLUX 1\n");
    out.push_str(match stage {
        Stage::Vertex => "#define SONOLUX_VERTEX 1\n",
        Stage::Fragment => "#define SONOLUX_FRAGMENT 1\n",
    });
    out.push_str(FRAME_BLOCK);
    out.push_str(
        "uniform sampler2D uSpectrum;\nuniform sampler2D uWaveform;\n\
         uniform sampler2D uHistory;\nuniform sampler2D uPalette;\n",
    );
    for p in &preset.manifest.params {
        let ty = match p.kind {
            ParamKind::Float => "float",
            ParamKind::Int => "int",
            ParamKind::Bool => "bool",
            ParamKind::Color => "vec3",
        };
        let _ = writeln!(out, "uniform {ty} p_{};", p.id);
    }
    for input in inputs {
        let _ = writeln!(out, "uniform sampler2D {input};");
    }
    // Which run of a `repeat`ed pass this is (0..uRepeatCount-1).
    out.push_str("uniform int uRepeatIndex;\nuniform int uRepeatCount;\n");
    match stage {
        Stage::Vertex => out.push_str("uniform int uVertexCount;\nuniform int uInstanceCount;\n"),
        Stage::Fragment => {
            if !geometry {
                out.push_str("in vec2 vUv;\n");
            }
            out.push_str("out vec4 fragColor;\n");
        }
    }
}

/// GLSL keywords and reserved words that fit the `[a-z][a-z0-9_]*` id
/// syntax: GLSL 3.30 plus the words later versions reserve, which some
/// compilers already reject (`sample`, `patch`, `buffer`...). A buffer id
/// becomes a GLSL identifier as is, so none of these work as one.
pub const GLSL_RESERVED: &[&str] = &[
    "active",
    "asm",
    "atomic_uint",
    "attribute",
    "bool",
    "break",
    "buffer",
    "bvec2",
    "bvec3",
    "bvec4",
    "case",
    "cast",
    "centroid",
    "class",
    "coherent",
    "common",
    "const",
    "continue",
    "default",
    "discard",
    "dmat2",
    "dmat3",
    "dmat4",
    "do",
    "double",
    "dvec2",
    "dvec3",
    "dvec4",
    "else",
    "enum",
    "extern",
    "external",
    "false",
    "filter",
    "fixed",
    "flat",
    "float",
    "for",
    "fvec2",
    "fvec3",
    "fvec4",
    "goto",
    "half",
    "highp",
    "hvec2",
    "hvec3",
    "hvec4",
    "if",
    "in",
    "inline",
    "inout",
    "input",
    "int",
    "interface",
    "invariant",
    "isampler2d",
    "ivec2",
    "ivec3",
    "ivec4",
    "layout",
    "long",
    "lowp",
    "mat2",
    "mat3",
    "mat4",
    "mediump",
    "namespace",
    "noinline",
    "noperspective",
    "out",
    "output",
    "packed",
    "partition",
    "patch",
    "precise",
    "precision",
    "public",
    "readonly",
    "resource",
    "restrict",
    "return",
    "sample",
    "shared",
    "short",
    "sizeof",
    "smooth",
    "static",
    "struct",
    "subroutine",
    "superp",
    "switch",
    "template",
    "this",
    "true",
    "typedef",
    "uint",
    "union",
    "unsigned",
    "using",
    "uvec2",
    "uvec3",
    "uvec4",
    "varying",
    "vec2",
    "vec3",
    "vec4",
    "void",
    "volatile",
    "while",
    "writeonly",
];

/// GLSL built-in functions with lower-case names: a buffer with one of
/// these ids hides the function in every pass that reads it.
const GLSL_FUNCTIONS: &[&str] = &[
    "abs",
    "acos",
    "acosh",
    "asin",
    "asinh",
    "atan",
    "atanh",
    "ceil",
    "clamp",
    "cos",
    "cosh",
    "cross",
    "degrees",
    "determinant",
    "distance",
    "dot",
    "exp",
    "exp2",
    "faceforward",
    "floor",
    "fract",
    "fwidth",
    "inverse",
    "inversesqrt",
    "isinf",
    "isnan",
    "length",
    "log",
    "log2",
    "max",
    "min",
    "mix",
    "mod",
    "modf",
    "normalize",
    "not",
    "pow",
    "radians",
    "reflect",
    "refract",
    "round",
    "sign",
    "sin",
    "sinh",
    "smoothstep",
    "sqrt",
    "step",
    "tan",
    "tanh",
    "texture",
    "transpose",
    "trunc",
];

/// Names a buffer id must not take because they are already GLSL keywords,
/// built-ins or functions of the shared library: why, or `None` if fine.
pub fn buffer_id_problem(library: &PresetLibrary, id: &str) -> Option<String> {
    if GLSL_RESERVED.contains(&id) {
        Some(format!("`{id}` is a GLSL keyword or reserved word"))
    } else if id.starts_with("gl_") || id.contains("__") {
        Some(format!("`{id}`: names starting with `gl_` or containing `__` are reserved in GLSL"))
    } else if GLSL_FUNCTIONS.contains(&id) {
        Some(format!("`{id}` is a GLSL built-in function"))
    } else if library_names(library).any(|n| n == id) {
        Some(format!("`{id}` is a function or constant of the shared library (_lib/{LIBRARY_FILE})"))
    } else {
        None
    }
}

/// Names defined at the top level of the shared library (functions,
/// constants and macros), found by a light scan of its source.
fn library_names(library: &PresetLibrary) -> impl Iterator<Item = &str> {
    let source = library.includes().get(LIBRARY_FILE).map_or(FALLBACK_LIBRARY, String::as_str);
    source.lines().filter_map(top_level_name)
}

/// The name a top-level line of GLSL defines: `#define NAME ...`,
/// `const TYPE NAME = ...` or `TYPE NAME(...` (a function).
fn top_level_name(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix("#define ") {
        return rest.split(|c: char| c.is_whitespace() || c == '(').next();
    }
    if !line.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let line = line.strip_prefix("const ").unwrap_or(line);
    let mut words = line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty());
    let _type = words.next()?;
    words.next()
}

/// Extra lines for a failed compile of pass `index`: likely causes that
/// the driver's message does not spell out (an empty string when none).
///
/// * A buffer sampled in a pass that does not list it in `inputs` is an
///   undeclared identifier there: say so.
/// * A buffer id that is a GLSL keyword, a built-in or a library name
///   breaks the prelude's `uniform sampler2D <id>;`: say which.
pub fn compile_hints(library: &PresetLibrary, preset: &Preset, index: usize, log: &str) -> String {
    let Some(pass) = preset.manifest.passes.get(index) else { return String::new() };
    let mut hints = String::new();
    for buffer in &preset.manifest.buffers {
        let id = buffer.id.as_str();
        let declared = pass.inputs.iter().any(|i| i == id);
        if !declared && mentions_undeclared(log, id) {
            let _ = writeln!(
                hints,
                "hint: buffer `{id}` is not in this pass's `inputs`. Buffer samplers are declared \
                 only in passes that list them: add inputs = [..., \"{id}\"] to the [[pass]]."
            );
        }
        if declared {
            if let Some(problem) = buffer_id_problem(library, id) {
                let _ = writeln!(hints, "hint: buffer id {problem}; rename the buffer.");
            }
        }
    }
    hints
}

/// Whether a compiler log reports `id` as undeclared (Mesa writes
/// `` `id' ``, glslang and NVIDIA `'id'` or `"id"`).
fn mentions_undeclared(log: &str, id: &str) -> bool {
    let quoted = [format!("`{id}'"), format!("'{id}'"), format!("\"{id}\"")];
    log.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        (lower.contains("undeclared") || lower.contains("undefined") || lower.contains("not declared"))
            && quoted.iter().any(|q| line.contains(q.as_str()))
    })
}

/// `#include` expansion with `#line` directives. Mirrors
/// `sonolux_core::preset::Preset::expand_source`: preset files first, then
/// the shared `_lib/` files, each file included at most once.
struct Expander<'a> {
    preset: &'a Preset,
    includes: &'a BTreeMap<String, String>,
    files: Vec<String>,
    seen: BTreeSet<String>,
    out: String,
}

impl Expander<'_> {
    fn expand(&mut self, file: &str, depth: usize) -> Result<(), RenderError> {
        let (source, label) = if let Some(s) = self.preset.files.get(file) {
            (s, file.to_owned())
        } else if let Some(s) = self.includes.get(file) {
            (s, format!("_lib/{file}"))
        } else {
            return Err(RenderError::Preset {
                preset: self.preset.id().to_owned(),
                message: format!("cannot find shader file {file:?}"),
            });
        };
        let index = self.files.len();
        self.files.push(label.clone());
        let _ = writeln!(self.out, "#line 1 {index}");
        for (n, line) in source.lines().enumerate() {
            let Some(rest) = line.trim_start().strip_prefix("#include") else {
                self.out.push_str(line);
                self.out.push('\n');
                continue;
            };
            let name = rest.trim().trim_matches(|c| c == '"' || c == '<' || c == '>');
            if depth > 16 {
                return Err(RenderError::Preset {
                    preset: self.preset.id().to_owned(),
                    message: format!("{label}:{}: #include nesting too deep", n + 1),
                });
            }
            if !self.preset.files.contains_key(name) && !self.includes.contains_key(name) {
                return Err(RenderError::Preset {
                    preset: self.preset.id().to_owned(),
                    message: format!("{label}:{}: cannot resolve #include \"{name}\"", n + 1),
                });
            }
            if self.seen.insert(name.to_owned()) {
                self.expand(name, depth + 1)?;
                // Resume numbering on the line after the #include.
                let _ = writeln!(self.out, "#line {} {index}", n + 2);
            } else {
                // Already included: keep a blank line so numbering stays aligned.
                self.out.push('\n');
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::preset::PresetOrigin;

    const MANIFEST: &str = r##"
        id = "demo"
        name = "Demo"
        description = "Test"
        [[param]]
        id = "speed"
        label = "Speed"
        kind = "float"
        default = 1.0
        [[param]]
        id = "tint"
        label = "Tint"
        kind = "color"
        default = "#ff8800"
        [[buffer]]
        id = "trail"
        persistent = true
        [[pass]]
        name = "sim"
        fragment = "sim.frag"
        target = "trail"
        inputs = ["trail"]
        [[pass]]
        name = "dots"
        vertex = "dots.vert"
        fragment = "dots.frag"
        target = "trail"
        vertices = 4
        primitive = "triangle-strip"
        [[pass]]
        fragment = "main.frag"
        inputs = ["trail"]
    "##;

    fn preset() -> Preset {
        let files = BTreeMap::from([
            ("sim.frag".to_owned(), "#include \"util.glsl\"\nvoid main() { fragColor = vec4(1.0); }\n".to_owned()),
            ("util.glsl".to_owned(), "float helper() { return 1.0; }\n".to_owned()),
            ("dots.vert".to_owned(), "void main() { gl_Position = vec4(0.0); }\n".to_owned()),
            ("dots.frag".to_owned(), "void main() { fragColor = vec4(1.0); }\n".to_owned()),
            (
                "main.frag".to_owned(),
                "#include \"util.glsl\"\n#include \"util.glsl\"\nvoid main() { fragColor = texture(trail, vUv); }\n"
                    .to_owned(),
            ),
        ]);
        Preset::from_parts("demo", MANIFEST, files, PresetOrigin::Builtin).unwrap()
    }

    #[test]
    fn prelude_declares_params_inputs_and_io() {
        let lib = PresetLibrary::empty();
        let passes = assemble_preset(&lib, &preset()).unwrap();
        let sim = &passes[0].fragment.source;
        assert!(sim.starts_with("#version 330 core\n"));
        assert!(sim.contains("uniform float p_speed;"));
        assert!(sim.contains("uniform vec3 p_tint;"));
        assert!(sim.contains("uniform sampler2D trail;"));
        assert!(sim.contains("in vec2 vUv;"));
        assert!(sim.contains("float spectrum(float x)"), "library is included");
        // Geometry pass: no vUv, vertex stage gets counts.
        assert!(!passes[1].fragment.source.contains("in vec2 vUv;"));
        assert!(passes[1].vertex.source.contains("uniform int uInstanceCount;"));
        assert!(!passes[1].fragment.source.contains("uniform sampler2D trail;"));
        // Full-screen pass uses the engine vertex shader.
        assert_eq!(passes[2].vertex.source, FULLSCREEN_VERTEX);
        assert_eq!(passes[2].label, "pass 2");
    }

    #[test]
    fn includes_are_expanded_once_with_line_directives() {
        let lib = PresetLibrary::empty();
        let pass = assemble_pass(&lib, &preset(), 2).unwrap();
        let src = &pass.fragment.source;
        assert_eq!(src.matches("float helper()").count(), 1);
        assert_eq!(pass.fragment.files, ["<prelude>", "_lib/sonolux.glsl", "main.frag", "util.glsl"]);
        assert!(src.contains("#line 1 3\nfloat helper()"));
        assert!(src.contains("#line 2 2\n\nvoid main()"));
    }

    #[test]
    fn missing_include_is_an_error() {
        let mut p = preset();
        p.files.insert("main.frag".into(), "#include \"nope.glsl\"\nvoid main(){}\n".into());
        let err = assemble_pass(&PresetLibrary::empty(), &p, 2).unwrap_err();
        assert!(err.to_string().contains("nope.glsl"), "{err}");
    }

    #[test]
    fn hints_for_undeclared_buffers_and_bad_ids() {
        let lib = PresetLibrary::empty();
        let p = preset();
        // Pass 1 ("dots") draws into `trail` but does not read it.
        let mesa = "0:3(30): error: `trail' undeclared\n";
        let hint = compile_hints(&lib, &p, 1, mesa);
        assert!(hint.contains("buffer `trail` is not in this pass's `inputs`"), "{hint}");
        let glslang = "ERROR: 2:3: 'trail' : undeclared identifier\n";
        assert!(compile_hints(&lib, &p, 1, glslang).contains("not in this pass's `inputs`"));
        // Declared in pass 2: no such hint, and unrelated logs give none.
        assert_eq!(compile_hints(&lib, &p, 2, mesa), "");
        assert_eq!(compile_hints(&lib, &p, 1, "0:3(1): error: syntax error\n"), "");

        for (id, why) in [
            ("sample", "reserved word"),
            ("centroid", "reserved word"),
            ("gl_trail", "reserved in GLSL"),
            ("a__b", "reserved in GLSL"),
            ("mix", "built-in function"),
            ("noise", "shared library"),
            ("palette", "shared library"),
            ("pi", ""),
        ] {
            let problem = buffer_id_problem(&lib, id).unwrap_or_default();
            assert!(problem.contains(why), "{id}: {problem:?}");
            assert_eq!(problem.is_empty(), why.is_empty(), "{id}");
        }
        assert_eq!(top_level_name("const float TAU = 6.28;"), Some("TAU"));
        assert_eq!(top_level_name("vec3 palette(float t) {"), Some("palette"));
        assert_eq!(top_level_name("#define SL_X(a) a"), Some("SL_X"));
        assert_eq!(top_level_name("    float local = 1.0;"), None);
    }

    #[test]
    fn maps_compiler_logs() {
        let shader = AssembledShader {
            stage: Stage::Fragment,
            source: String::new(),
            files: vec!["<prelude>".into(), "_lib/sonolux.glsl".into(), "main.frag".into()],
        };
        assert_eq!(
            shader.map_log("2:14(7): error: `foo' undeclared"),
            "main.frag:14:7: error: `foo' undeclared\n"
        );
        assert_eq!(
            shader.map_log("ERROR: 2:3: 'x' : undeclared identifier"),
            "ERROR: main.frag:3: 'x' : undeclared identifier\n"
        );
        assert_eq!(shader.map_log("2(9) : error C1008: undefined"), "main.frag:9 : error C1008: undefined\n");
        assert_eq!(shader.map_log("warning: something"), "warning: something\n");
        assert_eq!(shader.map_log("7:1(1): unknown file"), "7:1(1): unknown file\n");
    }
}
