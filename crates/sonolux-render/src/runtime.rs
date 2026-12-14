//! Runtime state of one active preset: compiled passes, offscreen buffers,
//! parameters and its HDR output target.
//!
//! Semantics (see `docs/dev/presets.md`):
//!
//! * Buffers are sized from the preset's output (`scale`) or fixed (`size`)
//!   and recreated when the output size changes (persistent contents are
//!   carried over by a filtered blit).
//! * A pass that targets a buffer and also lists it in `inputs` reads the
//!   previous contents and writes the other half of a ping-pong pair.
//!   Passes that only write a buffer draw onto its current contents.
//! * `repeat = N` runs a pass N times in a row, exactly like N consecutive
//!   copies of it (so a ping-pong pass steps N times per frame).
//! * Default clears happen once per frame, before the first pass that draws
//!   into a target: the output and non-persistent buffers are cleared to
//!   transparent black, persistent buffers are kept. An explicit `clear`
//!   clears before that pass every time.

use std::sync::Arc;

use glow::HasContext;
use sonolux_core::preset::limits::{self, MAX_BUFFER_BYTES, MAX_DRAW_VERTICES, MAX_INSTANCES};
use sonolux_core::preset::{
    Blend, BufferFormat, BufferSpec, Filter, ParamKind, ParamSpec, ParamValue, Preset, PresetLibrary,
    Primitive, Wrap,
};

use crate::audio_tex::AudioTextures;
use crate::gl_util::{
    bind_texture_unit, clear_bound, compile_shader, link_program, uniform, RenderTarget, Sampling, TexFormat,
};
use crate::settings::{PostValues, RenderSettings};
use crate::shader::{self, AssembledPass, FIRST_INPUT_UNIT};
use crate::ubo::{bind_block, FrameUbo, FrameUniforms};
use crate::RenderError;

/// Output format of every preset (HDR, premultiplied alpha).
pub(crate) const SCENE_FORMAT: TexFormat = TexFormat::RGBA16F;

/// Buffer memory allowed at the real output size. The loader budgets
/// presets at 4K and `render_scale` 1 ([`MAX_BUFFER_BYTES`]); this leaves
/// room for an 8K output or `render_scale` 2, and stops anything beyond.
const MAX_RUNTIME_BUFFER_BYTES: u64 = 4 * MAX_BUFFER_BYTES;

/// Texture units available to a pass (GL 3.3 guarantees 16 per stage).
const MAX_UNITS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
enum UniformValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    Vec3([f32; 3]),
}

#[derive(Debug)]
struct Param {
    spec: ParamSpec,
    value: ParamValue,
    uniform: UniformValue,
}

impl Param {
    fn new(spec: ParamSpec) -> Self {
        let value = spec.coerce(&spec.default).unwrap_or_else(|_| spec.default.clone());
        let uniform = to_uniform(&spec, &value);
        Self { spec, value, uniform }
    }

    fn set(&mut self, value: &ParamValue) -> Result<(), String> {
        let v = self.spec.coerce(value)?;
        self.uniform = to_uniform(&self.spec, &v);
        self.value = v;
        Ok(())
    }
}

