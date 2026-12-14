//! Native Wayland backend for compositors with `zwlr_layer_shell_v1`
//! (KDE Plasma, sway, Hyprland, other wlroots compositors).
//!
//! * Desktop surfaces are layer surfaces: one per output, keyboard
//!   interactivity `none`, exclusive zone 0 and an **empty input region**, so
//!   the compositor routes every pointer event to whatever is below.
//! * Window / full-screen surfaces are xdg toplevels in the same loop, asking
//!   for server-side decorations through xdg-decoration.
//! * Frames are paced by `wl_surface.frame` callbacks with EGL swap interval
//!   0, so a hidden surface (no callbacks) costs nothing and never blocks the
//!   loop in `eglSwapBuffers`. An fps cap is applied on top.
//!
//! The sctk state ([`WlState`]) is not generic: protocol callbacks only
//! record [`BackendEvent`]s, which the generic [`Driver`] turns into
//! [`AppHandler`] calls after each dispatch.

pub(crate) mod keyboard;
pub(crate) mod outputs;

use std::collections::{BTreeMap, VecDeque};
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use glutin::config::Config;
use glutin::display::{Display, DisplayApiPreference};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::channel::{self, Channel};
use smithay_client_toolkit::reexports::calloop::EventLoop;
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::wl_keyboard::{
    self, KeyState, KeymapFormat, WlKeyboard,
};
use smithay_client_toolkit::reexports::client::protocol::wl_output::{self, WlOutput};
use smithay_client_toolkit::reexports::client::protocol::wl_pointer::WlPointer;
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{
    CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor as LayerAnchor, KeyboardInteractivity, Layer as WlrLayer, LayerShell, LayerShellHandler,
    LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::xdg::window::{Window, WindowConfigure, WindowDecorations, WindowHandler};
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    delegate_shm, delegate_xdg_shell, delegate_xdg_window, registry_handlers,
};
use sonolux_core::config::{Anchor, Layer, Mode};
use sonolux_core::output::OutputInfo;

use self::keyboard::Xkb;
use crate::error::PlatformError;
use crate::gl::{find_config, GlTarget, GL_REQUIRED};
use crate::handler::{AppHandler, SurfaceContext};
use crate::options::PlatformOptions;
use crate::pacing::{earliest, CursorAutoHide, DoubleClick, FrameTimer};
use crate::proxy::{Command, PlatformProxy};
use crate::spec::{anchor_stretch, desktop_size, SurfaceSpec};
use crate::types::{DrawResult, Key, Size, SurfaceId};

/// Linux input event code of the primary mouse button.
const BTN_LEFT: u32 = 0x110;

/// Something the protocol callbacks observed, for the driver to act on.
#[derive(Debug)]
enum BackendEvent {
    /// First configure, new size or new scale.
    Configured(SurfaceId),
    /// A frame callback fired.
    Frame(SurfaceId),
    /// Compositor closed the surface (or the user closed the window).
    Closed(SurfaceId),
    Key(SurfaceId, Key),
    DoubleClick(SurfaceId),
    FullscreenChanged(SurfaceId, bool),
    OutputsChanged,
    OutputRemoved(WlOutput),
}

enum Role {
    Layer(LayerSurface),
    Toplevel(Window),
}

impl Role {
    fn wl_surface(&self) -> &WlSurface {
        match self {
            Self::Layer(l) => l.wl_surface(),
            Self::Toplevel(w) => w.wl_surface(),
        }
    }
}

/// One surface. Field order matters: GL (which references the `wl_surface`
/// through its `wl_egl_window`) is dropped before the role objects.
struct Surf {
    gl: Option<GlTarget>,
    role: Role,
    spec: SurfaceSpec,
    mode: Mode,
    output: Option<WlOutput>,
    output_name: Option<String>,
    /// Logical size from the last configure.
    logical: (u32, u32),
    scale: i32,
    size: Size,
    configured: bool,
    ready: bool,
    frame_pending: bool,
    force_draw: bool,
    idle: bool,
    timer: FrameTimer,
}

