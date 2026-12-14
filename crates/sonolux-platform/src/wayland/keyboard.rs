//! Minimal xkbcommon keymap handling for `wl_keyboard` (dlopened, like
//! winit), enough to turn key codes into keysyms in the active layout.

use std::ffi::c_char;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;

use xkbcommon_dl::{
    xkb_context, xkb_context_flags, xkb_keymap, xkb_keymap_compile_flags, xkb_keymap_format, xkb_state,
    XkbCommon,
};

/// A compiled keymap and its state.
pub(crate) struct Xkb {
    lib: &'static XkbCommon,
    ctx: *mut xkb_context,
    keymap: *mut xkb_keymap,
    state: *mut xkb_state,
}

impl std::fmt::Debug for Xkb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Xkb")
    }
}

impl Xkb {
    /// Compile the XKB v1 text keymap the compositor sent (`fd`, `size`
    /// bytes including the terminating NUL). `None` if libxkbcommon is
    /// missing or the keymap is invalid; callers then fall back to US codes.
    pub(crate) fn from_fd(fd: OwnedFd, size: u32) -> Option<Self> {
        let lib = xkbcommon_dl::xkbcommon_option()?;
        let mut buf = vec![0u8; size as usize];
        // pread at offset 0: since wl_keyboard v7 the fd may be shared, so the
        // file offset must not be moved.
        File::from(fd).read_exact_at(&mut buf, 0).ok()?;
        if buf.last() != Some(&0) {
            buf.push(0);
        }
        // SAFETY: plain libxkbcommon calls; every pointer is checked for NULL
        // and owned by the returned value, which releases them in Drop.
        unsafe {
            let ctx = (lib.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            if ctx.is_null() {
                return None;
            }
            let keymap = (lib.xkb_keymap_new_from_string)(
                ctx,
                buf.as_ptr().cast::<c_char>(),
                xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            );
            if keymap.is_null() {
                (lib.xkb_context_unref)(ctx);
                return None;
            }
            let state = (lib.xkb_state_new)(keymap);
            if state.is_null() {
                (lib.xkb_keymap_unref)(keymap);
                (lib.xkb_context_unref)(ctx);
                return None;
            }
            Some(Self { lib, ctx, keymap, state })
        }
    }

    /// Apply a `wl_keyboard.modifiers` event.
    pub(crate) fn update_mask(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        // SAFETY: `state` is valid for the lifetime of `self`.
        unsafe {
            (self.lib.xkb_state_update_mask)(self.state, depressed, latched, locked, 0, 0, group);
        }
    }

    /// Keysym of an evdev key code in the current state.
    pub(crate) fn keysym(&self, evdev_code: u32) -> u32 {
        // XKB key codes are evdev codes + 8.
        // SAFETY: `state` is valid for the lifetime of `self`.
        unsafe { (self.lib.xkb_state_key_get_one_sym)(self.state, evdev_code + 8) }
    }
}

impl Drop for Xkb {
    fn drop(&mut self) {
        // SAFETY: each pointer was created in `from_fd` and is released once.
        unsafe {
            (self.lib.xkb_state_unref)(self.state);
            (self.lib.xkb_keymap_unref)(self.keymap);
            (self.lib.xkb_context_unref)(self.ctx);
        }
    }
}
