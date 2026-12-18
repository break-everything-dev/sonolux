//! GL tests of stereo: presets that place light or motion by channel follow
//! a sound that plays from one speaker only. Skipped without EGL, like
//! [`crate::gl_tests`].

use sonolux_core::audio::{AudioFeatures, AudioFrame, SPECTRUM_BINS, WAVEFORM_SAMPLES};

use crate::gl_tests::{builtin, info, offline};
use crate::{OfflineRenderer, ParamValue, RgbaImage, Transition};

/// Music from one speaker only: `left` true for the left one.
fn one_sided(left: bool) -> AudioFrame {
    let loud: Vec<f32> = (0..SPECTRUM_BINS).map(|b| 0.75 - 0.35 * b as f32 / SPECTRUM_BINS as f32).collect();
    let quiet = vec![0.0; SPECTRUM_BINS];
    let (l, r) = if left { (loud.clone(), quiet) } else { (quiet, loud.clone()) };
    let mono: Vec<f32> = loud.iter().map(|v| v * 0.7).collect();
    AudioFrame {
        peaks: mono.clone(),
        spectrum: mono,
        spectrum_left: l,
        spectrum_right: r,
        waveform_left: vec![0.0; WAVEFORM_SAMPLES],
        waveform_right: vec![0.0; WAVEFORM_SAMPLES],
        features: AudioFeatures {
            bass: 0.6,
            low_mid: 0.5,
            mid: 0.45,
            high_mid: 0.4,
            treble: 0.3,
            energy: 0.55,
            energy_left: if left { 0.7 } else { 0.0 },
            energy_right: if left { 0.0 } else { 0.7 },
            balance: if left { -1.0 } else { 1.0 },
            width: 0.0,
            ..AudioFeatures::default()
        },
        sequence: 0,
    }
}

/// Render 45 frames (0.75 s) of one-sided music; the last image.
fn render(off: &mut OfflineRenderer, left: bool) -> RgbaImage {
    let mut img = RgbaImage::new(1, 1);
    for i in 0..45 {
        let mut frame = one_sided(left);
        frame.sequence = u64::from(i);
        img = off.render_frame(&frame, &info(i, true)).unwrap();
    }
    img
}

/// Mean alpha over the columns `x0..x1`, all rows.
fn alpha(img: &RgbaImage, x0: u32, x1: u32) -> f32 {
    alpha_box(img, (x0, x1), (0, img.height))
}

/// Mean alpha over the box `x.0..x.1` by `y.0..y.1`.
fn alpha_box(img: &RgbaImage, x: (u32, u32), y: (u32, u32)) -> f32 {
    let mut sum = 0u64;
    for row in y.0..y.1 {
        for col in x.0..x.1 {
            sum += u64::from(img.data[((row * img.width + col) * 4 + 3) as usize]);
        }
    }
    sum as f32 / ((x.1 - x.0) * (y.1 - y.0)) as f32
}

#[test]
fn edge_visualizations_light_the_side_the_sound_comes_from_and_keep_the_middle_clear() {
    let Some(mut off) = offline(builtin()) else { return };
    off.resize(192, 108).unwrap();
    // Edge String places its plucks by chance, so only the middle is checked.
    for (id, stereo) in
        [("edge-glow", true), ("edge-current", true), ("edge-bars", true), ("edge-string", false)]
    {
        for (left, name) in [(true, "left"), (false, "right")] {
            off.renderer().set_preset(id, Transition::Cut).unwrap();
            let img = render(&mut off, left);
            assert!(alpha_box(&img, (48, 144), (30, 78)) < 1.0, "{id}, {name}: the middle is covered");
            if stereo {
                let (l, r) = (alpha(&img, 0, 4), alpha(&img, 188, 192));
                let (near, far) = if left { (l, r) } else { (r, l) };
                assert!(near > 1.3 * far && near > 10.0, "{id}, {name}: near edge {near}, far edge {far}");
            }
        }
    }
}

#[test]
fn bars_in_stereo_show_each_speaker_on_its_half() {
    let Some(mut off) = offline(builtin()) else { return };
    off.resize(192, 108).unwrap();
    off.renderer().set_preset("bars", Transition::Cut).unwrap();
    off.renderer().set_param("stereo", ParamValue::Bool(true)).unwrap();
    for left in [true, false] {
        let img = render(&mut off, left);
        let (l, r) = (alpha(&img, 0, 90), alpha(&img, 102, 192));
        let (near, far) = if left { (l, r) } else { (r, l) };
        assert!(near > 2.0 * far, "left {left}: near half {near}, far half {far}");
    }
}
