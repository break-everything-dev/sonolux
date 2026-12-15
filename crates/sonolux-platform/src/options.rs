//! Options for [`crate::run`].

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use sonolux_core::config::RenderConfig;

/// Which windowing backend to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackendChoice {
    /// Pick per session (see the table in `docs/dev/platform.md`):
    /// Wayland with layer-shell → [`Self::LayerShell`]; Wayland without it
    /// (GNOME) → [`Self::X11`] through XWayland when desktop surfaces are
    /// needed, else [`Self::Wayland`]; X11 → [`Self::X11`].
    #[default]
    Auto,
    /// Native Wayland with `zwlr_layer_shell_v1` desktop surfaces and
    /// xdg-shell windows (KDE Plasma, sway, Hyprland, ...).
    LayerShell,
    /// X11 (or XWayland) through winit, with EWMH desktop hints.
    X11,
    /// Native Wayland through winit (window / full-screen only; desktop mode
    /// is refused because there is no layer-shell).
    Wayland,
}

impl fmt::Display for BackendChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Auto => "auto",
            Self::LayerShell => "layer-shell",
            Self::X11 => "x11",
            Self::Wayland => "wayland",
        })
    }
}

impl FromStr for BackendChoice {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "layer-shell" | "layershell" | "wlr" | "wayland-layer-shell" => Ok(Self::LayerShell),
            "x11" | "xwayland" | "xorg" => Ok(Self::X11),
            "wayland" | "winit-wayland" => Ok(Self::Wayland),
            other => Err(format!("unknown backend {other:?}: use auto, layer-shell, x11 or wayland")),
        }
    }
}

/// OpenGL platform API preference on X11 (Wayland always uses EGL).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum X11GlApi {
    /// EGL, falling back to GLX when EGL offers no ARGB (transparent) config
    /// or is unavailable.
    #[default]
    Auto,
    /// EGL only.
    Egl,
    /// GLX only.
    Glx,
}

/// Options for [`crate::run`].
#[derive(Debug, Clone, PartialEq)]
pub struct PlatformOptions {
    /// Backend selection.
    pub backend: BackendChoice,
    /// Frame-rate cap for window and full-screen surfaces.
    pub fps: u32,
    /// Frame-rate cap for desktop-mode surfaces.
    pub desktop_fps: u32,
    /// Synchronise buffer swaps with the display (X11/winit). Wayland always
    /// paces with frame callbacks instead.
    pub vsync: bool,
    /// Rate of [`crate::AppHandler::idle_tick`] while surfaces are idle.
    pub idle_poll_hz: f32,
    /// Pick a backend able to host desktop-mode surfaces even if none of the
    /// initial surfaces is in desktop mode (a daemon that may create them
    /// later). Matters on GNOME Wayland, where that means XWayland.
    pub expect_desktop: bool,
    /// Return from [`crate::run`] once the last surface has closed.
    pub exit_when_no_surfaces: bool,
    /// Wayland `app_id` and X11 `WM_CLASS`.
    pub app_id: String,
    /// Hide the pointer over full-screen surfaces after this long without motion.
    pub cursor_hide_delay: Duration,
    /// Maximum delay between the two clicks of a double-click.
    pub double_click_time: Duration,
    /// X11 only: watch the active window and report
    /// [`crate::AppHandler::occlusion_changed`] when a full-screen
    /// application covers a desktop surface's monitor.
    pub watch_fullscreen_apps: bool,
    /// X11 only: OpenGL platform API.
    pub x11_gl: X11GlApi,
}

impl Default for PlatformOptions {
    fn default() -> Self {
        Self {
            backend: BackendChoice::Auto,
            fps: 60,
            desktop_fps: 30,
            vsync: true,
            idle_poll_hz: 4.0,
            expect_desktop: false,
            exit_when_no_surfaces: false,
            app_id: "sonolux".into(),
            cursor_hide_delay: Duration::from_secs(2),
            double_click_time: Duration::from_millis(400),
            watch_fullscreen_apps: true,
            x11_gl: X11GlApi::Auto,
        }
    }
}

