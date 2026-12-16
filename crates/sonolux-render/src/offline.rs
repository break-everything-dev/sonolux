//! Headless rendering through EGL (no window system needed).
//!
//! Display selection, in order: Mesa's surfaceless platform, the EGL device
//! platform (first device), then the default display. The context is
//! OpenGL 3.3 core; it is made current without a surface when
//! `EGL_KHR_surfaceless_context` is available, otherwise with a tiny pbuffer.
//! Rendering goes into an RGBA8 framebuffer object that is read back.

use std::ffi::c_void;
use std::sync::Arc;

use glow::HasContext;
use khronos_egl as egl;
use sonolux_core::audio::AudioFrame;
use sonolux_core::preset::PresetLibrary;

use crate::gl_util::{RenderTarget, Sampling, TexFormat};
use crate::image::RgbaImage;
use crate::renderer::{FrameInfo, Renderer};
use crate::settings::RenderSettings;
use crate::RenderError;

type Egl = egl::DynamicInstance<egl::EGL1_5>;

const PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;
const PLATFORM_DEVICE_EXT: egl::Enum = 0x313F;

#[derive(Debug, Clone, Copy)]
enum Platform {
    Surfaceless,
    Device,
    Default,
}

struct EglContext {
    egl: Egl,
    display: egl::Display,
    context: egl::Context,
    surface: Option<egl::Surface>,
    description: String,
}

impl EglContext {
    fn new() -> Result<Self, RenderError> {
        // SAFETY: loads the system libEGL; its symbols are only used through
        // the typed wrapper.
        let egl = unsafe { Egl::load_required() }
            .map_err(|e| RenderError::Egl(format!("cannot load libEGL.so.1: {e}")))?;
        let mut errors = Vec::new();
        for platform in [Platform::Surfaceless, Platform::Device, Platform::Default] {
            match Self::open(&egl, platform) {
                Ok((display, context, surface, description)) => {
                    return Ok(Self { egl, display, context, surface, description });
                }
                Err(e) => errors.push(format!("{platform:?}: {e}")),
            }
        }
        Err(RenderError::Egl(format!("no usable EGL display ({})", errors.join("; "))))
    }

    fn open(
        egl: &Egl,
        platform: Platform,
    ) -> Result<(egl::Display, egl::Context, Option<egl::Surface>, String), String> {
        let client_ext = egl.query_string(None, egl::EXTENSIONS).map(|s| s.to_string_lossy().into_owned());
        let has_client = |name: &str| client_ext.as_deref().is_ok_and(|s| s.split(' ').any(|e| e == name));
        let display = match platform {
            Platform::Surfaceless => {
                if !has_client("EGL_MESA_platform_surfaceless") {
                    return Err("EGL_MESA_platform_surfaceless not supported".into());
                }
                // SAFETY: the surfaceless platform takes no native display.
                unsafe {
                    egl.get_platform_display(
                        PLATFORM_SURFACELESS_MESA,
                        egl::DEFAULT_DISPLAY,
                        &[egl::ATTRIB_NONE],
                    )
                }
                .map_err(|e| e.to_string())?
            }
            Platform::Device => {
                if !has_client("EGL_EXT_platform_device") {
                    return Err("EGL_EXT_platform_device not supported".into());
                }
                let device = first_device(egl)?;
                // SAFETY: `device` is an EGLDeviceEXT returned by eglQueryDevicesEXT.
                unsafe { egl.get_platform_display(PLATFORM_DEVICE_EXT, device, &[egl::ATTRIB_NONE]) }
                    .map_err(|e| e.to_string())?
            }
            Platform::Default => {
                // SAFETY: EGL_DEFAULT_DISPLAY is always a valid argument.
                unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }.ok_or("no default display")?
            }
        };
        egl.initialize(display).map_err(|e| format!("eglInitialize: {e}"))?;
        egl.bind_api(egl::OPENGL_API).map_err(|e| format!("eglBindAPI(OpenGL): {e}"))?;
        let config_attribs = [
            egl::SURFACE_TYPE,
            egl::PBUFFER_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_BIT,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::ALPHA_SIZE,
            8,
            egl::NONE,
        ];
        let config = egl
            .choose_first_config(display, &config_attribs)
            .map_err(|e| format!("eglChooseConfig: {e}"))?
            .ok_or("no OpenGL-capable EGL config")?;
        let context_attribs = [
            egl::CONTEXT_MAJOR_VERSION,
            3,
            egl::CONTEXT_MINOR_VERSION,
            3,
            egl::CONTEXT_OPENGL_PROFILE_MASK,
            egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
            egl::NONE,
        ];
        let context = egl
            .create_context(display, config, None, &context_attribs)
            .map_err(|e| format!("eglCreateContext(3.3 core): {e}"))?;
        let display_ext =
            egl.query_string(Some(display), egl::EXTENSIONS).map(|s| s.to_string_lossy().into_owned());
        let surfaceless = display_ext.is_ok_and(|s| s.split(' ').any(|e| e == "EGL_KHR_surfaceless_context"));
        let surface = if surfaceless && egl.make_current(display, None, None, Some(context)).is_ok() {
            None
        } else {
            let attribs = [egl::WIDTH, 16, egl::HEIGHT, 16, egl::NONE];
            let surface = egl.create_pbuffer_surface(display, config, &attribs).map_err(|e| {
                let _ = egl.destroy_context(display, context);
                format!("eglCreatePbufferSurface: {e}")
            })?;
            egl.make_current(display, Some(surface), Some(surface), Some(context)).map_err(|e| {
                let _ = egl.destroy_surface(display, surface);
                let _ = egl.destroy_context(display, context);
                format!("eglMakeCurrent: {e}")
            })?;
            Some(surface)
        };
        let description = format!("{platform:?}{}", if surface.is_some() { " (pbuffer)" } else { "" });
        Ok((display, context, surface, description))
    }

    fn make_current(&self) -> Result<(), RenderError> {
        if self.egl.get_current_context() == Some(self.context) {
            return Ok(());
        }
        self.egl
            .make_current(self.display, self.surface, self.surface, Some(self.context))
            .map_err(|e| RenderError::Egl(format!("eglMakeCurrent: {e}")))
    }

    fn proc_address(&self, name: &str) -> *const c_void {
        self.egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const c_void)
    }
}

