//! Test client for click-through checks on X11: a plain managed window that
//! prints `CLICK x y button` (root coordinates) for every button press.
//!
//! ```text
//! cargo run -p sonolux-platform --example x11_click_logger -- 100 100 800 500 336699
//! ```
//! Arguments: x y width height colour (hex RGB) [`desktop`]. With `desktop`
//! the window gets `_NET_WM_WINDOW_TYPE_DESKTOP`, like a file manager's
//! desktop-icons window. Prints `MAPPED id=0x...` once.

use std::io::Write;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, CreateWindowAux, EventMask, PropMode, WindowClass};
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let num = |i: usize, d: i32| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    let (x, y, w, h) = (num(0, 100), num(1, 100), num(2, 800) as u16, num(3, 500) as u16);
    let color = args.get(4).and_then(|c| u32::from_str_radix(c, 16).ok()).unwrap_or(0x33_66_99);

    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let win = conn.generate_id()?;
    let aux = CreateWindowAux::new()
        .background_pixel(color)
        .event_mask(EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY | EventMask::EXPOSURE);
    conn.create_window(0, win, root, x as i16, y as i16, w, h, 0, WindowClass::INPUT_OUTPUT, 0, &aux)?;
    let desktop = args.get(5).is_some_and(|a| a == "desktop");
    let name: &[u8] = if desktop { b"click-logger-desktop" } else { b"click-logger" };
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, name)?;
    conn.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        b"click-logger\0click-logger\0",
    )?;
    if desktop {
        let atom = |n: &[u8]| conn.intern_atom(false, n).map(|c| c.reply().map(|r| r.atom));
        let wtype = atom(b"_NET_WM_WINDOW_TYPE")??;
        let desktop = atom(b"_NET_WM_WINDOW_TYPE_DESKTOP")??;
        conn.change_property32(PropMode::REPLACE, win, wtype, AtomEnum::ATOM, &[desktop])?;
    }
    // Ask the WM to honour our position.
    let hints = x11rb::properties::WmSizeHints {
        position: Some((x11rb::properties::WmSizeHintsSpecification::UserSpecified, x, y)),
        size: Some((x11rb::properties::WmSizeHintsSpecification::UserSpecified, i32::from(w), i32::from(h))),
        ..Default::default()
    };
    hints.set_normal_hints(&conn, win)?;
    conn.map_window(win)?;
    conn.flush()?;
    let mut out = std::io::stdout();
    loop {
        match conn.wait_for_event()? {
            Event::MapNotify(e) if e.window == win => {
                writeln!(out, "MAPPED id={win:#x}")?;
                out.flush()?;
            }
            Event::ButtonPress(e) => {
                writeln!(out, "CLICK {} {} {}", e.root_x, e.root_y, e.detail)?;
                out.flush()?;
            }
            _ => {}
        }
    }
}