struct PointerSeat {
    seat: WlSeat,
    pointer: ThemedPointer,
    focus: Option<SurfaceId>,
    clicks: DoubleClick,
}

struct KeyboardSeat {
    seat: WlSeat,
    keyboard: WlKeyboard,
    xkb: Option<Xkb>,
    focus: Option<SurfaceId>,
}

/// Protocol state (non-generic so sctk's delegate macros apply).
pub(crate) struct WlState {
    conn: Connection,
    qh: QueueHandle<WlState>,
    registry: RegistryState,
    compositor: CompositorState,
    output_state: OutputState,
    seat_state: SeatState,
    shm: Shm,
    xdg: Option<XdgShell>,
    layer_shell: Option<LayerShell>,
    gl_display: Display,
    transparent_config: Option<Config>,
    opaque_config: Option<Config>,
    surfaces: BTreeMap<SurfaceId, Surf>,
    pointers: Vec<PointerSeat>,
    keyboards: Vec<KeyboardSeat>,
    events: VecDeque<BackendEvent>,
    cursor: CursorAutoHide,
    double_click_time: Duration,
    frame_interval: Duration,
    app_id: String,
}

impl WlState {
    fn find(&self, surface: &WlSurface) -> Option<SurfaceId> {
        self.surfaces.iter().find(|(_, s)| s.role.wl_surface() == surface).map(|(id, _)| *id)
    }

    fn find_layer(&self, layer: &LayerSurface) -> Option<SurfaceId> {
        self.surfaces.iter().find(|(_, s)| matches!(&s.role, Role::Layer(l) if l == layer)).map(|(id, _)| *id)
    }

    fn find_window(&self, window: &Window) -> Option<SurfaceId> {
        self.surfaces
            .iter()
            .find(|(_, s)| matches!(&s.role, Role::Toplevel(w) if w == window))
            .map(|(id, _)| *id)
    }

    fn is_fullscreen(&self, id: Option<SurfaceId>) -> bool {
        id.and_then(|id| self.surfaces.get(&id)).is_some_and(|s| s.mode == Mode::Fullscreen)
    }

    fn outputs(&self) -> Vec<(WlOutput, OutputInfo)> {
        outputs::collect(&self.output_state)
    }

