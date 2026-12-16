//! The application-facing callback trait and the per-surface draw context.

use std::sync::Arc;
use std::time::Instant;

use sonolux_core::config::Mode;
use sonolux_core::output::OutputInfo;

use crate::proxy::PlatformProxy;
use crate::types::{DrawResult, GlApi, Key, Size, SurfaceId};

/// Callbacks from the platform event loop. Everything runs on the thread that
/// called [`crate::run`] (the main thread).
///
/// **GL context rule:** whenever a callback receives a [`SurfaceContext`], or
/// is `surface_resized` / `surface_closed`, that surface's GL context is
/// current. Every surface has its *own* context, so GL objects must not be
/// shared between surfaces. Drop a surface's GL objects in `surface_closed`
/// (the context is destroyed right after it returns).
///
/// **Transparency rule:** transparent surfaces (desktop mode) are composited
/// with **premultiplied alpha** on every compositor (Wayland and X11 alike):
/// write `rgb * a` into the colour channels.
pub trait AppHandler<E: Send + 'static> {
    /// Called once when the event loop starts, before any surface exists.
    /// Clone the proxy here if another thread (IPC, audio) needs one.
    fn started(&mut self, _proxy: &PlatformProxy<E>) {}

    /// A surface was created and configured; its GL context is current.
    /// Create per-surface GL resources (renderer) here.
    fn surface_ready(&mut self, ctx: &mut SurfaceContext<'_>);

    /// The surface's framebuffer size changed (physical pixels). GL is current.
    fn surface_resized(&mut self, id: SurfaceId, size: Size);

    /// The surface is going away (closed by the user or compositor, output
    /// unplugged, or destroyed through the proxy). GL is current if the
    /// surface ever became ready. May be called for a surface that never
    /// became ready, when creating it failed.
    fn surface_closed(&mut self, id: SurfaceId);

    /// Draw one complete frame into the default framebuffer (`None`).
    /// Return `Idle` to stop receiving frames until [`Self::idle_tick`]
    /// returns `Continue` or the proxy is woken.
    ///
    /// **Present rule:** the platform presents (swaps) after *every* call,
    /// whatever it returns, and after a swap the back buffer's contents are
    /// undefined. So `draw` must always leave a full frame, also when it has
    /// nothing new to show: the platform calls it while idle when it must
    /// present (first configure, resize, X11 Expose, occlusion change, a new
    /// surface, a wake-up). A paused app re-presents its last picture (e.g.
    /// `sonolux_render::Renderer::present`); with nothing to show at all,
    /// call [`SurfaceContext::clear`].
    fn draw(&mut self, ctx: &mut SurfaceContext<'_>, now: Instant) -> DrawResult;

    /// Creating a surface's OpenGL context or GL surface failed; `error`
    /// says why. [`Self::surface_closed`] follows. Not called for
    /// failures unrelated to graphics (a monitor that went away).
    fn surface_failed(&mut self, _id: SurfaceId, _error: &str) {}

    /// The surface's OpenGL context was lost: the GPU was reset, its driver
    /// failed or the GPU went away. What it shows is undefined from now on
    /// and its GL objects are gone; drawing continues but produces nothing
    /// useful, so the application should rebuild its graphics (Sonolux
    /// restarts its process). Reported once per surface, right after a frame
    /// (the context is current).
    fn graphics_lost(&mut self, _id: SurfaceId, _reason: &str) {}

    /// A key was pressed on a window or full-screen surface.
    fn key(&mut self, _id: SurfaceId, _key: Key, _proxy: &PlatformProxy<E>) {}

    /// An event sent with [`PlatformProxy::send_event`].
    fn user_event(&mut self, event: E, proxy: &PlatformProxy<E>);

    /// Low-rate poll while at least one surface is idle (rate:
    /// [`crate::PlatformOptions::idle_poll_hz`]). Return `Continue` to resume
    /// drawing every idle surface.
    fn idle_tick(&mut self, now: Instant) -> DrawResult;

    /// Whether a desktop surface is hidden by something the platform can
    /// detect (on X11: a full-screen application is active on its monitor).
    /// The app may return `Idle` from `draw` while occluded. On Wayland the
    /// compositor stops frame callbacks for hidden surfaces instead, which
    /// pauses drawing without any notification.
    fn occlusion_changed(&mut self, _id: SurfaceId, _occluded: bool) {}

    /// The set of outputs changed (hotplug, mode or position change).
    /// Surfaces on removed outputs are closed by the platform.
    fn outputs_changed(&mut self, _outputs: &[OutputInfo], _proxy: &PlatformProxy<E>) {}

    /// A window/full-screen surface switched between window and full-screen
    /// (double-click, compositor action or [`PlatformProxy::set_fullscreen`]).
    fn fullscreen_changed(&mut self, _id: SurfaceId, _fullscreen: bool) {}
}

/// Per-surface information passed to [`AppHandler::surface_ready`] and
/// [`AppHandler::draw`]. The surface's GL context is current while it exists.
#[derive(Debug)]
pub struct SurfaceContext<'a> {
    pub(crate) id: SurfaceId,
    pub(crate) gl: &'a Arc<glow::Context>,
    pub(crate) gl_api: GlApi,
    pub(crate) size: Size,
    pub(crate) scale: f64,
    pub(crate) mode: Mode,
    pub(crate) transparent: bool,
    pub(crate) output: Option<&'a str>,
    pub(crate) instance: &'a str,
}

impl<'a> SurfaceContext<'a> {
    /// The surface.
    pub fn id(&self) -> SurfaceId {
        self.id
    }

    /// The surface's GL function table (its context is current).
    pub fn gl(&self) -> &'a Arc<glow::Context> {
        self.gl
    }

    /// The OpenGL flavour of the context (always desktop GL 3.3 core today).
    pub fn gl_api(&self) -> GlApi {
        self.gl_api
    }

    /// Framebuffer size in physical pixels.
    pub fn size(&self) -> Size {
        self.size
    }

    /// Scale factor (physical / logical pixels).
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Current presentation mode (window and full-screen can switch).
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether the surface is composited with (premultiplied) alpha.
    pub fn transparent(&self) -> bool {
        self.transparent
    }

    /// Connector name of the output, when known.
    pub fn output(&self) -> Option<&'a str> {
        self.output
    }

    /// Name of the instance the surface belongs to.
    pub fn instance(&self) -> &'a str {
        self.instance
    }

    /// Fill the whole surface with transparent black (opaque black on
    /// opaque surfaces): a defined frame for a `draw` that has nothing to
    /// show (see the present rule on [`AppHandler::draw`]).
    pub fn clear(&self) {
        use glow::HasContext;
        let gl = self.gl;
        let alpha = if self.transparent { 0.0 } else { 1.0 };
        // SAFETY: a SurfaceContext only exists while its surface's context
        // is current; these calls only touch the default framebuffer state.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, self.size.width as i32, self.size.height as i32);
            gl.disable(glow::SCISSOR_TEST);
            gl.color_mask(true, true, true, true);
            gl.clear_color(0.0, 0.0, 0.0, alpha);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
    }
}
