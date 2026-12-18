//! The layer-shell namespace of desktop surfaces.
//!
//! KWin turns a layer surface's namespace into a window type (`dock`,
//! `desktop`, `on-screen-display` ...) and treats any other name as an
//! ordinary window. From Plasma 6, ordinary windows are hidden by "Show
//! Desktop" (Meta+D) until another window is activated, dimmed by Dim
//! Inactive and listed by effects such as Overview. Only two types escape all
//! of that, `dock` and `desktop`, and KWin 6 stacks both purely by the layer
//! asked for (with an exclusive zone of 0 they reserve no space). They differ
//! in one effect that matters:
//!
//! * KWin's Slide effect (on by default) draws docks above every window while
//!   it switches virtual desktops, so a `dock` on the `bottom` layer flashes
//!   over the windows sliding in (break-everything-dev/sonolux#9).
//! * A `desktop` slides with the wallpaper instead, which is what a
//!   visualizer on the desktop should do.
//!
//! So on KWin 6 surfaces under the windows (`bottom`, `background`) say
//! `desktop`, like Plasma's own desktop, and surfaces above them (`top`,
//! `overlay`) say `dock`, like its panels: a `desktop` on the `top` layer
//! would slide away with the wallpaper, while a raised dock is above the
//! windows anyway. Sonolux takes no keyboard focus, so KWin's Alt+Tab never
//! lists it, and when Show Desktop tries to focus it, nothing happens and the
//! desktop stays shown (`verify-kwin-input.sh` checks both, as well as the
//! switch).
//!
//! KWin 5.27 is different: it stacks a typed surface by its type and ignores
//! the layer, so a `dock` would neither step aside for full-screen windows nor
//! sit on the desktop. Its Show Desktop raises the desktop instead of hiding
//! windows, so the ordinary type does no harm there. KWin 6.0 is also where
//! layer-shell went from version 3 to 5, which is how the two are told apart.
//!
//! Other compositors only use the namespace for user rules (Hyprland's
//! `layerrule`, for instance), so they get the recognisable `sonolux-<name>`.
//!
//! Adapted from Horalux, where the Show Desktop part was found
//! (break-everything-dev/horalux#1).

use sonolux_core::config::Layer;

/// The lowest layer-shell version KWin 6.0 offers (KWin 5.27 offers 3).
const KWIN6_LAYER_SHELL_VERSION: u32 = 4;

/// What decides the namespace: who the compositor is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Compositor {
    /// KWin, by process name or by KDE-only globals.
    pub(crate) kwin: bool,
    /// The `zwlr_layer_shell_v1` version offered, 0 without layer-shell.
    pub(crate) layer_shell_version: u32,
}

impl Compositor {
    /// From the compositor's process name (if known) and its globals.
    pub(crate) fn detect<'a>(
        process: Option<&str>,
        globals: impl IntoIterator<Item = (&'a str, u32)>,
    ) -> Self {
        let mut kde_globals = false;
        let mut layer_shell_version = 0;
        for (interface, version) in globals {
            kde_globals |= is_kde_global(interface);
            if interface == "zwlr_layer_shell_v1" {
                layer_shell_version = version;
            }
        }
        let kwin = kde_globals || process.is_some_and(|p| p.to_ascii_lowercase().contains("kwin"));
        Self { kwin, layer_shell_version }
    }

    /// KWin 6 or later, where desktop surfaces use a typed namespace.
    pub(crate) fn is_kwin_6(self) -> bool {
        self.kwin && self.layer_shell_version >= KWIN6_LAYER_SHELL_VERSION
    }

    /// KWin 5 with layer-shell: its Show Desktop raises Plasma's desktop over
    /// the `bottom` layer until it ends (seen on KWin 5.27, as on X11).
    pub(crate) fn is_kwin_5(self) -> bool {
        self.kwin && (1..KWIN6_LAYER_SHELL_VERSION).contains(&self.layer_shell_version)
    }

    /// The namespace for instance `instance`'s layer surface on `layer`.
    pub(super) fn layer_namespace(self, instance: &str, layer: Layer) -> String {
        if !self.is_kwin_6() {
            return format!("sonolux-{instance}");
        }
        match layer {
            Layer::Background | Layer::Bottom => "desktop".to_owned(),
            Layer::Top | Layer::Overlay => "dock".to_owned(),
        }
    }
}