    /// Create the protocol objects for a surface; GL follows its first configure.
    fn create(&mut self, id: SurfaceId, spec: SurfaceSpec) -> Result<(), PlatformError> {
        let outputs = self.outputs();
        let target = spec.output.as_deref().and_then(|name| {
            outputs
                .iter()
                .find(|(_, i)| i.name.eq_ignore_ascii_case(name))
                // Names can differ between enumerations; fall back to position.
                .or_else(|| {
                    let want = spec.output_info.as_ref()?;
                    outputs.iter().find(|(_, i)| (i.x, i.y) == (want.x, want.y))
                })
        });
        let mode = spec.mode;
        if mode == Mode::Desktop && spec.output.is_some() && target.is_none() {
            return Err(PlatformError::Unsupported(format!(
                "output {:?} not found",
                spec.output.as_deref().unwrap_or_default()
            )));
        }
        let wl_surface = self.compositor.create_surface(&self.qh);
        let (role, scale) = match mode {
            Mode::Desktop => {
                let shell = self.layer_shell.as_ref().ok_or_else(|| {
                    PlatformError::Unsupported("the compositor has no zwlr_layer_shell_v1".into())
                })?;
                let size_from = target.or_else(|| outputs.first()).map(|(_, i)| i);
                let layer = shell.create_layer_surface(
                    &self.qh,
                    wl_surface,
                    wlr_layer(spec.layer),
                    Some(format!("sonolux-{}", spec.instance)),
                    target.map(|(o, _)| o),
                );
                let (anchor, (w, h)) = layer_geometry(&spec, size_from);
                let [mt, mr, mb, ml] = spec.margin;
                layer.set_anchor(anchor);
                layer.set_size(w, h);
                layer.set_margin(mt, mr, mb, ml);
                layer.set_exclusive_zone(0);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                if spec.click_through {
                    // A region with no rectangles: nothing is input-sensitive.
                    let empty = Region::new(&self.compositor).map_err(PlatformError::wayland)?;
                    layer.wl_surface().set_input_region(Some(empty.wl_region()));
                }
                let scale = size_from.map_or(1, |i| i.scale.round().max(1.0) as i32);
                layer.commit();
                (Role::Layer(layer), scale)
            }
            Mode::Window | Mode::Fullscreen => {
                let xdg = self
                    .xdg
                    .as_ref()
                    .ok_or_else(|| PlatformError::Unsupported("the compositor has no xdg_wm_base".into()))?;
                let window = xdg.create_window(wl_surface, WindowDecorations::RequestServer, &self.qh);
                window.set_title(spec.title.clone());
                window.set_app_id(self.app_id.clone());
                window.set_min_size(Some((160, 90)));
                if mode == Mode::Fullscreen {
                    window.set_fullscreen(target.map(|(o, _)| o));
                }
                window.commit();
                (Role::Toplevel(window), 1)
            }
        };
        let output_name = target.map(|(_, i)| i.name.clone());
        // Some compositors (sway) send the first toplevel configure without a
        // size or the full-screen state; start full-screen surfaces at the
        // output's size rather than the window default.
        let initial = match (mode, target) {
            (Mode::Fullscreen, Some((_, i))) if i.scale > 0.0 => (
                (f64::from(i.width) / i.scale).round() as u32,
                (f64::from(i.height) / i.scale).round() as u32,
            ),
            _ => spec.window_size,
        };
        let surf = Surf {
            gl: None,
            role,
            mode,
            output: target.map(|(o, _)| o.clone()),
            output_name,
            logical: initial,
            spec,
            scale,
            size: Size::default(),
            configured: false,
            ready: false,
            frame_pending: false,
            force_draw: false,
            idle: false,
            timer: FrameTimer::new(self.frame_interval),
        };
        self.surfaces.insert(id, surf);
        Ok(())
    }

    fn set_fullscreen(&mut self, id: SurfaceId, on: bool) {
        let Some(s) = self.surfaces.get(&id) else { return };
        match &s.role {
            Role::Toplevel(w) if on => w.set_fullscreen(s.output.as_ref()),
            Role::Toplevel(w) => w.unset_fullscreen(),
            Role::Layer(_) => tracing::debug!("{id}: desktop surfaces cannot go full-screen"),
        }
    }

    fn show_cursor_on(&self, id: SurfaceId) {
        for p in self.pointers.iter().filter(|p| p.focus == Some(id)) {
            let _ = p.pointer.set_cursor(&self.conn, CursorIcon::Default);
        }
    }
}

fn wlr_layer(layer: Layer) -> WlrLayer {
    match layer {
        Layer::Background => WlrLayer::Background,
        Layer::Bottom => WlrLayer::Bottom,
        Layer::Top => WlrLayer::Top,
        Layer::Overlay => WlrLayer::Overlay,
    }
}

/// Anchor edges and requested size (0 = stretch between anchored edges).
fn layer_geometry(spec: &SurfaceSpec, output: Option<&OutputInfo>) -> (LayerAnchor, (u32, u32)) {
    let (ow, oh) = output
        .map(|o| {
            let s = if o.scale > 0.0 { o.scale } else { 1.0 };
            ((f64::from(o.width) / s).round() as u32, (f64::from(o.height) / s).round() as u32)
        })
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((1920, 1080));
    let (w, h) = desktop_size(spec.anchor, spec.width, spec.height, spec.margin, ow, oh);
    let (sw, sh) = anchor_stretch(spec.anchor);
    let (t, b, l, r) = (LayerAnchor::TOP, LayerAnchor::BOTTOM, LayerAnchor::LEFT, LayerAnchor::RIGHT);
    let anchor = match spec.anchor {
        Anchor::Fill => t | b | l | r,
        Anchor::Top => t | l | r,
        Anchor::Bottom => b | l | r,
        Anchor::Left => l | t | b,
        Anchor::Right => r | t | b,
        Anchor::Center => LayerAnchor::empty(),
        Anchor::TopLeft => t | l,
        Anchor::TopRight => t | r,
        Anchor::BottomLeft => b | l,
        Anchor::BottomRight => b | r,
    };
    (anchor, (if sw { 0 } else { w }, if sh { 0 } else { h }))
}

