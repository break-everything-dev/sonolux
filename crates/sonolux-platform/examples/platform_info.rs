//! Print what the platform layer detects: session, compositor, protocols,
//! X11 window manager, backend choice and outputs.
//!
//! ```text
//! cargo run -p sonolux-platform --example platform_info
//! ```

fn main() {
    let env = sonolux_platform::detect_environment();
    println!("{env}");
    match sonolux_platform::list_outputs() {
        Ok(outputs) => {
            for o in outputs {
                println!(
                    "output: {} \"{}\" {}x{}+{}+{} scale {:.3} {:.2} Hz{}",
                    o.name,
                    o.description,
                    o.width,
                    o.height,
                    o.x,
                    o.y,
                    o.scale,
                    f64::from(o.refresh_mhz) / 1000.0,
                    if o.primary { " primary" } else { "" }
                );
            }
        }
        Err(e) => println!("outputs: error: {e}"),
    }
}