fn to_uniform(spec: &ParamSpec, value: &ParamValue) -> UniformValue {
    match spec.kind {
        ParamKind::Float => UniformValue::Float(value.as_f32().unwrap_or(0.0)),
        ParamKind::Int => UniformValue::Int(value.as_f32().unwrap_or(0.0) as i32),
        ParamKind::Bool => UniformValue::Bool(value.as_f32().is_some_and(|x| x != 0.0)),
        ParamKind::Color => {
            let rgb = match value {
                ParamValue::Text(s) => sonolux_core::palette::Rgb::from_hex(s).map(|c| c.0),
                _ => None,
            };
            UniformValue::Vec3(rgb.unwrap_or([0.0; 3]))
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Instances {
    Fixed(i32),
    Param(usize),
}

#[derive(Debug)]
struct Pass {
    label: String,
    program: glow::Program,
    target: Option<usize>,
    inputs: Vec<usize>,
    reads_own_target: bool,
    mode: u32,
    vertices: i32,
    instances: Instances,
    blend: Blend,
    clear: Option<[f32; 4]>,
    enabled_param: Option<usize>,
    param_locations: Vec<Option<glow::UniformLocation>>,
    vertex_count_loc: Option<glow::UniformLocation>,
    instance_count_loc: Option<glow::UniformLocation>,
    /// Runs per frame (`repeat`) and the uniforms telling the shader which run it is.
    repeat: u32,
    repeat_index_loc: Option<glow::UniformLocation>,
    repeat_count_loc: Option<glow::UniformLocation>,
    /// Parameter version last uploaded to this program.
    uploaded_version: u64,
    /// UBO slot of the current frame.
    slot: usize,
}

#[derive(Debug)]
struct Buffer {
    spec: BufferSpec,
    targets: Vec<RenderTarget>,
    front: usize,
    /// Drawn into during the current frame (for default clears).
    touched: bool,
}

impl Buffer {
    fn size_for(spec: &BufferSpec, output: (u32, u32)) -> (u32, u32) {
        match spec.size {
            Some([w, h]) => (w, h),
            None => (
                ((output.0 as f32 * spec.scale).round() as u32).max(1),
                ((output.1 as f32 * spec.scale).round() as u32).max(1),
            ),
        }
    }

    fn format(spec: &BufferSpec) -> TexFormat {
        match spec.format {
            BufferFormat::Rgba8 => TexFormat::RGBA8,
            BufferFormat::Rgba16f => TexFormat::RGBA16F,
            BufferFormat::Rgba32f => TexFormat::RGBA32F,
        }
    }

    fn sampling(spec: &BufferSpec) -> Sampling {
        let filter = match spec.filter {
            Filter::Linear => glow::LINEAR,
            Filter::Nearest => glow::NEAREST,
        };
        let wrap = match spec.wrap {
            Wrap::Clamp => glow::CLAMP_TO_EDGE,
            Wrap::Repeat => glow::REPEAT,
            Wrap::Mirror => glow::MIRRORED_REPEAT,
        };
        Sampling { filter, wrap_s: wrap, wrap_t: wrap }
    }

    fn create(
        gl: &glow::Context,
        spec: &BufferSpec,
        output: (u32, u32),
        ping_pong: bool,
    ) -> Result<Self, RenderError> {
        let (w, h) = Self::size_for(spec, output);
        let mut targets = Vec::with_capacity(2);
        for _ in 0..if ping_pong { 2 } else { 1 } {
            match RenderTarget::new(gl, w, h, Self::format(spec), Self::sampling(spec)) {
                Ok(t) => targets.push(t),
                Err(e) => {
                    targets.iter().for_each(|t| t.delete(gl));
                    return Err(e);
                }
            }
        }
        Ok(Self { spec: spec.clone(), targets, front: 0, touched: false })
    }

    fn front(&self) -> &RenderTarget {
        &self.targets[self.front]
    }

    fn back(&self) -> &RenderTarget {
        &self.targets[(self.front + 1) % self.targets.len()]
    }

    fn delete(&self, gl: &glow::Context) {
        self.targets.iter().for_each(|t| t.delete(gl));
    }
}

/// Per-frame values shared by all runtimes (filled by the renderer).
#[derive(Debug, Clone, Copy)]
pub(crate) struct FrameCommon {
    pub time: f64,
    pub music_time: f64,
    pub base: FrameUniforms,
}

/// One compiled, ready-to-draw preset.
#[derive(Debug)]
pub(crate) struct PresetRuntime {
    preset: Arc<Preset>,
    passes: Vec<Pass>,
    buffers: Vec<Buffer>,
    params: Vec<Param>,
    params_version: u64,
    output: RenderTarget,
    size: (u32, u32),
    start: Option<(f64, f64)>,
    frames: u64,
    seed: f32,
    post: PostValues,
}

impl PresetRuntime {
    /// Compile every pass and allocate buffers at `size` (the preset output size).
    pub fn new(
        gl: &glow::Context,
        library: &PresetLibrary,
        preset: Arc<Preset>,
        settings: &RenderSettings,
        size: (u32, u32),
        seed: f32,
    ) -> Result<Self, RenderError> {
        check_buffer_memory(&preset, size)?;
        let assembled = shader::assemble_preset(library, &preset)?;
        let mut params: Vec<Param> = preset.manifest.params.iter().cloned().map(Param::new).collect();
        if let Some(overrides) = settings.param_overrides.get(preset.id()) {
            for (name, value) in overrides {
                match params.iter_mut().find(|p| &p.spec.id == name) {
                    Some(p) => {
                        if let Err(e) = p.set(value) {
                            tracing::warn!("{}: ignoring config override: {e}", preset.id());
                        }
                    }
                    None => tracing::warn!("{}: config overrides unknown parameter {name:?}", preset.id()),
                }
            }
        }

        let mut passes: Vec<Pass> = Vec::with_capacity(assembled.len());
        for pass in &assembled {
            match Self::build_pass(gl, library, &preset, pass, &params) {
                Ok(p) => passes.push(p),
                Err(e) => {
                    // SAFETY: crate-wide GL contract (see gl_util).
                    passes.iter().for_each(|p| unsafe { gl.delete_program(p.program) });
                    return Err(e);
                }
            }
        }

        let mut buffers: Vec<Buffer> = Vec::with_capacity(preset.manifest.buffers.len());
        let mut result = Ok(());
        for (i, spec) in preset.manifest.buffers.iter().enumerate() {
            let ping_pong = passes.iter().any(|p| p.target == Some(i) && p.reads_own_target);
            match Buffer::create(gl, spec, size, ping_pong) {
                Ok(b) => buffers.push(b),
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        let output =
            result.and_then(|()| RenderTarget::new(gl, size.0, size.1, SCENE_FORMAT, Sampling::LINEAR_CLAMP));
        let output = match output {
            Ok(o) => o,
            Err(e) => {
                buffers.iter().for_each(|b| b.delete(gl));
                // SAFETY: crate-wide GL contract (see gl_util).
                passes.iter().for_each(|p| unsafe { gl.delete_program(p.program) });
                return Err(e);
            }
        };
        let post = settings.resolve_post(&preset.manifest.defaults);
        Ok(Self {
            preset,
            passes,
            buffers,
            params,
            params_version: 1,
            output,
            size,
            start: None,
            frames: 0,
            seed,
            post,
        })
    }

    fn build_pass(
        gl: &glow::Context,
        library: &PresetLibrary,
        preset: &Preset,
        pass: &AssembledPass,
        params: &[Param],
    ) -> Result<Pass, RenderError> {
        let spec = &preset.manifest.passes[pass.index];
        let shader_err = |file: &str, log: String| RenderError::Shader {
            preset: preset.id().to_owned(),
            pass: pass.label.clone(),
            file: file.to_owned(),
            log: log.clone() + &shader::compile_hints(library, preset, pass.index, &log),
        };
        let vs = compile_shader(gl, glow::VERTEX_SHADER, &pass.vertex.source)
            .map_err(|log| shader_err(pass.vertex.main_file(), pass.vertex.map_log(&log)))?;
        let fs = match compile_shader(gl, glow::FRAGMENT_SHADER, &pass.fragment.source) {
            Ok(fs) => fs,
            Err(log) => {
                // SAFETY: crate-wide GL contract (see gl_util).
                unsafe { gl.delete_shader(vs) };
                return Err(shader_err(pass.fragment.main_file(), pass.fragment.map_log(&log)));
            }
        };
        let files = format!("{} + {}", pass.vertex.main_file(), pass.fragment.main_file());
        let program = link_program(gl, vs, fs).map_err(|log| shader_err(&files, log))?;

        let buffer_index = |id: &str| preset.manifest.buffers.iter().position(|b| b.id == id);
        let target = spec.target.as_deref().and_then(buffer_index);
        let inputs: Vec<usize> = spec.inputs.iter().filter_map(|id| buffer_index(id)).collect();
        if FIRST_INPUT_UNIT as usize + inputs.len() > MAX_UNITS {
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe { gl.delete_program(program) };
            return Err(RenderError::Preset {
                preset: preset.id().to_owned(),
                message: format!(
                    "{}: too many inputs (max {})",
                    pass.label,
                    MAX_UNITS - FIRST_INPUT_UNIT as usize
                ),
            });
        }
        let param_index = |id: &str| params.iter().position(|p| p.spec.id == id);

        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            bind_block(gl, program);
            gl.use_program(Some(program));
            for (name, unit) in [
                ("uSpectrum", shader::UNIT_SPECTRUM),
                ("uWaveform", shader::UNIT_WAVEFORM),
                ("uHistory", shader::UNIT_HISTORY),
                ("uPalette", shader::UNIT_PALETTE),
            ] {
                gl.uniform_1_i32(uniform(gl, program, name).as_ref(), unit as i32);
            }
            for (i, id) in spec.inputs.iter().enumerate() {
                gl.uniform_1_i32(uniform(gl, program, id).as_ref(), (FIRST_INPUT_UNIT as usize + i) as i32);
            }
            gl.use_program(None);
        }

        Ok(Pass {
            label: pass.label.clone(),
            program,
            target,
            reads_own_target: target.is_some_and(|t| inputs.contains(&t)),
            inputs,
            mode: match spec.primitive {
                Primitive::Triangles => glow::TRIANGLES,
                Primitive::TriangleStrip => glow::TRIANGLE_STRIP,
                Primitive::Points => glow::POINTS,
                Primitive::Lines => glow::LINES,
                Primitive::LineStrip => glow::LINE_STRIP,
            },
            // The loader enforces these limits; clamp anyway so a preset
            // built in code cannot stall the GPU either.
            vertices: spec.vertices.unwrap_or(3).min(limits::MAX_VERTICES) as i32,
            instances: match (&spec.instances_param, spec.instances) {
                (Some(p), _) => param_index(p).map_or(Instances::Fixed(1), Instances::Param),
                (None, n) => Instances::Fixed(n.unwrap_or(1).min(MAX_INSTANCES) as i32),
            },
            blend: spec.blend,
            clear: spec.clear,
            enabled_param: spec.enabled_param.as_deref().and_then(param_index),
            param_locations: params.iter().map(|p| uniform(gl, program, &p.spec.uniform_name())).collect(),
            vertex_count_loc: uniform(gl, program, "uVertexCount"),
            instance_count_loc: uniform(gl, program, "uInstanceCount"),
            repeat: spec.repeat.clamp(1, limits::MAX_REPEAT),
            repeat_index_loc: uniform(gl, program, "uRepeatIndex"),
            repeat_count_loc: uniform(gl, program, "uRepeatCount"),
            uploaded_version: 0,
            slot: 0,
        })
    }

    pub fn id(&self) -> &str {
        self.preset.id()
    }

    /// The `uSeed` this runtime was created with.
    pub fn seed(&self) -> f32 {
        self.seed
    }

    /// The larger of `uTime` and `uMusicTime` at `time`/`music_time`
    /// (0 before the first frame).
    pub fn age(&self, time: f64, music_time: f64) -> f64 {
        self.start.map_or(0.0, |(t0, m0)| (time - t0).max(music_time - m0))
    }

    pub fn preset(&self) -> &Arc<Preset> {
        &self.preset
    }

    pub fn post(&self) -> PostValues {
        self.post
    }

    pub fn set_post(&mut self, post: PostValues) {
        self.post = post;
    }

    /// The preset's HDR output (premultiplied alpha).
    pub fn output(&self) -> &RenderTarget {
        &self.output
    }

    /// Current value of a parameter.
    pub fn param(&self, name: &str) -> Option<&ParamValue> {
        self.params.iter().find(|p| p.spec.id == name).map(|p| &p.value)
    }

    /// All parameters with their current values, in manifest order.
    pub fn params(&self) -> impl Iterator<Item = (&str, &ParamValue)> {
        self.params.iter().map(|p| (p.spec.id.as_str(), &p.value))
    }

    /// Set a parameter (coerced and clamped to its spec).
    pub fn set_param(&mut self, name: &str, value: &ParamValue) -> Result<(), RenderError> {
        let param = self.params.iter_mut().find(|p| p.spec.id == name).ok_or_else(|| {
            RenderError::UnknownParam { preset: self.preset.id().to_owned(), param: name.to_owned() }
        })?;
        param.set(value).map_err(RenderError::InvalidParam)?;
        self.params_version += 1;
        Ok(())
    }

    /// Resize the output and scale-relative buffers.
    pub fn resize(&mut self, gl: &glow::Context, size: (u32, u32)) -> Result<(), RenderError> {
        if size == self.size {
            return Ok(());
        }
        check_buffer_memory(&self.preset, size)?;
        let output = RenderTarget::new(gl, size.0, size.1, SCENE_FORMAT, Sampling::LINEAR_CLAMP)?;
        self.output.delete(gl);
        self.output = output;
        for buffer in &mut self.buffers {
            if buffer.spec.size.is_some() {
                continue;
            }
            let ping_pong = buffer.targets.len() == 2;
            let new = Buffer::create(gl, &buffer.spec, size, ping_pong)?;
            if buffer.spec.persistent {
                // Keep feedback/simulation state across the resize.
                for (old, fresh) in buffer.targets.iter().zip(&new.targets) {
                    blit(gl, old, fresh);
                }
            }
            buffer.delete(gl);
            let front = buffer.front;
            *buffer = new;
            buffer.front = front;
        }
        self.size = size;
        Ok(())
    }

    /// Reserve this frame's UBO slots (one per pass).
    pub fn prepare(&mut self, common: &FrameCommon, ubo: &mut FrameUbo) {
        let (t0, m0) = *self.start.get_or_insert((common.time, common.music_time));
        let mut u = common.base;
        u.time = (common.time - t0).max(0.0) as f32;
        u.music_time = (common.music_time - m0).max(0.0) as f32;
        u.frame = self.frames as f32;
        u.seed = self.seed;
        u.output_resolution = [self.size.0 as f32, self.size.1 as f32];
        for pass in &mut self.passes {
            let (w, h) = match pass.target {
                Some(b) => {
                    let t = self.buffers[b].front();
                    (t.width, t.height)
                }
                None => self.size,
            };
            u.resolution = [w as f32, h as f32];
            u.aspect = w as f32 / h.max(1) as f32;
            pass.slot = ubo.push(&u);
        }
    }

    /// Run all passes into [`Self::output`]. Audio textures must be bound
    /// (units 0..3) and the empty VAO bound.
    pub fn draw(&mut self, gl: &glow::Context, ubo: &FrameUbo, audio: &AudioTextures) {
        audio.bind(gl);
        let mut output_touched = false;
        for b in &mut self.buffers {
            b.touched = false;
        }
        for pass in &mut self.passes {
            if let Some(i) = pass.enabled_param {
                if self.params[i].uniform == UniformValue::Bool(false) {
                    continue;
                }
            }
            // `repeat = N` runs the pass N times in a row, exactly as N
            // copies of it would (ping-pong between runs).
            for run in 0..pass.repeat {
                // Destination and default clear.
                let dest = match pass.target {
                    None => {
                        self.output.bind(gl);
                        if !std::mem::replace(&mut output_touched, true) && pass.clear.is_none() {
                            clear_bound(gl, [0.0; 4]);
                        }
                        None
                    }
                    Some(b) => {
                        let buffer = &mut self.buffers[b];
                        let t = if pass.reads_own_target { buffer.back() } else { buffer.front() };
                        t.bind(gl);
                        let first = !std::mem::replace(&mut buffer.touched, true);
                        if first && !buffer.spec.persistent && pass.clear.is_none() {
                            clear_bound(gl, [0.0; 4]);
                        }
                        Some(b)
                    }
                };
                if let Some(c) = pass.clear {
                    clear_bound(gl, c);
                }
                for (i, &input) in pass.inputs.iter().enumerate() {
                    let tex = self.buffers[input].front().tex;
                    bind_texture_unit(gl, FIRST_INPUT_UNIT + i as u32, Some(tex));
                }
                apply_blend(gl, pass.blend);
                let instances = match pass.instances {
                    Instances::Fixed(n) => n,
                    Instances::Param(i) => match self.params[i].uniform {
                        UniformValue::Int(n) => n.clamp(0, max_instances(pass.vertices)),
                        _ => 1,
                    },
                };
                // SAFETY: crate-wide GL contract (see gl_util).
                unsafe {
                    gl.use_program(Some(pass.program));
                    ubo.bind(gl, pass.slot);
                    if pass.uploaded_version != self.params_version {
                        for (param, loc) in self.params.iter().zip(&pass.param_locations) {
                            let Some(loc) = loc.as_ref() else { continue };
                            match param.uniform {
                                UniformValue::Float(x) => gl.uniform_1_f32(Some(loc), x),
                                UniformValue::Int(x) => gl.uniform_1_i32(Some(loc), x),
                                UniformValue::Bool(b) => gl.uniform_1_i32(Some(loc), i32::from(b)),
                                UniformValue::Vec3(v) => gl.uniform_3_f32(Some(loc), v[0], v[1], v[2]),
                            }
                        }
                        pass.uploaded_version = self.params_version;
                    }
                    gl.uniform_1_i32(pass.vertex_count_loc.as_ref(), pass.vertices);
                    gl.uniform_1_i32(pass.instance_count_loc.as_ref(), instances);
                    gl.uniform_1_i32(pass.repeat_index_loc.as_ref(), run as i32);
                    gl.uniform_1_i32(pass.repeat_count_loc.as_ref(), pass.repeat as i32);
                    let points = pass.mode == glow::POINTS;
                    if points {
                        gl.enable(glow::PROGRAM_POINT_SIZE);
                    }
                    if instances > 0 && pass.vertices > 0 {
                        gl.draw_arrays_instanced(pass.mode, 0, pass.vertices, instances);
                    }
                    if points {
                        gl.disable(glow::PROGRAM_POINT_SIZE);
                    }
                }
                if tracing::enabled!(tracing::Level::TRACE) {
                    // Per-pass error checks can stall some drivers; trace only.
                    if let Some(e) = crate::gl_util::take_error(gl) {
                        tracing::trace!("{}: GL error 0x{e:x} in pass {}", self.preset.id(), pass.label);
                    }
                }
                if let Some(b) = dest {
                    if pass.reads_own_target {
                        let buffer = &mut self.buffers[b];
                        buffer.front = (buffer.front + 1) % buffer.targets.len();
                    }
                }
            }
        }
        // Leave a neutral state for the next user of the context.
        apply_blend(gl, Blend::None);
        for i in 0..self.passes.iter().map(|p| p.inputs.len()).max().unwrap_or(0) {
            bind_texture_unit(gl, FIRST_INPUT_UNIT + i as u32, None);
        }
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe { gl.use_program(None) };
        self.frames += 1;
    }

    /// Release all GL objects.
    pub fn destroy(&mut self, gl: &glow::Context) {
        for pass in &self.passes {
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe { gl.delete_program(pass.program) };
        }
        self.passes.clear();
        for b in &self.buffers {
            b.delete(gl);
        }
        self.buffers.clear();
        self.output.delete(gl);
    }
}

/// Largest instance count for a draw of `vertices` vertices per instance
/// (instance counts from parameters are clamped to it).
fn max_instances(vertices: i32) -> i32 {
    let per_draw = MAX_DRAW_VERTICES / u64::try_from(vertices.max(1)).unwrap_or(1);
    per_draw.min(u64::from(MAX_INSTANCES)) as i32
}

/// Refuse buffer sizes that would exhaust video memory at this output size.
fn check_buffer_memory(preset: &Preset, size: (u32, u32)) -> Result<(), RenderError> {
    let bytes = limits::buffer_bytes(preset, size);
    if bytes > MAX_RUNTIME_BUFFER_BYTES {
        return Err(RenderError::Preset {
            preset: preset.id().to_owned(),
            message: format!(
                "buffers need {} MiB at {}x{} (max {} MiB); lower render_scale",
                bytes >> 20,
                size.0,
                size.1,
                MAX_RUNTIME_BUFFER_BYTES >> 20
            ),
        });
    }
    Ok(())
}

/// Copy `src` into `dst` with linear filtering (sizes may differ).
fn blit(gl: &glow::Context, src: &RenderTarget, dst: &RenderTarget) {
    // SAFETY: crate-wide GL contract (see gl_util).
    unsafe {
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(src.fbo));
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(dst.fbo));
        gl.blit_framebuffer(
            0,
            0,
            src.width as i32,
            src.height as i32,
            0,
            0,
            dst.width as i32,
            dst.height as i32,
            glow::COLOR_BUFFER_BIT,
            glow::LINEAR,
        );
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    }
}

/// Configure fixed-function blending for a pass. Colours are premultiplied.
pub(crate) fn apply_blend(gl: &glow::Context, blend: Blend) {
    // SAFETY: crate-wide GL contract (see gl_util).
    unsafe {
        if blend == Blend::None {
            gl.disable(glow::BLEND);
            return;
        }
        gl.enable(glow::BLEND);
        gl.blend_equation(if blend == Blend::Max { glow::MAX } else { glow::FUNC_ADD });
        let (src_rgb, dst_rgb, src_a, dst_a) = match blend {
            Blend::Alpha => {
                (glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA)
            }
            Blend::Premultiplied => {
                (glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA)
            }
            Blend::Screen => (glow::ONE, glow::ONE_MINUS_SRC_COLOR, glow::ONE, glow::ONE_MINUS_SRC_ALPHA),
            Blend::Add | Blend::Max | Blend::None => (glow::ONE, glow::ONE, glow::ONE, glow::ONE),
        };
        gl.blend_func_separate(src_rgb, dst_rgb, src_a, dst_a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameter_instance_counts_respect_the_draw_budget() {
        assert_eq!(max_instances(3), MAX_INSTANCES as i32);
        assert_eq!(max_instances(4096), 4096);
        assert_eq!(max_instances(0), MAX_INSTANCES as i32);
        assert!(i64::from(max_instances(1000)) * 1000 <= MAX_DRAW_VERTICES as i64);
    }
}