// ---------------------------------------------------------------------------
// sctk handlers: record events only.

impl CompositorHandler for WlState {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        if let Some(id) = self.find(surface) {
            if let Some(s) = self.surfaces.get_mut(&id) {
                if s.scale != factor && factor > 0 {
                    s.scale = factor;
                    self.events.push_back(BackendEvent::Configured(id));
                }
            }
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _time: u32) {
        if let Some(id) = self.find(surface) {
            self.events.push_back(BackendEvent::Frame(id));
        }
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        output: &WlOutput,
    ) {
        let name = self.output_state.info(output).and_then(|i| i.name);
        if let Some(id) = self.find(surface) {
            if let Some(s) = self.surfaces.get_mut(&id) {
                if s.output_name.is_none() || matches!(s.role, Role::Toplevel(_)) {
                    s.output_name = name;
                }
            }
        }
    }

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl OutputHandler for WlState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.events.push_back(BackendEvent::OutputsChanged);
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.events.push_back(BackendEvent::OutputsChanged);
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.events.push_back(BackendEvent::OutputRemoved(output));
        self.events.push_back(BackendEvent::OutputsChanged);
    }
}

impl LayerShellHandler for WlState {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(id) = self.find_layer(layer) {
            self.events.push_back(BackendEvent::Closed(id));
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let Some(id) = self.find_layer(layer) else { return };
        let Some(s) = self.surfaces.get_mut(&id) else { return };
        let outputs = outputs::collect(&self.output_state);
        let info = outputs
            .iter()
            .find(|(o, _)| Some(o) == s.output.as_ref())
            .or_else(|| outputs.first())
            .map(|(_, i)| i);
        let (_, (rw, rh)) = layer_geometry(&s.spec, info);
        // 0 means "you choose": use what we asked for.
        let (w, h) = configure.new_size;
        s.logical = (if w == 0 { rw.max(1) } else { w }, if h == 0 { rh.max(1) } else { h });
        s.configured = true;
        self.events.push_back(BackendEvent::Configured(id));
    }
}

impl WindowHandler for WlState {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, window: &Window) {
        if let Some(id) = self.find_window(window) {
            self.events.push_back(BackendEvent::Closed(id));
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        _serial: u32,
    ) {
        let Some(id) = self.find_window(window) else { return };
        let Some(s) = self.surfaces.get_mut(&id) else { return };
        let (w, h) = configure.new_size;
        let fallback = s.logical;
        s.logical = (w.map_or(fallback.0, |v| v.get()), h.map_or(fallback.1, |v| v.get()));
        let fullscreen = configure.is_fullscreen();
        let mode = if fullscreen { Mode::Fullscreen } else { Mode::Window };
        if s.configured && mode != s.mode {
            self.events.push_back(BackendEvent::FullscreenChanged(id, fullscreen));
        }
        s.mode = mode;
        s.configured = true;
        self.events.push_back(BackendEvent::Configured(id));
    }
}