impl PlatformOptions {
    /// Options derived from the `[render]` section of the user configuration.
    pub fn from_render_config(render: &RenderConfig) -> Self {
        Self {
            fps: render.fps.max(1),
            desktop_fps: render.desktop_fps.max(1),
            vsync: render.vsync,
            idle_poll_hz: render.idle_poll_hz,
            watch_fullscreen_apps: render.pause_on_fullscreen_app,
            ..Self::default()
        }
    }

    /// Time between frames at the fps cap.
    pub(crate) fn frame_interval(&self) -> Duration {
        Duration::from_secs_f64(1.0 / f64::from(self.fps.max(1)))
    }

    /// Time between frames for a surface in `mode`: desktop layers use
    /// `desktop_fps`, windows and full screen use `fps`.
    pub(crate) fn frame_interval_for(&self, mode: sonolux_core::config::Mode) -> Duration {
        let fps = if mode == sonolux_core::config::Mode::Desktop { self.desktop_fps } else { self.fps };
        Duration::from_secs_f64(1.0 / f64::from(fps.max(1)))
    }

    /// Time between idle ticks (clamped to 0.1..=60 Hz).
    pub(crate) fn idle_interval(&self) -> Duration {
        let hz = if self.idle_poll_hz.is_finite() { self.idle_poll_hz.clamp(0.1, 60.0) } else { 4.0 };
        Duration::from_secs_f64(1.0 / f64::from(hz))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_parses() {
        assert_eq!("auto".parse::<BackendChoice>().unwrap(), BackendChoice::Auto);
        assert_eq!("Layer-Shell".parse::<BackendChoice>().unwrap(), BackendChoice::LayerShell);
        assert_eq!("xwayland".parse::<BackendChoice>().unwrap(), BackendChoice::X11);
        assert_eq!("wayland".parse::<BackendChoice>().unwrap(), BackendChoice::Wayland);
        assert!("dx12".parse::<BackendChoice>().is_err());
        for b in [BackendChoice::Auto, BackendChoice::LayerShell, BackendChoice::X11, BackendChoice::Wayland]
        {
            assert_eq!(b.to_string().parse::<BackendChoice>().unwrap(), b);
        }
    }

    #[test]
    fn intervals() {
        let o = PlatformOptions { fps: 50, idle_poll_hz: 0.0, ..PlatformOptions::default() };
        assert_eq!(o.frame_interval(), Duration::from_millis(20));
        assert!((o.idle_interval().as_secs_f64() - 10.0).abs() < 1e-3, "clamped to 0.1 Hz");
        let o = PlatformOptions { idle_poll_hz: f32::NAN, ..o };
        assert_eq!(o.idle_interval(), Duration::from_millis(250));
    }

    #[test]
    fn desktop_surfaces_use_their_own_rate() {
        use sonolux_core::config::Mode;
        let o = PlatformOptions { fps: 60, desktop_fps: 30, ..PlatformOptions::default() };
        assert_eq!(o.frame_interval_for(Mode::Desktop), Duration::from_secs_f64(1.0 / 30.0));
        assert_eq!(o.frame_interval_for(Mode::Fullscreen), Duration::from_secs_f64(1.0 / 60.0));
        assert_eq!(o.frame_interval_for(Mode::Window), Duration::from_secs_f64(1.0 / 60.0));
        let r = RenderConfig::default();
        assert_eq!((r.fps, r.desktop_fps), (60, 30));
        assert_eq!(PlatformOptions::from_render_config(&r).desktop_fps, 30);
    }

    #[test]
    fn from_render_config() {
        let r = RenderConfig { fps: 30, vsync: false, ..RenderConfig::default() };
        let o = PlatformOptions::from_render_config(&r);
        assert_eq!((o.fps, o.vsync), (30, false));
    }
}
