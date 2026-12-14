//! Thin helpers over glow: texture formats, render targets and programs.
//!
//! Every glow call is `unsafe` because it calls into the driver. The safety
//! contract is the same everywhere in this crate: the `glow::Context` is
//! current on this thread, and we only pass objects created by that context
//! that have not been deleted.

use glow::HasContext;

use crate::RenderError;

/// Texture storage description.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TexFormat {
    pub internal: u32,
    pub format: u32,
    pub ty: u32,
}

impl TexFormat {
    pub const RGBA8: Self = Self { internal: glow::RGBA8, format: glow::RGBA, ty: glow::UNSIGNED_BYTE };
    pub const RGBA16F: Self = Self { internal: glow::RGBA16F, format: glow::RGBA, ty: glow::HALF_FLOAT };
    pub const RGBA32F: Self = Self { internal: glow::RGBA32F, format: glow::RGBA, ty: glow::FLOAT };
    pub const RG32F: Self = Self { internal: glow::RG32F, format: glow::RG, ty: glow::FLOAT };
    pub const R16F: Self = Self { internal: glow::R16F, format: glow::RED, ty: glow::HALF_FLOAT };
}

/// Sampling parameters of a texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sampling {
    pub filter: u32,
    pub wrap_s: u32,
    pub wrap_t: u32,
}

impl Sampling {
    pub const LINEAR_CLAMP: Self =
        Self { filter: glow::LINEAR, wrap_s: glow::CLAMP_TO_EDGE, wrap_t: glow::CLAMP_TO_EDGE };
}

/// Create a 2D texture with undefined (or zeroed, when `zero` is set) contents.
pub(crate) fn create_texture(
    gl: &glow::Context,
    width: u32,
    height: u32,
    format: TexFormat,
    sampling: Sampling,
) -> Result<glow::Texture, RenderError> {
    // SAFETY: see module docs.
    unsafe {
        let tex = gl.create_texture().map_err(RenderError::Gl)?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, sampling.filter as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, sampling.filter as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, sampling.wrap_s as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, sampling.wrap_t as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, 0);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            format.internal as i32,
            width.max(1) as i32,
            height.max(1) as i32,
            0,
            format.format,
            format.ty,
            glow::PixelUnpackData::Slice(None),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(tex)
    }
}

/// A texture with a framebuffer that renders into it.
#[derive(Debug)]
pub(crate) struct RenderTarget {
    pub fbo: glow::Framebuffer,
    pub tex: glow::Texture,
    pub width: u32,
    pub height: u32,
}

impl RenderTarget {
    /// Create a target cleared to transparent black.
    pub fn new(
        gl: &glow::Context,
        width: u32,
        height: u32,
        format: TexFormat,
        sampling: Sampling,
    ) -> Result<Self, RenderError> {
        let (width, height) = (width.max(1), height.max(1));
        let tex = create_texture(gl, width, height, format, sampling)?;
        // SAFETY: see module docs.
        unsafe {
            let fbo = match gl.create_framebuffer() {
                Ok(fbo) => fbo,
                Err(e) => {
                    gl.delete_texture(tex);
                    return Err(RenderError::Gl(e));
                }
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            if status != glow::FRAMEBUFFER_COMPLETE {
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                gl.delete_framebuffer(fbo);
                gl.delete_texture(tex);
                return Err(RenderError::Gl(format!(
                    "framebuffer incomplete (status 0x{status:x}) for {width}x{height} format 0x{:x}",
                    format.internal
                )));
            }
            let target = Self { fbo, tex, width, height };
            target.clear(gl, [0.0; 4]);
            Ok(target)
        }
    }

    /// Bind as the draw framebuffer and set the viewport to cover it.
    pub fn bind(&self, gl: &glow::Context) {
        // SAFETY: see module docs.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.viewport(0, 0, self.width as i32, self.height as i32);
        }
    }

    /// Clear to `color` (binds the target).
    pub fn clear(&self, gl: &glow::Context, color: [f32; 4]) {
        self.bind(gl);
        clear_bound(gl, color);
    }