impl SeatHandler for WlState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer if !self.pointers.iter().any(|p| p.seat == seat) => {
                let cursor_surface = self.compositor.create_surface(qh);
                match self.seat_state.get_pointer_with_theme(
                    qh,
                    &seat,
                    self.shm.wl_shm(),
                    cursor_surface,
                    ThemeSpec::default(),
                ) {
                    Ok(pointer) => self.pointers.push(PointerSeat {
                        seat,
                        pointer,
                        focus: None,
                        clicks: DoubleClick::new(self.double_click_time),
                    }),
                    Err(e) => tracing::warn!("cannot use pointer: {e}"),
                }
            }
            Capability::Keyboard if !self.keyboards.iter().any(|k| k.seat == seat) => {
                let keyboard = seat.get_keyboard(qh, ());
                self.keyboards.push(KeyboardSeat { seat, keyboard, xkb: None, focus: None });
            }
            _ => {}
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer => self.pointers.retain(|p| p.seat != seat),
            Capability::Keyboard => self.keyboards.retain(|k| {
                if k.seat == seat && k.keyboard.version() >= 3 {
                    k.keyboard.release();
                }
                k.seat != seat
            }),
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        self.pointers.retain(|p| p.seat != seat);
        self.keyboards.retain(|k| k.seat != seat);
    }
}

impl PointerHandler for WlState {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        _: &QueueHandle<Self>,
        pointer: &WlPointer,
        events: &[PointerEvent],
    ) {
        let now = Instant::now();
        for ev in events {
            let id = self.find(&ev.surface);
            let fullscreen = self.is_fullscreen(id);
            let toplevel =
                id.and_then(|id| self.surfaces.get(&id)).is_some_and(|s| matches!(s.role, Role::Toplevel(_)));
            let Some(p) = self.pointers.iter_mut().find(|p| p.pointer.pointer() == pointer) else { return };
            match ev.kind {
                PointerEventKind::Enter { .. } => {
                    p.focus = id;
                    // A cursor must be set on every enter.
                    let _ = p.pointer.set_cursor(conn, CursorIcon::Default);
                    if fullscreen {
                        self.cursor.moved(now);
                    }
                }
                PointerEventKind::Leave { .. } => {
                    p.focus = None;
                    self.cursor.disarm();
                }
                PointerEventKind::Motion { .. } | PointerEventKind::Press { .. }
                    if fullscreen && self.cursor.moved(now) =>
                {
                    let _ = p.pointer.set_cursor(conn, CursorIcon::Default);
                }
                _ => {}
            }
            if let PointerEventKind::Press { button: BTN_LEFT, .. } = ev.kind {
                if let (Some(id), true) = (id, toplevel) {
                    if p.clicks.press(now, ev.position.0, ev.position.1) {
                        self.events.push_back(BackendEvent::DoubleClick(id));
                    }
                }
            }
        }
    }
}

impl Dispatch<WlKeyboard, ()> for WlState {
    fn event(
        state: &mut Self,
        keyboard: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let entered = match &event {
            wl_keyboard::Event::Enter { surface, .. } => state.find(surface),
            _ => None,
        };
        let Some(k) = state.keyboards.iter_mut().find(|k| &k.keyboard == keyboard) else { return };
        match event {
            wl_keyboard::Event::Keymap { format: WEnum::Value(KeymapFormat::XkbV1), fd, size } => {
                k.xkb = Xkb::from_fd(fd, size);
                if k.xkb.is_none() {
                    tracing::warn!("keymap unusable (libxkbcommon missing?); using US key positions");
                }
            }
            wl_keyboard::Event::Enter { .. } => k.focus = entered,
            wl_keyboard::Event::Leave { .. } => k.focus = None,
            wl_keyboard::Event::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                if let Some(x) = k.xkb.as_mut() {
                    x.update_mask(mods_depressed, mods_latched, mods_locked, group);
                }
            }
            wl_keyboard::Event::Key { key, state: WEnum::Value(KeyState::Pressed), .. } => {
                let mapped = match &k.xkb {
                    Some(x) => Key::from_keysym(x.keysym(key)),
                    None => Key::from_evdev(key),
                };
                if let Some(id) = k.focus {
                    state.events.push_back(BackendEvent::Key(id, mapped));
                }
            }
            _ => {}
        }
    }
}

impl ShmHandler for WlState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for WlState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(WlState);
delegate_output!(WlState);
delegate_seat!(WlState);
delegate_pointer!(WlState);
delegate_shm!(WlState);
delegate_layer!(WlState);
delegate_xdg_shell!(WlState);
delegate_xdg_window!(WlState);
delegate_registry!(WlState);

