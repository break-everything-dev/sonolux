//! sctk protocol handlers. They only record [`BackendEvent`]s (and keep
//! seat state); the driver acts on the events after each dispatch.

use std::time::Instant;

use smithay_client_toolkit::compositor::CompositorHandler;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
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
    CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{LayerShellHandler, LayerSurface, LayerSurfaceConfigure};
use smithay_client_toolkit::shell::xdg::window::{Window, WindowConfigure, WindowHandler};
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    delegate_shm, delegate_xdg_shell, delegate_xdg_window, registry_handlers,
};
use sonolux_core::config::Mode;

use super::keyboard::Xkb;
use super::surface::layer_geometry;
use super::{outputs, BackendEvent, KeyboardSeat, PointerSeat, Role, WlState};
use crate::pacing::DoubleClick;
use crate::types::Key;

/// Linux input event code of the primary mouse button.
const BTN_LEFT: u32 = 0x110;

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