    /// Delete the GL objects.
    pub fn delete(&self, gl: &glow::Context) {
        // SAFETY: see module docs.
        unsafe {
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.tex);
        }
    }
}

/// Clear the bound framebuffer's colour to `color`.
pub(crate) fn clear_bound(gl: &glow::Context, color: [f32; 4]) {
    // SAFETY: see module docs.
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.color_mask(true, true, true, true);
        gl.clear_color(color[0], color[1], color[2], color[3]);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
}

/// Compile one shader stage. On failure returns the driver's info log.
pub(crate) fn compile_shader(gl: &glow::Context, stage: u32, source: &str) -> Result<glow::Shader, String> {
    // SAFETY: see module docs.
    unsafe {
        let shader = gl.create_shader(stage)?;
        gl.shader_source(shader, source);
        gl.compile_shader(shader);
        if gl.get_shader_compile_status(shader) {
            Ok(shader)
        } else {
            let log = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            Err(if log.trim().is_empty() { "compilation failed (no log)".into() } else { log })
        }
    }
}

/// Link a program from compiled shaders. The shaders are detached and
/// deleted either way.
pub(crate) fn link_program(
    gl: &glow::Context,
    vertex: glow::Shader,
    fragment: glow::Shader,
) -> Result<glow::Program, String> {
    // SAFETY: see module docs.
    unsafe {
        let program = match gl.create_program() {
            Ok(p) => p,
            Err(e) => {
                gl.delete_shader(vertex);
                gl.delete_shader(fragment);
                return Err(e);
            }
        };
        gl.attach_shader(program, vertex);
        gl.attach_shader(program, fragment);
        gl.link_program(program);
        let ok = gl.get_program_link_status(program);
        gl.detach_shader(program, vertex);
        gl.detach_shader(program, fragment);
        gl.delete_shader(vertex);
        gl.delete_shader(fragment);
        if ok {
            Ok(program)
        } else {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            Err(if log.trim().is_empty() { "link failed (no log)".into() } else { log })
        }
    }
}

/// Compile and link an engine-internal program (sources are trusted; errors
/// are engine bugs and reported verbatim).
pub(crate) fn engine_program(
    gl: &glow::Context,
    name: &str,
    vertex: &str,
    fragment: &str,
) -> Result<glow::Program, RenderError> {
    let err = |stage: &str, log: String| RenderError::Gl(format!("internal shader {name} ({stage}): {log}"));
    let vs = compile_shader(gl, glow::VERTEX_SHADER, vertex).map_err(|l| err("vertex", l))?;
    let fs = match compile_shader(gl, glow::FRAGMENT_SHADER, fragment) {
        Ok(fs) => fs,
        Err(l) => {
            // SAFETY: see module docs.
            unsafe { gl.delete_shader(vs) };
            return Err(err("fragment", l));
        }
    };
    link_program(gl, vs, fs).map_err(|l| err("link", l))
}

/// Look up a uniform location (None when the uniform is unused or absent).
pub(crate) fn uniform(
    gl: &glow::Context,
    program: glow::Program,
    name: &str,
) -> Option<glow::UniformLocation> {
    // SAFETY: see module docs.
    unsafe { gl.get_uniform_location(program, name) }
}

/// Bind `tex` to texture unit `unit`.
pub(crate) fn bind_texture_unit(gl: &glow::Context, unit: u32, tex: Option<glow::Texture>) {
    // SAFETY: see module docs.
    unsafe {
        gl.active_texture(glow::TEXTURE0 + unit);
        gl.bind_texture(glow::TEXTURE_2D, tex);
    }
}

/// Drain the GL error queue, returning the first error (if any).
pub(crate) fn take_error(gl: &glow::Context) -> Option<u32> {
    let mut first = None;
    // SAFETY: see module docs. Bounded loop in case the driver keeps reporting.
    unsafe {
        for _ in 0..16 {
            let e = gl.get_error();
            if e == glow::NO_ERROR {
                break;
            }
            first.get_or_insert(e);
        }
    }
    first
}