// ---------------------------------------------------------------------------
// Generic driver: turns backend events into AppHandler calls and draws.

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
        let phys = Size::new(s.logical.0.max(1) * scale as u32, s.logical.1.max(1) * scale as u32);
        s.role.wl_surface().set_buffer_scale(scale);
        s.force_draw = true;
        match &s.gl {
            None => {
                let config = if s.spec.transparent() { &wl.transparent_config } else { &wl.opaque_config };
                let Some(config) = config.clone() else {
                    tracing::error!("{id}: no suitable EGL config: {GL_REQUIRED}");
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
                        s.size = phys;
                        let gl = s.gl.insert(gl);
                        let mut ctx = SurfaceContext {
                            id,
                            gl: gl.gl(),
                            gl_api: gl.api(),
                            size: phys,
                            scale: f64::from(scale),
                            mode: s.mode,
                            transparent: s.spec.transparent(),
                            output: s.output_name.as_deref(),
                            instance: &s.spec.instance,
                        };
                        handler.surface_ready(&mut ctx);
                        s.ready = true;
                        tracing::info!("{id}: ready, {phys} at scale {scale}");
                    }
                    Err(e) => {
                        tracing::error!("{id}: cannot create GL surface: {e}");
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
        if let Err(e) = gl.make_current() {
            tracing::warn!("{id}: make_current failed: {e}");
            return;
        }
        let mut ctx = SurfaceContext {
            id,
            gl: gl.gl(),
            gl_api: gl.api(),
            size: s.size,
            scale: f64::from(s.scale),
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
        if let Err(e) = gl.swap() {
            tracing::warn!("{id}: swap failed: {e}");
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
        app_id: opts.app_id.clone(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::config::{Dimension, InstanceConfig};

    fn spec(anchor: Anchor) -> SurfaceSpec {
        let inst = InstanceConfig {
            anchor,
            width: Dimension::Px(300),
            height: Dimension::Percent(50.0),
            ..Default::default()
        };
        SurfaceSpec::from_instance(&inst, None)
    }

    fn output(scale: f64) -> OutputInfo {
        OutputInfo {
            name: "DP-1".into(),
            description: String::new(),
            x: 0,
            y: 0,
            width: 2560,
            height: 1440,
            scale,
            refresh_mhz: 60_000,
            primary: true,
        }
    }

    #[test]
    fn layer_anchor_and_size() {
        let o = output(2.0);
        let (a, size) = layer_geometry(&spec(Anchor::Bottom), Some(&o));
        assert_eq!(a, LayerAnchor::BOTTOM | LayerAnchor::LEFT | LayerAnchor::RIGHT);
        assert_eq!(size, (0, 360), "width stretches, 50% of 720 logical");
        let (a, size) = layer_geometry(&spec(Anchor::Center), Some(&o));
        assert_eq!(a, LayerAnchor::empty());
        assert_eq!(size, (300, 360));
        let (a, size) = layer_geometry(&spec(Anchor::Fill), Some(&o));
        assert!(a.contains(LayerAnchor::TOP | LayerAnchor::BOTTOM | LayerAnchor::LEFT | LayerAnchor::RIGHT));
        assert_eq!(size, (0, 0));
        let (a, size) = layer_geometry(&spec(Anchor::Right), None);
        assert_eq!(a, LayerAnchor::RIGHT | LayerAnchor::TOP | LayerAnchor::BOTTOM);
        assert_eq!(size, (300, 0));
    }

    #[test]
    fn layers_map() {
        assert_eq!(wlr_layer(Layer::Bottom), WlrLayer::Bottom);
        assert_eq!(wlr_layer(Layer::Background), WlrLayer::Background);
        assert_eq!(wlr_layer(Layer::Top), WlrLayer::Top);
        assert_eq!(wlr_layer(Layer::Overlay), WlrLayer::Overlay);
    }
}