impl Drop for EglContext {
    fn drop(&mut self) {
        // The display is shared process-wide (other renderers may use it), so
        // it is deliberately not terminated.
        let _ = self.egl.make_current(self.display, None, None, None);
        if let Some(s) = self.surface {
            let _ = self.egl.destroy_surface(self.display, s);
        }
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}

fn first_device(egl: &Egl) -> Result<*mut c_void, String> {
    type QueryDevices = unsafe extern "system" fn(i32, *mut *mut c_void, *mut i32) -> u32;
    let f = egl.get_proc_address("eglQueryDevicesEXT").ok_or("eglQueryDevicesEXT missing")?;
    // SAFETY: eglQueryDevicesEXT has exactly this signature (EGL_EXT_device_enumeration).
    let query: QueryDevices = unsafe { std::mem::transmute::<extern "system" fn(), QueryDevices>(f) };
    let mut devices = [std::ptr::null_mut::<c_void>(); 8];
    let mut count = 0;
    // SAFETY: the array holds `devices.len()` entries and `count` is a valid out pointer.
    let ok = unsafe { query(devices.len() as i32, devices.as_mut_ptr(), &mut count) };
    if ok == 0 || count <= 0 {
        return Err("no EGL devices".into());
    }
    Ok(devices[0])
}

/// Renders presets without a window: `sonolux render`, thumbnails, previews
/// and tests. Owns its own EGL context; the context is made current on the
/// calling thread whenever the renderer is used.
pub struct OfflineRenderer {
    // Field order matters for drop: the renderer and target are destroyed
    // explicitly in `Drop`, then the context goes.
    renderer: Renderer,
    target: Option<RenderTarget>,
    readback: Vec<u8>,
    width: u32,
    height: u32,
    gl: Arc<glow::Context>,
    context: EglContext,
}

impl std::fmt::Debug for OfflineRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OfflineRenderer")
            .field("size", &(self.width, self.height))
            .field("egl", &self.context.description)
            .field("renderer", &self.renderer)
            .finish()
    }
}

impl OfflineRenderer {
    /// Create a headless renderer producing `width` x `height` images.
    pub fn new(
        width: u32,
        height: u32,
        library: Arc<PresetLibrary>,
        settings: RenderSettings,
    ) -> Result<Self, RenderError> {
        let context = EglContext::new()?;
        // SAFETY: the context is current on this thread; the loader returns
        // EGL/GL entry points for it.
        let gl = Arc::new(unsafe { glow::Context::from_loader_function(|s| context.proc_address(s)) });
        tracing::debug!(
            "headless EGL via {}: {}",
            context.description,
            // SAFETY: valid enum on a current context.
            unsafe { gl.get_parameter_string(glow::RENDERER) }
        );
        let renderer = Renderer::new(Arc::clone(&gl), library, settings)?;
        let mut this =
            Self { renderer, target: None, readback: Vec::new(), width: 0, height: 0, gl, context };
        this.resize(width, height)?;
        Ok(this)
    }

