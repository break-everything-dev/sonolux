//! One-time setup: the X11 helper connection and watcher, and the GL
//! display and configs.

use glutin::display::{Display, DisplayApiPreference, GlDisplay};
use raw_window_handle::HasDisplayHandle;
use sonolux_core::config::Mode;
use winit::event_loop::ActiveEventLoop;
use winit::platform::x11::register_xlib_error_hook;

use super::{App, Flavor};
use crate::error::PlatformError;
use crate::gl::{find_config, GL_REQUIRED};
use crate::handler::AppHandler;
use crate::options::X11GlApi;
use crate::proxy::Command;
use crate::x11::outputs::query_monitors;
use crate::x11::watcher;
use crate::x11::X11Helper;

impl<E: Send + 'static, H: AppHandler<E>> App<E, H> {
    /// One-time setup once winit has a display connection.
    pub(super) fn init(&mut self, el: &ActiveEventLoop) -> Result<(), PlatformError> {
        if self.flavor == Flavor::X11 {
            let x11 = match self.x11.take() {
                Some(probe) => probe,
                None => X11Helper::connect(None)?,
            };
            self.wm_name = x11.wm_name();
            self.monitors = query_monitors(&x11.conn, x11.root).unwrap_or_default();
            let compositing = x11.compositing();
            tracing::info!(
                wm = self.wm_name.as_deref().unwrap_or("none"),
                compositing,
                input_shape = x11.has_input_shape(),
                "X11 session"
            );
            if !compositing && self.initial.iter().any(|s| s.mode == Mode::Desktop) {
                tracing::warn!("no X11 compositing manager: desktop surfaces will not be transparent");
            }
            let proxy = self.proxy.clone();
            match watcher::spawn(None, self.opts.watch_fullscreen_apps, move |ev| {
                proxy.send(Command::Internal(ev)).is_ok()
            }) {
                Ok(w) => self.watcher = Some(w),
                Err(e) => tracing::warn!("X11 watcher unavailable (no occlusion/hotplug events): {e}"),
            }
            self.x11 = Some(x11);
        }
        self.init_gl(el)?;
        self.last_outputs = self.outputs(el);
        Ok(())
    }

    fn init_gl(&mut self, el: &ActiveEventLoop) -> Result<(), PlatformError> {
        let raw = el.display_handle().map_err(PlatformError::gl)?.as_raw();
        let glx = || DisplayApiPreference::Glx(Box::new(register_xlib_error_hook));
        let first = match (self.flavor, self.opts.x11_gl) {
            (Flavor::X11, X11GlApi::Glx) => glx(),
            _ => DisplayApiPreference::Egl,
        };
        // SAFETY: the display handle comes from the running event loop, which
        // outlives `App` (and so the GL display).
        let mut display = unsafe { Display::new(raw, first) };
        if display.is_err() && self.flavor == Flavor::X11 && self.opts.x11_gl == X11GlApi::Auto {
            // SAFETY: as above.
            display = unsafe { Display::new(raw, glx()) };
        }
        let mut display = display.map_err(PlatformError::gl)?;
        let mut transparent = find_config(&display, true);
        // Mesa's EGL/X11 may not expose 32-bit ARGB visuals; GLX does.
        if transparent.is_none() && self.flavor == Flavor::X11 && self.opts.x11_gl == X11GlApi::Auto {
            // SAFETY: as above.
            if let Ok(glx_display) = unsafe { Display::new(raw, glx()) } {
                if let Some(cfg) = find_config(&glx_display, true) {
                    tracing::info!("EGL has no ARGB visual; using GLX for transparency");
                    display = glx_display;
                    transparent = Some(cfg);
                }
            }
        }
        if transparent.is_none() {
            tracing::warn!("no GL config with an ARGB visual: desktop surfaces cannot be transparent");
        }
        self.opaque_config = find_config(&display, false).or_else(|| transparent.clone());
        if self.opaque_config.is_none() {
            tracing::error!("no usable GL config: {GL_REQUIRED}");
        }
        self.transparent_config = transparent;
        let version = display.version_string();
        tracing::info!("GL platform: {version}");
        self.gl_display = Some(display);
        Ok(())
    }
}
