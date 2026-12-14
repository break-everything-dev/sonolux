//! glutin helpers shared by the backends: config choice, one context per
//! surface, swap control.

use std::ffi::CStr;
use std::num::NonZeroU32;
use std::sync::Arc;

use glutin::config::{Api as ConfigApi, Config, ConfigTemplateBuilder, GlConfig};
use glutin::context::{
    ContextApi, ContextAttributesBuilder, GlProfile, NotCurrentContext, NotCurrentGlContext,
    PossiblyCurrentContext, PossiblyCurrentGlContext, Version,
};
use glutin::display::{Display, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::RawWindowHandle;

use crate::error::PlatformError;
use crate::types::{GlApi, Size};

/// Configs usable for a surface: transparent ones need an alpha channel that
/// the window system composites (32-bit ARGB visual on X11).
pub(crate) fn find_config(display: &Display, transparent: bool) -> Option<Config> {
    let template = ConfigTemplateBuilder::new()
        .with_alpha_size(if transparent { 8 } else { 0 })
        .with_transparency(transparent)
        .build();
    // SAFETY: `find_configs` is unsafe only because the display must be valid,
    // which the caller guarantees by owning it.
    let configs = unsafe { display.find_configs(template) }.ok()?;
    configs
        .filter(|c| !transparent || c.supports_transparency().unwrap_or(false))
        .filter(|c| c.api().intersects(ConfigApi::OPENGL | ConfigApi::GLES3))
        .min_by_key(|c| config_rank(c, transparent))
}

/// Lower is better: desktop GL, 8-bit colour, the alpha we asked for, no
/// depth/stencil/multisampling (the renderer uses its own FBOs).
fn config_rank(c: &Config, transparent: bool) -> (bool, bool, bool, u8, u8, u8, bool) {
    let alpha_ok = if transparent { c.alpha_size() == 8 } else { c.alpha_size() == 0 };
    (
        !c.api().contains(ConfigApi::OPENGL),
        !alpha_ok,
        c.color_buffer_type().is_none(),
        c.depth_size(),
        c.stencil_size(),
        c.num_samples(),
        !c.hardware_accelerated(),
    )
}

/// One surface's GL state: its own context, window surface and function table.
pub(crate) struct GlTarget {
    // Field order is drop order: the surface goes before its context.
    surface: Surface<WindowSurface>,
    context: PossiblyCurrentContext,
    gl: Arc<glow::Context>,
    api: GlApi,
}

impl std::fmt::Debug for GlTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlTarget").field("api", &self.api).finish_non_exhaustive()
    }
}

impl GlTarget {
    /// Create a context and window surface for `window` and make it current.
    ///
    /// # Safety
    /// `window` must be a valid native window of `display`'s platform that
    /// outlives the returned value.
    pub(crate) unsafe fn new(
        display: &Display,
        config: &Config,
        window: RawWindowHandle,
        size: Size,
    ) -> Result<Self, PlatformError> {
        let (not_current, api) = create_context(display, config, window)?;
        let attrs =
            SurfaceAttributesBuilder::<WindowSurface>::new().build(window, nz(size.width), nz(size.height));
        // SAFETY: forwarded from this function's contract.
        let surface = unsafe { display.create_window_surface(config, &attrs) }.map_err(PlatformError::gl)?;
        let context = not_current.make_current(&surface).map_err(PlatformError::gl)?;
        // SAFETY: the context is current and `get_proc_address` returns
        // pointers valid for it (and every context of this display).
        let gl = unsafe {
            glow::Context::from_loader_function_cstr(|name: &CStr| display.get_proc_address(name).cast())
        };
        Ok(Self { surface, context, gl: Arc::new(gl), api })
    }

    pub(crate) fn gl(&self) -> &Arc<glow::Context> {
        &self.gl
    }

    pub(crate) fn api(&self) -> GlApi {
        self.api
    }

    pub(crate) fn make_current(&self) -> Result<(), PlatformError> {
        self.context.make_current(&self.surface).map_err(PlatformError::gl)
    }

    pub(crate) fn resize(&self, size: Size) {
        self.surface.resize(&self.context, nz(size.width), nz(size.height));
    }

    pub(crate) fn swap(&self) -> Result<(), PlatformError> {
        self.surface.swap_buffers(&self.context).map_err(PlatformError::gl)
    }

    /// `true`: block in swap until vblank; `false`: never block.
    pub(crate) fn set_vsync(&self, vsync: bool) {
        let interval = if vsync { SwapInterval::Wait(NonZeroU32::MIN) } else { SwapInterval::DontWait };
        if let Err(e) = self.surface.set_swap_interval(&self.context, interval) {
            tracing::debug!("cannot set swap interval: {e}");
        }
    }
}

fn nz(v: u32) -> NonZeroU32 {
    NonZeroU32::new(v).unwrap_or(NonZeroU32::MIN)
}

/// Desktop GL 3.3 core first (what the renderer targets), then GLES 3.0.
fn create_context(
    display: &Display,
    config: &Config,
    window: RawWindowHandle,
) -> Result<(NotCurrentContext, GlApi), PlatformError> {
    let attempts = [
        (ContextApi::OpenGl(Some(Version::new(3, 3))), Some(GlProfile::Core), GlApi::Gl),
        (ContextApi::Gles(Some(Version::new(3, 0))), None, GlApi::Gles),
    ];
    let mut last_err = String::from("no context attempt made");
    for (ctx_api, profile, api) in attempts {
        let mut builder = ContextAttributesBuilder::new().with_context_api(ctx_api);
        if let Some(p) = profile {
            builder = builder.with_profile(p);
        }
        let attrs = builder.build(Some(window));
        // SAFETY: `config` belongs to `display`; the raw handle is only used
        // as a hint for context creation.
        match unsafe { display.create_context(config, &attrs) } {
            Ok(ctx) => return Ok((ctx, api)),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(PlatformError::Gl(format!("cannot create an OpenGL 3.3 or GLES 3.0 context: {last_err}")))
}
