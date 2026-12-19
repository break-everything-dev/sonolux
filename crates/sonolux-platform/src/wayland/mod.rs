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
//! The sctk state ([`WlState`]) is not generic: protocol callbacks
//! (`handlers`) only record [`BackendEvent`]s, which the generic driver
//! (`driver`) turns into [`crate::AppHandler`] calls after each dispatch.
//! Surface creation and layer geometry live in `surface`.

mod driver;
mod handlers;
pub(crate) mod keyboard;
pub(crate) mod namespace;
pub(crate) mod outputs;
mod surface;

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use glutin::config::Config;
use glutin::display::Display;
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::output::OutputState;
use smithay_client_toolkit::reexports::client::protocol::wl_keyboard::WlKeyboard;
use smithay_client_toolkit::reexports::client::protocol::wl_output::WlOutput;
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::RegistryState;
use smithay_client_toolkit::seat::pointer::ThemedPointer;
use smithay_client_toolkit::seat::SeatState;
use smithay_client_toolkit::shell::wlr_layer::{LayerShell, LayerSurface};
use smithay_client_toolkit::shell::xdg::window::Window;
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::Shm;
use sonolux_core::config::Mode;
use sonolux_core::output::OutputInfo;

use self::keyboard::Xkb;
use crate::gl::GlTarget;
use crate::options::BufferScale;
use crate::pacing::{CursorAutoHide, DoubleClick, FrameTimer};
use crate::spec::SurfaceSpec;
use crate::types::{Key, Size, SurfaceId};

pub(crate) use driver::run;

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
    /// The output's integer scale, as the compositor prefers it.
    scale: i32,
    /// The scale the buffer is drawn at: `scale`, or 1 for a logical-size
    /// buffer (see [`crate::BufferScale`]).
    buffer_scale: i32,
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
    /// Who the compositor is: decides the layer namespace (see `namespace`).
    compositor_kind: namespace::Compositor,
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
    desktop_frame_interval: Duration,
    app_id: String,
    /// Buffer size on high-DPI outputs.
    buffer_scale: BufferScale,
    /// Whether OpenGL draws on the CPU; `None` until the first context exists.
    software: Option<bool>,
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
}