/// Interfaces only KWin offers, to recognise it when the compositor's
/// process name is unavailable (inside a sandbox, for instance). Not
/// `org_kde_kwin_server_decoration_manager`: wlroots offers it too (sway).
fn is_kde_global(interface: &str) -> bool {
    matches!(interface, "org_kde_plasma_shell" | "kde_output_order_v1" | "org_kde_kwin_blur_manager")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detect(process: Option<&str>, globals: &[(&str, u32)]) -> Compositor {
        Compositor::detect(process, globals.iter().copied())
    }

    const ALL: [Layer; 4] = [Layer::Background, Layer::Bottom, Layer::Top, Layer::Overlay];

    #[test]
    fn kwin_6_types_the_surface_so_show_desktop_and_dimming_leave_it_alone() {
        let ls5 = [("wl_compositor", 6), ("zwlr_layer_shell_v1", 5)];
        let ls4 = [("zwlr_layer_shell_v1", 4)];
        // Process name unknown (sandbox), but KDE-only globals present.
        let kde = [("org_kde_plasma_shell", 8), ("zwlr_layer_shell_v1", 5)];
        for c in [detect(Some("kwin_wayland"), &ls5), detect(Some("KWin_Wayland"), &ls4), detect(None, &kde)]
        {
            assert!(c.is_kwin_6());
            // Under the windows: a desktop, which slides with the wallpaper
            // instead of being raised over the windows during a desktop switch.
            assert_eq!(c.layer_namespace("main", Layer::Bottom), "desktop");
            assert_eq!(c.layer_namespace("main", Layer::Background), "desktop");
            // Above the windows: a dock, which stays put during the switch.
            assert_eq!(c.layer_namespace("main", Layer::Top), "dock");
            assert_eq!(c.layer_namespace("main", Layer::Overlay), "dock");
        }
    }

    #[test]
    fn kwin_5_keeps_the_instance_namespace_so_the_layer_still_counts() {
        let ls3 = [("org_kde_plasma_shell", 6), ("zwlr_layer_shell_v1", 3)];
        for layer in ALL {
            assert_eq!(detect(Some("kwin_wayland"), &ls3).layer_namespace("main", layer), "sonolux-main");
            assert_eq!(detect(None, &ls3).layer_namespace("left", layer), "sonolux-left");
        }
        assert!(detect(Some("kwin_wayland"), &ls3).is_kwin_5());
        // No layer-shell at all: neither.
        let none = detect(Some("kwin_wayland"), &[("wl_compositor", 6)]);
        assert!(!none.is_kwin_6() && !none.is_kwin_5());
        assert!(!detect(Some("kwin_wayland"), &[("zwlr_layer_shell_v1", 5)]).is_kwin_5());
        assert!(!detect(Some("sway"), &[("zwlr_layer_shell_v1", 3)]).is_kwin_5());
    }

    #[test]
    fn other_compositors_keep_the_instance_namespace() {
        let ls5 = [("zwlr_layer_shell_v1", 5), ("org_kde_kwin_server_decoration_manager", 1)];
        for layer in ALL {
            for c in ["sway", "Hyprland", "labwc", "cosmic-comp", "niri", "river"] {
                assert_eq!(detect(Some(c), &ls5).layer_namespace("main", layer), "sonolux-main", "{c}");
            }
            assert_eq!(detect(None, &ls5).layer_namespace("main", layer), "sonolux-main");
            let huge = [("zwlr_layer_shell_v1", u32::MAX)];
            assert_eq!(detect(None, &huge).layer_namespace("x", layer), "sonolux-x");
        }
    }

    #[test]
    fn kde_globals_are_recognised() {
        assert!(is_kde_global("org_kde_plasma_shell"));
        assert!(is_kde_global("kde_output_order_v1"));
        assert!(!is_kde_global("zwlr_layer_shell_v1"));
        // wlroots compositors offer KDE's server-side decoration protocol.
        assert!(!is_kde_global("org_kde_kwin_server_decoration_manager"));
    }
}
