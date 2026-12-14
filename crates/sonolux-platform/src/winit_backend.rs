//! winit backend: X11 sessions, XWayland desktop mode on Wayland compositors
//! without layer-shell (GNOME/Mutter), and native Wayland toplevels there.
//!
//! X11 desktop surfaces are created unmapped by winit with an ARGB visual,
//! then [`X11Helper::prepare_desktop`] sets the EWMH/ICCCM hints and the
//! empty input shape on our own x11rb connection before mapping, so the
//! window manager sees the final state when it first manages the window.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use glutin::config::Config;
use glutin::display::{Display, DisplayApiPreference, GlDisplay};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use sonolux_core::config::{Mode, X11WindowType};
use sonolux_core::output::OutputInfo;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WKey, NamedKey};
use winit::monitor::MonitorHandle;
use winit::platform::wayland::EventLoopBuilderExtWayland;
use winit::platform::x11::{
    register_xlib_error_hook, EventLoopBuilderExtX11, WindowAttributesExtX11, WindowType,
};
use winit::window::{Fullscreen, Window, WindowId};

use crate::error::PlatformError;
use crate::gl::{find_config, GlTarget, GL_REQUIRED};
use crate::handler::{AppHandler, SurfaceContext};
use crate::options::{PlatformOptions, X11GlApi};
use crate::pacing::{earliest, CursorAutoHide, DoubleClick, FrameTimer};
use crate::proxy::{Command, Internal, PlatformProxy};
use crate::spec::{desktop_rect, Rect, SurfaceSpec};
use crate::types::{DrawResult, Key, Size, SurfaceId};
use crate::x11::outputs::{query_monitors, X11Monitor};
use crate::x11::watcher::{self, Watcher};
use crate::x11::{resolve_x11_window_type, X11Helper};

/// Which winit platform to force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flavor {
    X11,
    Wayland,
}

/// How often the Wayland flavor re-reads the monitor list (no hotplug events
/// in winit 0.30); piggybacks on wakeups that happen anyway.
const MONITOR_POLL: Duration = Duration::from_secs(2);

struct WSurf {
    // Field order: GL goes before the window it renders to.
    gl: Option<GlTarget>,
    window: Window,
    spec: SurfaceSpec,
    mode: Mode,
    /// X11 window id (X11 flavor).
    xid: Option<u32>,
    /// Resolved X11 window type (desktop surfaces).
    x11_kind: Option<X11WindowType>,
    /// Monitor the desktop surface was placed on (X11 pixels).
    monitor: Option<X11Monitor>,
    output_name: Option<String>,
    size: Size,
    scale: f64,
    idle: bool,
    force_draw: bool,
    redraw_requested: bool,
    timer: FrameTimer,
    occluded: bool,
    hints_reasserted: bool,
    /// Fallback re-application time of the empty input region (no watcher).
    reapply_input_at: Option<Instant>,
    cursor_pos: (f64, f64),
    clicks: DoubleClick,
}

struct App<E: Send + 'static, H: AppHandler<E>> {
    flavor: Flavor,
    handler: H,
    proxy: PlatformProxy<E>,
    opts: PlatformOptions,
    initial: Vec<SurfaceSpec>,
    started: bool,
    gl_display: Option<Display>,
    transparent_config: Option<Config>,
    opaque_config: Option<Config>,
    surfaces: BTreeMap<SurfaceId, WSurf>,
    by_window: HashMap<WindowId, SurfaceId>,
    x11: Option<X11Helper>,
    watcher: Option<Watcher>,
    monitors: Vec<X11Monitor>,
    wm_name: Option<String>,
    active_fullscreen: Option<Rect>,
    next_idle_tick: Option<Instant>,
    cursor: CursorAutoHide,
    cursor_focus: Option<SurfaceId>,
    last_outputs: Vec<OutputInfo>,
    next_monitor_poll: Option<Instant>,
    quit: bool,
    error: Option<PlatformError>,
}

