//! The generic driver: turns backend events into [`AppHandler`] calls,
//! paces and draws frames, and runs the event loop.

use std::collections::{BTreeMap, VecDeque};
use std::ptr::NonNull;
use std::time::Instant;

use glow::HasContext;
use glutin::display::{Display, DisplayApiPreference};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::output::OutputState;
use smithay_client_toolkit::reexports::calloop::channel::{self, Channel};
use smithay_client_toolkit::reexports::calloop::EventLoop;
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::{Connection, Proxy};
use smithay_client_toolkit::registry::RegistryState;
use smithay_client_toolkit::seat::SeatState;
use smithay_client_toolkit::shell::wlr_layer::LayerShell;
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::Shm;
use sonolux_core::config::Mode;
use sonolux_core::graphics::is_software_renderer;
use sonolux_core::output::OutputInfo;

use super::surface::layer_geometry;
use super::{BackendEvent, Role, WlState};
use crate::error::PlatformError;
use crate::gl::{find_config, GlTarget, GL_REQUIRED};
use crate::handler::{AppHandler, SurfaceContext};
use crate::options::PlatformOptions;
use crate::pacing::{earliest, CursorAutoHide};
use crate::proxy::{Command, PlatformProxy};
use crate::spec::SurfaceSpec;
use crate::types::{DrawResult, Size, SurfaceId};

struct Driver<E: Send + 'static, H: AppHandler<E>> {
    wl: WlState,
    handler: H,
    proxy: PlatformProxy<E>,
    opts: PlatformOptions,
    quit: bool,
    next_idle_tick: Option<Instant>,
    last_outputs: Vec<OutputInfo>,
    /// Reused id buffer (no per-frame allocation).
    scratch: Vec<SurfaceId>,
}

