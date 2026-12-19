//! Post-processing on a real OpenGL context (Mesa's llvmpipe in CI): the
//! cheaper bloom used when drawing on the CPU must look like the GPU's.

use std::collections::BTreeMap;

use sonolux_core::audio::AudioFrame;
use sonolux_core::preset::{Preset, PresetLibrary, PresetOrigin};

use crate::gl_tests::{info, offline, save_debug};
use crate::{OfflineRenderer, RgbaImage, Transition};

/// A bright dot in the middle of a black, opaque scene, with full bloom.
const DOT: &str = r#"
    id = "dot"
    name = "Dot"
    description = "One bright dot"
    [defaults]
    bloom = 1.0
    [[pass]]
    name = "dot"
    fragment = "dot.frag"
"#;

fn dot_library() -> PresetLibrary {
    let frag = "void main() {\n\
        vec2 p = (vUv - 0.5) * vec2(uAspect, 1.0);\n\
        fragColor = vec4(vec3(length(p) < 0.012 ? 6.0 : 0.0), 1.0);\n\
    }\n";
    let files = BTreeMap::from([("dot.frag".to_owned(), frag.to_owned())]);
    let mut lib = PresetLibrary::empty();
    lib.insert(Preset::from_parts("dot", DOT, files, PresetOrigin::Builtin).unwrap());
    lib
}

fn dot(off: &mut OfflineRenderer, software: bool) -> RgbaImage {
    off.renderer().set_software(software);
    off.renderer().set_preset("dot", Transition::Cut).unwrap();
    off.render_frame(&AudioFrame::default(), &info(0, false)).unwrap()
}

/// Red channel along the row through the dot, from its centre to the right.
fn profile(img: &RgbaImage) -> Vec<f32> {
    let (w, h) = (img.width as usize, img.height as usize);
    let row = h / 2;
    (w / 2..w).map(|x| f32::from(img.data[(row * w + x) * 4])).collect()
}

/// Glow outside the dot: total, and how far it reaches (last pixel above 8).
fn glow(img: &RgbaImage) -> (f32, usize) {
    let p = profile(img);
    // The dot's radius is 0.012 of the height.
    let start = (img.height as f32 * 0.012).ceil() as usize + 2;
    let total = p[start..].iter().sum();
    let reach = p.iter().rposition(|&v| v > 8.0).unwrap_or(0);
    (total, reach)
}

#[test]
fn software_bloom_matches_the_gpu_bloom() {
    let Some(mut off) = offline(dot_library()) else { return };
    off.resize(1920, 1080).unwrap();
    let full = dot(&mut off, false);
    let light = dot(&mut off, true);
    save_debug(&full, "bloom-gpu");
    save_debug(&light, "bloom-software");
    let (full_total, full_reach) = glow(&full);
    let (light_total, light_reach) = glow(&light);
    assert!(full_total > 0.0 && full_reach > 20, "no glow: {full_total} {full_reach}");
    let ratio = light_total / full_total;
    assert!((0.75..1.33).contains(&ratio), "glow energy {light_total} vs {full_total}");
    let reach = light_reach as f32 / full_reach as f32;
    assert!((0.75..1.33).contains(&reach), "glow reach {light_reach} vs {full_reach} px");
    // Back to the full pyramid.
    let again = dot(&mut off, false);
    assert_eq!(glow(&again).1, full_reach);
}

#[test]
fn bloom_reaches_as_far_on_tall_screens() {
    // A 2160-line screen starts the pyramid at 540 lines, like 1080p: the
    // glow covers the same share of the picture.
    let Some(mut off) = offline(dot_library()) else { return };
    off.resize(1920, 1080).unwrap();
    let (_, reach_1080) = glow(&dot(&mut off, false));
    off.resize(3840, 2160).unwrap();
    let (_, reach_2160) = glow(&dot(&mut off, false));
    let share = (reach_2160 as f32 / 2160.0) / (reach_1080 as f32 / 1080.0);
    assert!((0.75..1.33).contains(&share), "reach {reach_2160} px of 2160 vs {reach_1080} px of 1080");
}

#[test]
fn composite_reads_the_scene_exactly_at_full_size() {
    // render_scale 1 composites with texelFetch: a one-pixel checkerboard
    // must come out unblurred.
    const CHECKER: &str = r#"
        id = "checker"
        name = "Checker"
        description = "One-pixel checkerboard"
        [[pass]]
        name = "checker"
        fragment = "checker.frag"
    "#;
    let frag = "void main() {\n\
        ivec2 p = ivec2(gl_FragCoord.xy);\n\
        fragColor = vec4(vec3(float((p.x + p.y) & 1) * 0.5), 1.0);\n\
    }\n";
    let files = BTreeMap::from([("checker.frag".to_owned(), frag.to_owned())]);
    let mut lib = PresetLibrary::empty();
    lib.insert(Preset::from_parts("checker", CHECKER, files, PresetOrigin::Builtin).unwrap());
    let Some(mut off) = offline(lib) else { return };
    off.resize(64, 32).unwrap();
    off.renderer().set_preset("checker", Transition::Cut).unwrap();
    let img = off.render_frame(&AudioFrame::default(), &info(0, false)).unwrap();
    let (mut dark, mut light) = (0, 0);
    for px in img.data.as_chunks::<4>().0 {
        // The dither moves values by at most a step or two.
        match px[0] {
            0..=3 => dark += 1,
            100..=200 => light += 1,
            v => panic!("blurred pixel {v}"),
        }
    }
    assert_eq!(dark, 64 * 32 / 2);
    assert_eq!(light, 64 * 32 / 2);
}