    /// Output size.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Change the output size.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) {
            return Ok(());
        }
        self.context.make_current()?;
        let target = RenderTarget::new(&self.gl, width, height, TexFormat::RGBA8, Sampling::LINEAR_CLAMP)?;
        if let Some(old) = self.target.replace(target) {
            old.delete(&self.gl);
        }
        self.width = width;
        self.height = height;
        self.readback = vec![0; width as usize * height as usize * 4];
        Ok(())
    }

    /// The renderer (to set presets, parameters, palettes...). Its context is
    /// made current by [`OfflineRenderer::render_frame`]; call
    /// [`OfflineRenderer::make_current`] first if you use it from a thread
    /// that has another context current.
    pub fn renderer(&mut self) -> &mut Renderer {
        &mut self.renderer
    }

    /// Make this renderer's EGL context current on the calling thread.
    pub fn make_current(&self) -> Result<(), RenderError> {
        self.context.make_current()
    }

    /// Render one frame and read it back (premultiplied RGBA8, top row
    /// first). `info.width`/`info.height` are replaced by this renderer's size.
    pub fn render_frame(&mut self, audio: &AudioFrame, info: &FrameInfo) -> Result<RgbaImage, RenderError> {
        let mut image = RgbaImage::new(self.width, self.height);
        self.render_frame_into(audio, info, &mut image)?;
        Ok(image)
    }

    /// Like [`OfflineRenderer::render_frame`], reusing `image`'s allocation.
    pub fn render_frame_into(
        &mut self,
        audio: &AudioFrame,
        info: &FrameInfo,
        image: &mut RgbaImage,
    ) -> Result<(), RenderError> {
        self.render(audio, info)?;
        self.read_image(image)
    }

    /// Render one frame into the offscreen target without reading it back
    /// (e.g. to skip frames, or to measure rendering alone).
    pub fn render(&mut self, audio: &AudioFrame, info: &FrameInfo) -> Result<(), RenderError> {
        self.context.make_current()?;
        let target = self.target.as_ref().ok_or(RenderError::Destroyed)?;
        let info = FrameInfo { width: self.width, height: self.height, ..*info };
        self.renderer.render(audio, &info, Some(target.fbo))
    }

    /// Show the last frame again without advancing anything (see
    /// [`Renderer::present`]); read it with [`OfflineRenderer::read_image`].
    pub fn present(&mut self, audio: &AudioFrame, info: &FrameInfo) -> Result<(), RenderError> {
        self.context.make_current()?;
        let target = self.target.as_ref().ok_or(RenderError::Destroyed)?;
        let info = FrameInfo { width: self.width, height: self.height, ..*info };
        self.renderer.present(audio, &info, Some(target.fbo))
    }

    /// Read the last rendered frame (premultiplied RGBA8, top row first).
    pub fn read_image(&mut self, image: &mut RgbaImage) -> Result<(), RenderError> {
        self.context.make_current()?;
        let target = self.target.as_ref().ok_or(RenderError::Destroyed)?;
        let gl = &self.gl;
        // SAFETY: crate-wide GL contract (see gl_util); `readback` holds
        // exactly width * height RGBA8 pixels.
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(target.fbo));
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.read_pixels(
                0,
                0,
                self.width as i32,
                self.height as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut self.readback)),
            );
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
        }
        // GL rows are bottom-up; images are top-down.
        let row = self.width as usize * 4;
        image.width = self.width;
        image.height = self.height;
        image.data.resize(row * self.height as usize, 0);
        for (dst, src) in image.data.chunks_exact_mut(row).zip(self.readback.chunks_exact(row).rev()) {
            dst.copy_from_slice(src);
        }
        Ok(())
    }

    /// Block until all submitted GL work has finished (for timing).
    pub fn finish(&self) {
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe { self.gl.finish() };
    }

    /// The GL context (current only while this renderer is in use).
    pub fn gl(&self) -> &Arc<glow::Context> {
        &self.gl
    }

    /// The driver's `GL_RENDERER` and `GL_VERSION` strings.
    pub fn renderer_info(&self) -> Result<(String, String), RenderError> {
        self.make_current()?;
        // SAFETY: the context is current on this thread; these queries only
        // read driver strings.
        Ok(unsafe {
            (self.gl.get_parameter_string(glow::RENDERER), self.gl.get_parameter_string(glow::VERSION))
        })
    }
}

impl Drop for OfflineRenderer {
    fn drop(&mut self) {
        if self.context.make_current().is_ok() {
            self.renderer.destroy();
            if let Some(t) = self.target.take() {
                t.delete(&self.gl);
            }
        }
    }
}