impl<E: Send + 'static, H: AppHandler<E>> Driver<E, H> {
    fn command(&mut self, cmd: Command<E>) {
        match cmd {
            Command::User(e) => self.handler.user_event(e, &self.proxy),
            Command::Create(id, spec) => self.create(id, *spec),
            Command::Destroy(id) => self.destroy(id),
            Command::SetFullscreen(id, on) => self.wl.set_fullscreen(id, on),
            Command::Wake => self.resume_all(),
            Command::Quit => self.quit = true,
            Command::Internal(_) => {}
        }
    }

    fn create(&mut self, id: SurfaceId, spec: SurfaceSpec) {
        let label = format!(
            "{} ({:?} on {})",
            spec.instance,
            spec.mode,
            spec.output.as_deref().unwrap_or("any output")
        );
        if let Err(e) = self.wl.create(id, spec) {
            tracing::error!("cannot create surface {label}: {e}");
            self.handler.surface_closed(id);
        } else {
            tracing::debug!("{id}: created {label}");
        }
    }

    fn destroy(&mut self, id: SurfaceId) {
        let Some(s) = self.wl.surfaces.remove(&id) else { return };
        if let Some(gl) = &s.gl {
            let _ = gl.make_current();
        }
        self.handler.surface_closed(id);
        drop(s);
        for p in &mut self.wl.pointers {
            if p.focus == Some(id) {
                p.focus = None;
            }
        }
        for k in &mut self.wl.keyboards {
            if k.focus == Some(id) {
                k.focus = None;
            }
        }
        tracing::debug!("{id}: destroyed");
    }

    fn resume_all(&mut self) {
        for s in self.wl.surfaces.values_mut() {
            if s.idle {
                s.idle = false;
                s.timer.reset();
            }
        }
    }

    fn handle(&mut self, ev: BackendEvent) {
        match ev {
            BackendEvent::Configured(id) => self.configured(id),
            BackendEvent::Frame(id) => {
                if let Some(s) = self.wl.surfaces.get_mut(&id) {
                    s.frame_pending = false;
                }
            }
            BackendEvent::Closed(id) => self.destroy(id),
            BackendEvent::Key(id, key) => self.handler.key(id, key, &self.proxy),
            BackendEvent::DoubleClick(id) => {
                let fs = self.wl.is_fullscreen(Some(id));
                self.wl.set_fullscreen(id, !fs);
            }
            BackendEvent::FullscreenChanged(id, fs) => {
                let now = Instant::now();
                if fs {
                    if self.wl.pointers.iter().any(|p| p.focus == Some(id)) {
                        self.wl.cursor.moved(now);
                    }
                } else if self.wl.cursor.disarm() {
                    self.wl.show_cursor_on(id);
                }
                self.handler.fullscreen_changed(id, fs);
            }
            BackendEvent::OutputsChanged => self.outputs_changed(),
            BackendEvent::OutputRemoved(o) => {
                let gone: Vec<SurfaceId> = self
                    .wl
                    .surfaces
                    .iter()
                    .filter(|(_, s)| s.mode == Mode::Desktop && s.output.as_ref() == Some(&o))
                    .map(|(id, _)| *id)
                    .collect();
                for id in gone {
                    tracing::info!("{id}: output removed, closing");
                    self.destroy(id);
                }
            }
        }
    }

    fn outputs_changed(&mut self) {
        let outputs = self.wl.outputs();
        let infos: Vec<OutputInfo> = outputs.iter().map(|(_, i)| i.clone()).collect();
        if infos == self.last_outputs {
            return;
        }
        // Percent sizes follow the output's new resolution.
        for s in self.wl.surfaces.values() {
            if let Role::Layer(layer) = &s.role {
                let info = outputs.iter().find(|(o, _)| Some(o) == s.output.as_ref()).map(|(_, i)| i);
                if let Some(info) = info {
                    let (_, (w, h)) = layer_geometry(&s.spec, Some(info));
                    layer.set_size(w, h);
                    layer.commit();
                }
            }
        }
        self.last_outputs = infos;
        self.handler.outputs_changed(&self.last_outputs, &self.proxy);
    }

    /// Apply a configure: create GL on the first one, resize afterwards.
    fn configured(&mut self, id: SurfaceId) {
        let Driver { wl, handler, .. } = self;
        let Some(s) = wl.surfaces.get_mut(&id) else { return };
        if !s.configured {
            return;
        }
        let scale = s.scale.max(1);
        s.buffer_scale = wl.buffer_scale.pick(scale, wl.software);
        let mut phys = buffer_size(s.logical, s.buffer_scale);
        s.role.wl_surface().set_buffer_scale(s.buffer_scale);
        s.force_draw = true;
        match &s.gl {
            None => {
                let config = if s.spec.transparent() { &wl.transparent_config } else { &wl.opaque_config };
                let Some(config) = config.clone() else {
                    let error = format!("no suitable EGL config: {GL_REQUIRED}");
                    tracing::error!("{id}: {error}");
                    handler.surface_failed(id, &error);
                    self.destroy(id);
                    return;
                };
                let ptr = s.role.wl_surface().id().as_ptr();
                let Some(ptr) = NonNull::new(ptr.cast()) else { return };
                let raw = RawWindowHandle::Wayland(WaylandWindowHandle::new(ptr));
                // SAFETY: `raw` is this surface's live wl_surface; the GlTarget
                // is stored in the same `Surf` and dropped before it.
                match unsafe { GlTarget::new(&wl.gl_display, &config, raw, phys) } {
                    Ok(gl) => {
                        // Never block in eglSwapBuffers: frame callbacks pace us.
                        gl.set_vsync(false);
                        if wl.software.is_none() {
                            // The first context tells whether OpenGL runs on the
                            // CPU; a logical-size buffer may follow from that.
                            // SAFETY: the new context is current (GlTarget::new).
                            let renderer = unsafe { gl.gl().get_parameter_string(glow::RENDERER) };
                            wl.software = Some(is_software_renderer(&renderer));
                            let picked = wl.buffer_scale.pick(scale, wl.software);
                            if picked != s.buffer_scale {
                                s.buffer_scale = picked;
                                phys = buffer_size(s.logical, picked);
                                s.role.wl_surface().set_buffer_scale(picked);
                                gl.resize(phys);
                            }
                        }
                        s.size = phys;
                        let gl = s.gl.insert(gl);
                        let mut ctx = SurfaceContext {
                            id,
                            gl: gl.gl(),
                            gl_api: gl.api(),
                            size: phys,
                            scale: f64::from(s.buffer_scale),
                            mode: s.mode,
                            transparent: s.spec.transparent(),
                            output: s.output_name.as_deref(),
                            instance: &s.spec.instance,
                        };
                        handler.surface_ready(&mut ctx);
                        s.ready = true;
                        if s.buffer_scale == scale {
                            tracing::info!("{id}: ready, {phys} at scale {scale}");
                        } else {
                            tracing::info!(
                                "{id}: ready, {phys} at scale {scale}, drawn at the logical size (render.hidpi)"
                            );
                        }
                    }
                    Err(e) => {
                        tracing::error!("{id}: cannot create GL surface: {e}");
                        handler.surface_failed(id, &e.to_string());
                        self.destroy(id);
                    }
                }
            }
            Some(gl) if phys != s.size => {
                let _ = gl.make_current();
                gl.resize(phys);
                s.size = phys;
                handler.surface_resized(id, phys);
            }
            Some(_) => {}
        }
    }

    fn draw(&mut self, id: SurfaceId, now: Instant) {
        let Driver { wl, handler, next_idle_tick, opts, .. } = self;
        let Some(s) = wl.surfaces.get_mut(&id) else { return };
        let Some(gl) = s.gl.as_ref() else { return };
        let current = gl.make_current();
        if let Err(e) = &current {
            tracing::warn!("{id}: make_current failed: {e}");
            if let Some(reason) = gl.loss(&current, false) {
                handler.graphics_lost(id, &reason);
            }
            return;
        }
        let mut ctx = SurfaceContext {
            id,
            gl: gl.gl(),
            gl_api: gl.api(),
            size: s.size,
            scale: f64::from(s.buffer_scale),
            mode: s.mode,
            transparent: s.spec.transparent(),
            output: s.output_name.as_deref(),
            instance: &s.spec.instance,
        };
        let result = handler.draw(&mut ctx, now);
        let surface = s.role.wl_surface();
        match result {
            DrawResult::Continue => {
                // Requested before the swap, so it is part of the same commit.
                surface.frame(&wl.qh, surface.clone());
                s.frame_pending = true;
                s.idle = false;
            }
            DrawResult::Idle => {
                s.idle = true;
                next_idle_tick.get_or_insert(now + opts.idle_interval());
            }
        }
        s.force_draw = false;
        let swapped = gl.swap();
        if let Err(e) = &swapped {
            tracing::warn!("{id}: swap failed: {e}");
        }
        if let Some(reason) = gl.loss(&swapped, true) {
            tracing::error!("{id}: {reason}");
            handler.graphics_lost(id, &reason);
        }
        s.timer.drawn(now);
    }

    /// Everything that happens between two dispatches.
    fn process(&mut self) {
        while let Some(ev) = self.wl.events.pop_front() {
            self.handle(ev);
        }
        let now = Instant::now();
        if self.wl.surfaces.values().any(|s| s.ready && s.idle) {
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
        let mut ids = std::mem::take(&mut self.scratch);
        ids.clear();
        ids.extend(
            self.wl
                .surfaces
                .iter()
                .filter(|(_, s)| {
                    s.ready && (s.force_draw || (!s.idle && !s.frame_pending && s.timer.is_due(now)))
                })
                .map(|(id, _)| *id),
        );
        for &id in &ids {
            self.draw(id, now);
        }
        self.scratch = ids;
        if self.wl.cursor.poll(now) {
            for p in &self.wl.pointers {
                if self.wl.is_fullscreen(p.focus) {
                    let _ = p.pointer.hide_cursor();
                }
            }
        }
        if self.opts.exit_when_no_surfaces && self.wl.surfaces.is_empty() {
            self.quit = true;
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        let frames = self
            .wl
            .surfaces
            .values()
            .filter(|s| s.ready && !s.idle && !s.frame_pending)
            .map(|s| Some(s.timer.next_due().unwrap_or(now)))
            .min()
            .flatten();
        earliest([frames, self.next_idle_tick, self.wl.cursor.deadline()])
    }

    fn shutdown(&mut self) {
        let ids: Vec<SurfaceId> = self.wl.surfaces.keys().copied().collect();
        for id in ids {
            self.destroy(id);
        }
        let _ = self.wl.conn.flush();
    }
}

/// Run the layer-shell backend until quit.
pub(crate) fn run<E, H>(
    initial: Vec<SurfaceSpec>,
    opts: PlatformOptions,
    handler: H,
) -> Result<(), PlatformError>
where
    E: Send + 'static,
    H: AppHandler<E>,
{
    let conn = Connection::connect_to_env().map_err(PlatformError::wayland)?;
    let (globals, mut queue) = registry_queue_init::<WlState>(&conn).map_err(PlatformError::wayland)?;
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).map_err(PlatformError::wayland)?;
    let shm = Shm::bind(&globals, &qh).map_err(PlatformError::wayland)?;
    let layer_shell = LayerShell::bind(&globals, &qh).ok();
    let xdg = XdgShell::bind(&globals, &qh).ok();
    if layer_shell.is_none() {
        tracing::warn!("no zwlr_layer_shell_v1: desktop surfaces are unavailable");
    }
    let compositor_kind = {
        let process = crate::env::peer_process_name(&conn);
        let globals: Vec<(String, u32)> =
            globals.contents().with_list(|l| l.iter().map(|g| (g.interface.clone(), g.version)).collect());
        super::namespace::Compositor::detect(
            process.as_deref(),
            globals.iter().map(|(i, v)| (i.as_str(), *v)),
        )
    };
    if compositor_kind.is_kwin_6() {
        tracing::info!(
            "KWin 6: desktop surfaces are typed (\"desktop\" under windows, \"dock\" above), so Show Desktop leaves them alone"
        );
    }

    let display_ptr = NonNull::new(conn.backend().display_ptr().cast())
        .ok_or_else(|| PlatformError::Wayland("no wl_display pointer (system backend missing)".into()))?;
    let raw_display = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display_ptr));
    // SAFETY: the wl_display belongs to `conn`, which lives in `WlState`
    // for as long as the GL display.
    let gl_display =
        unsafe { Display::new(raw_display, DisplayApiPreference::Egl) }.map_err(PlatformError::gl)?;
    let transparent_config = find_config(&gl_display, true);
    let opaque_config = find_config(&gl_display, false).or_else(|| transparent_config.clone());
    if transparent_config.is_none() {
        tracing::warn!("no EGL config with alpha: desktop surfaces cannot be transparent");
    }
    if opaque_config.is_none() {
        tracing::error!("no usable EGL config: {GL_REQUIRED}");
    }

    let mut wl = WlState {
        conn: conn.clone(),
        qh: qh.clone(),
        registry: RegistryState::new(&globals),
        compositor,
        output_state: OutputState::new(&globals, &qh),
        seat_state: SeatState::new(&globals, &qh),
        shm,
        xdg,
        layer_shell,
        compositor_kind,
        gl_display,
        transparent_config,
        opaque_config,
        surfaces: BTreeMap::new(),
        pointers: Vec::new(),
        keyboards: Vec::new(),
        events: VecDeque::with_capacity(32),
        cursor: CursorAutoHide::new(opts.cursor_hide_delay),
        double_click_time: opts.double_click_time,
        frame_interval: opts.frame_interval(),
        desktop_frame_interval: opts.frame_interval_for(Mode::Desktop),
        app_id: opts.app_id.clone(),
        buffer_scale: opts.buffer_scale,
        software: None,
    };
    // Learn the outputs (wl_output, then xdg-output) before placing surfaces.
    for _ in 0..2 {
        queue.roundtrip(&mut wl).map_err(PlatformError::wayland)?;
    }
    wl.events.clear();

    let mut event_loop: EventLoop<'_, Driver<E, H>> =
        EventLoop::try_new().map_err(|e| PlatformError::EventLoop(e.to_string()))?;
    let (tx, rx): (channel::Sender<Command<E>>, Channel<Command<E>>) = channel::channel();
    let proxy = PlatformProxy::calloop(tx);
    let handle = event_loop.handle();
    handle
        .insert_source(WaylandSource::new(conn, queue), |_, queue, d: &mut Driver<E, H>| {
            queue.dispatch_pending(&mut d.wl)
        })
        .map_err(|e| PlatformError::EventLoop(e.error.to_string()))?;
    handle
        .insert_source(rx, |ev, _, d: &mut Driver<E, H>| {
            if let channel::Event::Msg(cmd) = ev {
                d.command(cmd);
            }
        })
        .map_err(|e| PlatformError::EventLoop(e.error.to_string()))?;

    let last_outputs = wl.outputs().into_iter().map(|(_, i)| i).collect();
    let mut d = Driver {
        wl,
        handler,
        proxy,
        opts,
        quit: false,
        next_idle_tick: None,
        last_outputs,
        scratch: Vec::with_capacity(8),
    };
    d.handler.started(&d.proxy);
    for spec in initial {
        d.create(SurfaceId::next(), spec);
    }
    loop {
        d.process();
        if d.quit {
            break;
        }
        let timeout = d.next_deadline().map(|t| t.saturating_duration_since(Instant::now()));
        event_loop.dispatch(timeout, &mut d).map_err(|e| PlatformError::EventLoop(e.to_string()))?;
    }
    d.shutdown();
    Ok(())
}

/// Buffer size in pixels for a `logical` size drawn at `buffer_scale`.
fn buffer_size(logical: (u32, u32), buffer_scale: i32) -> Size {
    let k = buffer_scale.max(1).unsigned_abs();
    Size::new(logical.0.max(1).saturating_mul(k), logical.1.max(1).saturating_mul(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_size_is_logical_times_scale() {
        assert_eq!(buffer_size((1920, 1080), 2), Size::new(3840, 2160));
        assert_eq!(buffer_size((1920, 1080), 1), Size::new(1920, 1080));
        assert_eq!(buffer_size((0, 0), 2), Size::new(2, 2), "never an empty buffer");
        assert_eq!(buffer_size((1920, 1080), 0), Size::new(1920, 1080));
        assert_eq!(buffer_size((1920, 1080), -3), Size::new(1920, 1080));
        assert_eq!(buffer_size((u32::MAX, 10), 2), Size::new(u32::MAX, 20), "saturates");
    }
}
