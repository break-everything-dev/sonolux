//! Rebuild when built-in presets change (include_dir does not track the
//! directory on stable Rust).
fn main() {
    println!("cargo:rerun-if-changed=../../presets");
}