impl<E: Send + 'static, H: AppHandler<E>> App<E, H> {
    /// One-time setup once winit has a display connection.
    fn init(&mut self, el: &ActiveEventLoop) -> Result<(), PlatformError> {
        if self.flavor == Flavor::X11 {
            let x11 = X11Helper::connect(None)?;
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

    /// Current outputs: RandR on X11, winit monitors on Wayland.
    fn outputs(&self, el: &ActiveEventLoop) -> Vec<OutputInfo> {
        if self.flavor == Flavor::X11 {
            return self.monitors.iter().map(|m| m.info.clone()).collect();
        }
        let primary = el.primary_monitor();
        el.available_monitors()
            .enumerate()
            .map(|(n, m)| {
                let pos = m.position();
                let size = m.size();
                let scale = m.scale_factor();
                OutputInfo {
                    name: m.name().unwrap_or_else(|| format!("monitor-{n}")),
                    description: String::new(),
                    x: (f64::from(pos.x) / scale).round() as i32,
                    y: (f64::from(pos.y) / scale).round() as i32,
                    width: size.width,
                    height: size.height,
                    scale,
                    refresh_mhz: m.refresh_rate_millihertz().unwrap_or(0),
                    primary: primary.as_ref().map_or(n == 0, |p| *p == m),
                }
            })
            .collect()
    }

    fn find_monitor_handle(el: &ActiveEventLoop, name: Option<&str>) -> Option<MonitorHandle> {
        let name = name?;
        el.available_monitors().find(|m| m.name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
    }

    /// The X11 monitor for a desktop spec: by name, then by position (names
    /// differ between Wayland and XWayland on some compositors), then primary.
    fn pick_monitor(&self, spec: &SurfaceSpec) -> Option<X11Monitor> {
        let by_name = spec
            .output
            .as_deref()
            .and_then(|n| self.monitors.iter().find(|m| m.info.name.eq_ignore_ascii_case(n)));
        let by_pos = || {
            let want = spec.output_info.as_ref()?;
            self.monitors.iter().find(|m| (m.info.x, m.info.y) == (want.x, want.y))
        };
        let primary = || self.monitors.iter().find(|m| m.info.primary).or_else(|| self.monitors.first());
        if spec.output.is_some() {
            by_name.or_else(by_pos).cloned()
        } else {
            primary().cloned()
        }
    }

    fn create(&mut self, el: &ActiveEventLoop, id: SurfaceId, spec: SurfaceSpec) {
        let label = format!(
            "{} ({:?} on {})",
            spec.instance,
            spec.mode,
            spec.output.as_deref().unwrap_or("any output")
        );
        match self.try_create(el, id, spec) {
            Ok(()) => tracing::debug!("{id}: created {label}"),
            Err(e) => {
                tracing::error!("cannot create surface {label}: {e}");
                self.handler.surface_closed(id);
            }
        }
    }

    fn try_create(
        &mut self,
        el: &ActiveEventLoop,
        id: SurfaceId,
        spec: SurfaceSpec,
    ) -> Result<(), PlatformError> {
        let display = self.gl_display.as_ref().ok_or_else(|| PlatformError::Gl("not initialised".into()))?;
        let transparent = spec.transparent();
        let config = if transparent { &self.transparent_config } else { &self.opaque_config };
        let config = config
            .clone()
            .or_else(|| self.opaque_config.clone())
            .ok_or_else(|| PlatformError::Gl(format!("no usable GL config: {GL_REQUIRED}")))?;
        let app_id = self.opts.app_id.clone();
        let mut attrs = Window::default_attributes().with_title(spec.title.clone());
        let mut desktop: Option<(X11WindowType, X11Monitor)> = None;
        match spec.mode {
            Mode::Desktop => {
                if self.flavor != Flavor::X11 {
                    return Err(PlatformError::Unsupported(
                        "desktop mode needs layer-shell or X11/XWayland (backend \"x11\")".into(),
                    ));
                }
                let monitor = self.pick_monitor(&spec).ok_or_else(|| {
                    PlatformError::Unsupported(format!("output {:?} not found", spec.output))
                })?;
                let kind = resolve_x11_window_type(spec.x11_window_type, self.wm_name.as_deref());
                let rect = desktop_px_rect(&spec, &monitor);
                let wtype = match kind {
                    X11WindowType::NormalBelow | X11WindowType::Auto => WindowType::Normal,
                    X11WindowType::Dock => WindowType::Dock,
                    X11WindowType::Desktop | X11WindowType::OverrideRedirect => WindowType::Desktop,
                };
                attrs = attrs
                    .with_visible(false)
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_resizable(false)
                    .with_position(PhysicalPosition::new(rect.x, rect.y))
                    .with_inner_size(PhysicalSize::new(rect.width, rect.height))
                    .with_name(app_id.clone(), format!("{app_id}-desktop"))
                    .with_x11_window_type(vec![wtype])
                    .with_override_redirect(kind == X11WindowType::OverrideRedirect);
                tracing::info!(
                    "{id}: X11 desktop window {}x{}+{}+{} on {} as {kind:?} (WM: {})",
                    rect.width,
                    rect.height,
                    rect.x,
                    rect.y,
                    monitor.info.name,
                    self.wm_name.as_deref().unwrap_or("none")
                );
                desktop = Some((kind, monitor));
            }
            Mode::Window => {
                let (w, h) = spec.window_size;
                attrs = attrs.with_inner_size(LogicalSize::new(w, h));
                if self.flavor == Flavor::X11 {
                    attrs = attrs.with_name(app_id.clone(), app_id.clone());
                    if let Some(m) = self.pick_monitor(&spec) {
                        let pw = (f64::from(w) * m.info.scale) as i32;
                        let ph = (f64::from(h) * m.info.scale) as i32;
                        attrs = attrs.with_position(PhysicalPosition::new(
                            m.px.x + (m.px.width as i32 - pw) / 2,
                            m.px.y + (m.px.height as i32 - ph) / 2,
                        ));
                    }
                }
            }
            Mode::Fullscreen => {
                let monitor = Self::find_monitor_handle(el, spec.output.as_deref())
                    .or_else(|| el.primary_monitor())
                    .or_else(|| el.available_monitors().next());
                attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(monitor)));
                if self.flavor == Flavor::X11 {
                    attrs = attrs.with_name(app_id.clone(), app_id.clone());
                }
            }
        }
        let window = glutin_winit::finalize_window(el, attrs, &config).map_err(PlatformError::x11)?;
        let raw = window.window_handle().map_err(PlatformError::gl)?.as_raw();
        let xid = match raw {
            RawWindowHandle::Xlib(h) => Some(h.window as u32),
            RawWindowHandle::Xcb(h) => Some(h.window.get()),
            _ => None,
        };
        if let (Some((kind, _)), Some(xid), Some(x11)) = (&desktop, xid, &self.x11) {
            if let Err(e) = x11.prepare_desktop(xid, *kind, spec.layer, spec.click_through) {
                tracing::warn!("{id}: desktop hints incomplete: {e}");
            }
        }
        let inner = window.inner_size();
        let size = Size::new(inner.width.max(1), inner.height.max(1));
        // SAFETY: `raw` is the live window, stored next to the GlTarget in the
        // same `WSurf` and dropped after it.
        let gl = unsafe { GlTarget::new(display, &config, raw, size) }?;
        // vsync only for the first window/full-screen surface: several
        // blocking swaps per tick would divide the frame rate.
        let vsync = self.opts.vsync
            && spec.mode != Mode::Desktop
            && !self.surfaces.values().any(|s| s.mode != Mode::Desktop);
        gl.set_vsync(vsync);
        if let (Some(xid), Some(x11), Mode::Fullscreen) = (xid, &self.x11, spec.mode) {
            let _ = x11.set_bypass_compositor(xid, 1);
        }
        let scale = window.scale_factor();
        let mode = spec.mode;
        let (x11_kind, monitor) = match desktop {
            Some((k, m)) => (Some(k), Some(m)),
            None => (None, None),
        };
        let output_name = monitor
            .as_ref()
            .map(|m| m.info.name.clone())
            .or_else(|| window.current_monitor().and_then(|m| m.name()))
            .or_else(|| spec.output.clone());
        let surf = WSurf {
            gl: Some(gl),
            window,
            mode,
            xid,
            x11_kind,
            monitor,
            output_name,
            size,
            scale,
            idle: false,
            force_draw: true,
            redraw_requested: false,
            timer: FrameTimer::new(self.opts.frame_interval()),
            occluded: false,
            hints_reasserted: false,
            reapply_input_at: None,
            cursor_pos: (0.0, 0.0),
            clicks: DoubleClick::new(self.opts.double_click_time),
            spec,
        };
        self.by_window.insert(surf.window.id(), id);
        let s = self.surfaces.entry(id).or_insert(surf);
        if let Some(gl) = &s.gl {
            let mut ctx = SurfaceContext {
                id,
                gl: gl.gl(),
                gl_api: gl.api(),
                size: s.size,
                scale: s.scale,
                mode: s.mode,
                transparent: s.spec.transparent(),
                output: s.output_name.as_deref(),
                instance: &s.spec.instance,
            };
            self.handler.surface_ready(&mut ctx);
        }
        if s.x11_kind.is_some() {
            // Map through winit: it unmaps windows it believes hidden when a
            // VisibilityNotify arrives. Its map also raises; the WM restacks
            // managed windows per _NET_WM_STATE, unmanaged ones we restack
            // here and again after the first frame (cross-connection order).
            s.window.set_visible(true);
            if let (Some(kind), Some(xid), Some(x11)) = (s.x11_kind, s.xid, &self.x11) {
                if kind == X11WindowType::OverrideRedirect {
                    x11.restack(xid, s.spec.layer)?;
                }
                match (&self.watcher, s.spec.click_through) {
                    (Some(w), true) => x11.watch_click_through(w.ctl, xid),
                    // Without the watcher, re-apply once after the WM had time to manage it.
                    (None, true) => s.reapply_input_at = Some(Instant::now() + Duration::from_secs(1)),
                    _ => {}
                }
            }
        }
        if let Some(rect) = self.active_fullscreen {
            self.update_occlusion(Some(rect));
        }
        Ok(())
    }

    fn destroy(&mut self, id: SurfaceId) {
        let Some(s) = self.surfaces.remove(&id) else { return };
        self.by_window.remove(&s.window.id());
        if let Some(gl) = &s.gl {
            let _ = gl.make_current();
        }
        self.handler.surface_closed(id);
        if self.cursor_focus == Some(id) {
            self.cursor_focus = None;
        }
        drop(s);
        tracing::debug!("{id}: destroyed");
    }

    fn resume_all(&mut self) {
        for s in self.surfaces.values_mut() {
            if s.idle {
                s.idle = false;
                s.timer.reset();
            }
        }
    }

    fn set_fullscreen(&mut self, id: SurfaceId, on: bool) {
        let Some(s) = self.surfaces.get_mut(&id) else { return };
        if s.mode == Mode::Desktop {
            tracing::debug!("{id}: desktop surfaces cannot go full-screen");
            return;
        }
        let target = if on { Some(Fullscreen::Borderless(s.window.current_monitor())) } else { None };
        s.window.set_fullscreen(target);
        self.fullscreen_state_changed(id, on);
    }

    fn fullscreen_state_changed(&mut self, id: SurfaceId, on: bool) {
        let Some(s) = self.surfaces.get_mut(&id) else { return };
        let mode = if on { Mode::Fullscreen } else { Mode::Window };
        if s.mode == mode {
            return;
        }
        s.mode = mode;
        s.force_draw = true;
        if let (Some(xid), Some(x11)) = (s.xid, &self.x11) {
            let _ = x11.set_bypass_compositor(xid, u32::from(on));
        }
        if !on && self.cursor.disarm() {
            s.window.set_cursor_visible(true);
        } else if on && self.cursor_focus == Some(id) {
            self.cursor.moved(Instant::now());
        }
        self.handler.fullscreen_changed(id, on);
    }

    fn command(&mut self, el: &ActiveEventLoop, cmd: Command<E>) {
        match cmd {
            Command::User(e) => self.handler.user_event(e, &self.proxy),
            Command::Create(id, spec) => self.create(el, id, *spec),
            Command::Destroy(id) => self.destroy(id),
            Command::SetFullscreen(id, on) => self.set_fullscreen(id, on),
            Command::Wake => self.resume_all(),
            Command::Quit => self.quit = true,
            Command::Internal(Internal::X11ActiveFullscreen(rect)) => {
                self.active_fullscreen = rect;
                self.update_occlusion(rect);
            }
            Command::Internal(Internal::X11Outputs(monitors)) => self.x11_outputs_changed(el, monitors),
        }
    }

    /// A desktop surface is occluded when the active full-screen window's
    /// centre lies on its monitor.
    fn update_occlusion(&mut self, rect: Option<Rect>) {
        let mut changed = Vec::new();
        for (id, s) in &mut self.surfaces {
            let Some(m) = &s.monitor else { continue };
            let occluded = rect.is_some_and(|r| {
                let (cx, cy) = r.center();
                m.px.contains(cx, cy)
            });
            if occluded != s.occluded {
                s.occluded = occluded;
                s.force_draw = true;
                s.idle = false;
                changed.push((*id, occluded));
            }
        }
        for (id, occluded) in changed {
            tracing::debug!("{id}: occluded = {occluded}");
            self.handler.occlusion_changed(id, occluded);
        }
    }

    fn x11_outputs_changed(&mut self, el: &ActiveEventLoop, monitors: Vec<X11Monitor>) {
        self.monitors = monitors;
        let mut gone = Vec::new();
        for (id, s) in &mut self.surfaces {
            let Some(old) = &s.monitor else { continue };
            match self.monitors.iter().find(|m| m.info.name == old.info.name) {
                None => gone.push(*id),
                Some(new) if new != old => {
                    let r = desktop_px_rect(&s.spec, new);
                    tracing::info!("{id}: monitor {} changed, moving to {r:?}", new.info.name);
                    // The window was created non-resizable (min = max size
                    // hints), so update the hints or the WM keeps the old size.
                    let size = PhysicalSize::new(r.width, r.height);
                    s.window.set_min_inner_size(Some(size));
                    s.window.set_max_inner_size(Some(size));
                    let _ = s.window.request_inner_size(size);
                    s.window.set_outer_position(PhysicalPosition::new(r.x, r.y));
                    s.monitor = Some(new.clone());
                }
                Some(_) => {}
            }
        }
        for id in gone {
            tracing::info!("{id}: monitor removed, closing");
            self.destroy(id);
        }
        self.publish_outputs(el);
    }

    fn publish_outputs(&mut self, el: &ActiveEventLoop) {
        let outputs = self.outputs(el);
        if outputs != self.last_outputs {
            self.last_outputs = outputs;
            self.handler.outputs_changed(&self.last_outputs, &self.proxy);
        }
    }

    fn draw(&mut self, id: SurfaceId) {
        let now = Instant::now();
        let App { surfaces, handler, x11, next_idle_tick, opts, .. } = self;
        let Some(s) = surfaces.get_mut(&id) else { return };
        s.redraw_requested = false;
        let Some(gl) = s.gl.as_ref() else { return };
        if let Err(e) = gl.make_current() {
            tracing::warn!("{id}: make_current failed: {e}");
            return;
        }
        let mut ctx = SurfaceContext {
            id,
            gl: gl.gl(),
            gl_api: gl.api(),
            size: s.size,
            scale: s.scale,
            mode: s.mode,
            transparent: s.spec.transparent(),
            output: s.output_name.as_deref(),
            instance: &s.spec.instance,
        };
        let result = handler.draw(&mut ctx, now);
        s.window.pre_present_notify();
        if let Err(e) = gl.swap() {
            tracing::warn!("{id}: swap failed: {e}");
        }
        s.force_draw = false;
        s.timer.drawn(now);
        if result == DrawResult::Idle {
            s.idle = true;
            next_idle_tick.get_or_insert(now + opts.idle_interval());
        }
        if s.reapply_input_at.is_some_and(|t| now >= t) {
            s.reapply_input_at = None;
            if let (Some(xid), Some(x11)) = (s.xid, x11.as_ref()) {
                let _ = x11.set_click_through(xid);
            }
        }
        // Some WMs ignore _NET_WM_STATE set before mapping: ask again once.
        // Unmanaged windows: make sure winit's map-and-raise did not win.
        if !s.hints_reasserted {
            s.hints_reasserted = true;
            if let (Some(kind), Some(xid), Some(x11)) = (s.x11_kind, s.xid, x11.as_ref()) {
                let _ = if kind == X11WindowType::OverrideRedirect {
                    x11.restack(xid, s.spec.layer)
                } else {
                    x11.reassert_desktop_state(xid, s.spec.layer)
                };
            }
        }
    }

    fn window_event_for(&mut self, el: &ActiveEventLoop, id: SurfaceId, event: WindowEvent) {
        let now = Instant::now();
        match event {
            WindowEvent::CloseRequested => self.destroy(id),
            WindowEvent::RedrawRequested => self.draw(id),
            WindowEvent::Resized(new) => {
                let Some(s) = self.surfaces.get_mut(&id) else { return };
                let size = Size::new(new.width.max(1), new.height.max(1));
                let fs = s.window.fullscreen().is_some();
                if s.mode != Mode::Desktop && (s.mode == Mode::Fullscreen) != fs {
                    self.fullscreen_state_changed(id, fs);
                }
                let Some(s) = self.surfaces.get_mut(&id) else { return };
                if size != s.size {
                    s.size = size;
                    if let Some(gl) = &s.gl {
                        let _ = gl.make_current();
                        gl.resize(size);
                    }
                    s.force_draw = true;
                    self.handler.surface_resized(id, size);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.scale = scale_factor;
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                let key = map_key(&event.logical_key);
                self.handler.key(id, key, &self.proxy);
            }
            WindowEvent::CursorEntered { .. } => {
                self.cursor_focus = Some(id);
                if self.surfaces.get(&id).is_some_and(|s| s.mode == Mode::Fullscreen) {
                    self.cursor.moved(now);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if self.cursor_focus == Some(id) {
                    self.cursor_focus = None;
                }
                if self.cursor.disarm() {
                    if let Some(s) = self.surfaces.get(&id) {
                        s.window.set_cursor_visible(true);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some(s) = self.surfaces.get_mut(&id) else { return };
                s.cursor_pos = (position.x, position.y);
                self.cursor_focus = Some(id);
                if s.mode == Mode::Fullscreen && self.cursor.moved(now) {
                    s.window.set_cursor_visible(true);
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                let Some(s) = self.surfaces.get_mut(&id) else { return };
                if s.mode == Mode::Desktop {
                    return;
                }
                let (x, y) = s.cursor_pos;
                if s.clicks.press(now, x, y) {
                    let fs = s.mode == Mode::Fullscreen;
                    tracing::debug!("{id}: double-click, full-screen -> {}", !fs);
                    self.set_fullscreen(id, !fs);
                }
            }
            _ => {}
        }
        let _ = el;
    }

    /// Request redraws that are due and pick the next wake-up.
    fn schedule(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if self.surfaces.values().any(|s| s.idle) {
            let due = *self.next_idle_tick.get_or_insert(now + self.opts.idle_interval());
            if now >= due {
                self.next_idle_tick = Some(now + self.opts.idle_interval());
                if self.handler.idle_tick(now) == DrawResult::Continue {
                    self.resume_all();
                }
            }
        } else {
            self.next_idle_tick = None;
        }
        let mut next_frame: Option<Instant> = None;
        for s in self.surfaces.values_mut() {
            if s.redraw_requested || (s.idle && !s.force_draw) {
                continue;
            }
            if s.force_draw || s.timer.is_due(now) {
                s.window.request_redraw();
                s.redraw_requested = true;
            } else {
                next_frame = earliest([next_frame, s.timer.next_due()]);
            }
        }
        if self.cursor.poll(now) {
            if let Some(s) = self.cursor_focus.and_then(|id| self.surfaces.get(&id)) {
                if s.mode == Mode::Fullscreen {
                    s.window.set_cursor_visible(false);
                }
            }
        }
        if self.flavor == Flavor::Wayland {
            let due = *self.next_monitor_poll.get_or_insert(now + MONITOR_POLL);
            if now >= due {
                self.next_monitor_poll = Some(now + MONITOR_POLL);
                self.publish_outputs(el);
            }
        }
        if self.opts.exit_when_no_surfaces && self.surfaces.is_empty() {
            self.quit = true;
        }
        if self.quit {
            el.exit();
            return;
        }
        // The monitor poll only rides along with wakeups that happen anyway.
        match earliest([next_frame, self.next_idle_tick, self.cursor.deadline()]) {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }

    fn shutdown(&mut self) {
        let ids: Vec<SurfaceId> = self.surfaces.keys().copied().collect();
        for id in ids {
            self.destroy(id);
        }
        if let (Some(w), Some(x11)) = (self.watcher.take(), &self.x11) {
            x11.stop_watcher(w.ctl);
            w.join();
        }
    }
}

/// Pixel rectangle of a desktop surface on an X11 monitor.
fn desktop_px_rect(spec: &SurfaceSpec, monitor: &X11Monitor) -> Rect {
    let scale = if monitor.info.scale > 0.0 { monitor.info.scale } else { 1.0 };
    let logical = Rect::new(
        0,
        0,
        (f64::from(monitor.px.width) / scale).round() as u32,
        (f64::from(monitor.px.height) / scale).round() as u32,
    );
    let r = desktop_rect(spec.anchor, spec.width, spec.height, spec.margin, logical).scaled(scale);
    Rect::new(monitor.px.x + r.x, monitor.px.y + r.y, r.width, r.height)
}

fn map_key(key: &WKey) -> Key {
    match key {
        WKey::Named(NamedKey::ArrowLeft) => Key::Left,
        WKey::Named(NamedKey::ArrowRight) => Key::Right,
        WKey::Named(NamedKey::ArrowUp) => Key::Up,
        WKey::Named(NamedKey::ArrowDown) => Key::Down,
        WKey::Named(NamedKey::Space) => Key::Space,
        WKey::Named(NamedKey::Enter) => Key::Enter,
        WKey::Named(NamedKey::Escape) => Key::Escape,
        WKey::Named(NamedKey::F11) => Key::F11,
        WKey::Character(s) => match s.chars().next().map(|c| c.to_ascii_lowercase()) {
            Some(' ') => Key::Space,
            Some('f') => Key::F,
            Some('h') => Key::H,
            Some('p') => Key::P,
            Some('r') => Key::R,
            Some('q') => Key::Q,
            Some(c @ '0'..='9') => Key::Digit(c as u8 - b'0'),
            _ => Key::Other,
        },
        _ => Key::Other,
    }
}

impl<E: Send + 'static, H: AppHandler<E>> ApplicationHandler<Command<E>> for App<E, H> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.started {
            return;
        }
        self.started = true;
        if let Err(e) = self.init(el) {
            tracing::error!("platform initialisation failed: {e}");
            self.error = Some(e);
            el.exit();
            return;
        }
        self.handler.started(&self.proxy);
        for spec in std::mem::take(&mut self.initial) {
            self.create(el, SurfaceId::next(), spec);
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, cmd: Command<E>) {
        self.command(el, cmd);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        if let Some(&id) = self.by_window.get(&window_id) {
            self.window_event_for(el, id, event);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.started && self.error.is_none() {
            self.schedule(el);
        }
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        self.shutdown();
    }
}

/// Run the winit backend until quit.
pub(crate) fn run<E, H>(
    initial: Vec<SurfaceSpec>,
    opts: PlatformOptions,
    handler: H,
    flavor: Flavor,
) -> Result<(), PlatformError>
where
    E: Send + 'static,
    H: AppHandler<E>,
{
    let mut builder = EventLoop::<Command<E>>::with_user_event();
    match flavor {
        Flavor::X11 => builder.with_x11(),
        Flavor::Wayland => builder.with_wayland(),
    };
    let event_loop = builder.build().map_err(|e| PlatformError::EventLoop(e.to_string()))?;
    let proxy = PlatformProxy::winit(event_loop.create_proxy());
    let mut app = App {
        flavor,
        handler,
        proxy,
        cursor: CursorAutoHide::new(opts.cursor_hide_delay),
        opts,
        initial,
        started: false,
        gl_display: None,
        transparent_config: None,
        opaque_config: None,
        surfaces: BTreeMap::new(),
        by_window: HashMap::new(),
        x11: None,
        watcher: None,
        monitors: Vec::new(),
        wm_name: None,
        active_fullscreen: None,
        next_idle_tick: None,
        cursor_focus: None,
        last_outputs: Vec::new(),
        next_monitor_poll: None,
        quit: false,
        error: None,
    };
    event_loop.run_app(&mut app).map_err(|e| PlatformError::EventLoop(e.to_string()))?;
    match app.error.take() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::config::{Anchor, Dimension, InstanceConfig};

    fn monitor(x: i32, scale: f64) -> X11Monitor {
        X11Monitor {
            info: OutputInfo {
                name: "DP-1".into(),
                description: String::new(),
                x,
                y: 0,
                width: 2560,
                height: 1440,
                scale,
                refresh_mhz: 0,
                primary: true,
            },
            px: Rect::new(x, 0, 2560, 1440),
        }
    }

    #[test]
    fn desktop_rect_in_monitor_pixels() {
        let inst =
            InstanceConfig { anchor: Anchor::Bottom, height: Dimension::Px(100), ..Default::default() };
        let spec = SurfaceSpec::from_instance(&inst, None);
        assert_eq!(desktop_px_rect(&spec, &monitor(1920, 1.0)), Rect::new(1920, 1340, 2560, 100));
        // 100 logical px at scale 2 = 200 physical.
        assert_eq!(desktop_px_rect(&spec, &monitor(0, 2.0)), Rect::new(0, 1240, 2560, 200));
    }

    #[test]
    fn keys_map() {
        assert_eq!(map_key(&WKey::Named(NamedKey::F11)), Key::F11);
        assert_eq!(map_key(&WKey::Character("F".into())), Key::F);
        assert_eq!(map_key(&WKey::Character("5".into())), Key::Digit(5));
        assert_eq!(map_key(&WKey::Character("x".into())), Key::Other);
    }
}
