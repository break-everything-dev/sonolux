//! Palette selection, cross-fades, the `Auto` cycle and accent palettes.
//!
//! The renderer shows one 256-texel gradient (`uPalette`). Changing it never
//! jumps: the old and new gradients are blended in OKLab, a perceptual colour
//! space, so mid-blend colours stay clean instead of turning grey.

use sonolux_core::palette::{Palette, Rgb};
use sonolux_core::preset::PresetLibrary;

use crate::audio_tex::PALETTE_TEXELS;

/// Which palette the renderer uses.
#[derive(Debug, Clone, PartialEq)]
pub enum PaletteSelector {
    /// The active preset's suggested palette (`[defaults] palette`).
    Preset,
    /// A palette from the library by id.
    Named(String),
    /// Cycle through the library: a new palette on a beat roughly every
    /// 45 s, blended over about 3 s.
    Auto,
    /// A gradient generated from one colour (e.g. the desktop accent):
    /// deep shade, accent, light tint, plus harmonious neighbouring hues.
    Accent(Rgb),
}

/// Accent used for `palette = "accent"` until the app supplies the real
/// desktop accent colour (a calm blue).
pub const DEFAULT_ACCENT: Rgb = Rgb([0.21, 0.52, 0.89]);

impl PaletteSelector {
    /// Parse the `render.palette` config value: `"preset"`, `"auto"`,
    /// `"accent"` (uses [`DEFAULT_ACCENT`]; the app should substitute the
    /// desktop's accent colour), a colour `"#rrggbb"` (accent palette from
    /// that colour) or a palette id.
    pub fn from_config_str(s: &str) -> Self {
        match s.trim() {
            "" | "preset" => Self::Preset,
            "auto" => Self::Auto,
            "accent" => Self::Accent(DEFAULT_ACCENT),
            other => match Rgb::from_hex(other).filter(|_| other.starts_with('#')) {
                Some(rgb) => Self::Accent(rgb),
                None => Self::Named(other.to_owned()),
            },
        }
    }
}

/// Seconds between `Auto` palette changes (then waits for a beat).
const AUTO_INTERVAL: f32 = 45.0;
/// Give up waiting for a beat after this many extra seconds.
const AUTO_BEAT_GRACE: f32 = 8.0;
/// Blend length of `Auto` palette changes.
const AUTO_BLEND: f32 = 3.0;

type Lab = [f32; 3];

/// Palette currently shown plus an optional blend towards a new one.
#[derive(Debug)]
pub(crate) struct PaletteState {
    selector: PaletteSelector,
    /// Preset default palette id of the active preset.
    preset_palette: Option<String>,
    /// Displayed gradient (what is in the texture).
    shown: [[u8; 4]; PALETTE_TEXELS],
    from: Box<[Lab; PALETTE_TEXELS]>,
    to: Box<[Lab; PALETTE_TEXELS]>,
    blend: f32,
    blend_secs: f32,
    dirty: bool,
    /// Palette id currently targeted (for `Auto` to avoid repeats).
    target_id: Option<String>,
    auto_timer: f32,
    last_beat_count: Option<u32>,
    rng: u64,
}

impl PaletteState {
    pub fn new(selector: PaletteSelector, seed: u64) -> Self {
        let lut = fallback_palette().lut(PALETTE_TEXELS);
        let mut shown = [[0u8; 4]; PALETTE_TEXELS];
        shown.copy_from_slice(&lut);
        let lab = Box::new(lut_to_lab(&shown));
        Self {
            selector,
            preset_palette: None,
            shown,
            from: lab.clone(),
            to: lab,
            blend: 1.0,
            blend_secs: 0.0,
            dirty: true,
            target_id: None,
            auto_timer: 0.0,
            last_beat_count: None,
            rng: seed | 1,
        }
    }

    pub fn selector(&self) -> &PaletteSelector {
        &self.selector
    }

    /// Change the selector and blend to the result over `secs`.
    pub fn set_selector(&mut self, selector: PaletteSelector, library: &PresetLibrary, secs: f32) {
        self.selector = selector;
        self.auto_timer = 0.0;
        self.retarget(library, secs, true);
    }

    /// The active preset changed; follow it when the selector is `Preset`.
    pub fn set_preset_palette(&mut self, id: Option<&str>, library: &PresetLibrary, secs: f32) {
        self.preset_palette = id.map(str::to_owned);
        if self.selector == PaletteSelector::Preset {
            self.retarget(library, secs, false);
        }
    }

    /// Advance blends and the `Auto` cycle.
    pub fn update(&mut self, dt: f32, beat_count: u32, library: &PresetLibrary) {
        let beat = self.last_beat_count.is_some_and(|c| c != beat_count);
        self.last_beat_count = Some(beat_count);
        if self.selector == PaletteSelector::Auto {
            self.auto_timer += dt;
            let due = self.auto_timer >= AUTO_INTERVAL;
            if due && (beat || self.auto_timer >= AUTO_INTERVAL + AUTO_BEAT_GRACE) {
                self.auto_timer = 0.0;
                self.retarget(library, AUTO_BLEND, true);
            }
        }
        if self.blend < 1.0 {
            self.blend =
                if self.blend_secs > 0.0 { (self.blend + dt / self.blend_secs).min(1.0) } else { 1.0 };
            let t = smoothstep(self.blend);
            for (i, texel) in self.shown.iter_mut().enumerate() {
                let (a, b) = (self.from[i], self.to[i]);
                let lab = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
                let [r, g, bl] = oklab_to_srgb(lab).to_srgb8();
                *texel = [r, g, bl, 255];
            }
            self.dirty = true;
        }
    }

    /// The gradient to upload, if it changed since the last call.
    pub fn take_upload(&mut self) -> Option<&[[u8; 4]; PALETTE_TEXELS]> {
        if std::mem::take(&mut self.dirty) {
            Some(&self.shown)
        } else {
            None
        }
    }

    /// True while a palette blend is in progress.
    #[cfg(test)]
    pub fn is_blending(&self) -> bool {
        self.blend < 1.0
    }

    fn retarget(&mut self, library: &PresetLibrary, secs: f32, new_auto_pick: bool) {
        let (id, palette) = match &self.selector {
            PaletteSelector::Preset => self.preset_choice(library),
            PaletteSelector::Named(id) => match library.palette(id) {
                Some(p) => (Some(id.clone()), p.clone()),
                None => {
                    tracing::warn!("unknown palette {id:?}; using the preset's palette");
                    self.preset_choice(library)
                }
            },
            PaletteSelector::Auto => {
                if new_auto_pick || self.target_id.is_none() {
                    self.random_library_palette(library)
                } else {
                    return;
                }
            }
            PaletteSelector::Accent(rgb) => (None, accent_palette(*rgb)),
        };
        if id.is_some() && id == self.target_id && self.blend >= 1.0 {
            return;
        }
        self.target_id = id;
        let mut lut = [[0u8; 4]; PALETTE_TEXELS];
        lut.copy_from_slice(&palette.lut(PALETTE_TEXELS));
        *self.from = lut_to_lab(&self.shown);
        *self.to = lut_to_lab(&lut);
        self.blend_secs = secs.max(0.0);
        self.blend = 0.0;
        if self.blend_secs == 0.0 {
            self.shown = lut;
            self.blend = 1.0;
            self.dirty = true;
        }
    }

    fn preset_choice(&self, library: &PresetLibrary) -> (Option<String>, Palette) {
        match self.preset_palette.as_deref().and_then(|id| library.palette(id).map(|p| (id, p))) {
            Some((id, p)) => (Some(id.to_owned()), p.clone()),
            None => (Some("<fallback>".into()), fallback_palette()),
        }
    }

    fn random_library_palette(&mut self, library: &PresetLibrary) -> (Option<String>, Palette) {
        let candidates: Vec<&Palette> =
            library.palettes().filter(|p| Some(&p.id) != self.target_id.as_ref()).collect();
        if candidates.is_empty() {
            return self.preset_choice(library);
        }
        self.rng = splitmix(self.rng);
        let pick = candidates[(self.rng % candidates.len() as u64) as usize];
        (Some(pick.id.clone()), pick.clone())
    }
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// SplitMix64 step: a tiny, good-quality PRNG for non-cryptographic choices.
pub(crate) fn splitmix(state: u64) -> u64 {
    let mut z = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Palette used when the library has none (or the requested one is missing).
pub(crate) fn fallback_palette() -> Palette {
    let hex = ["#06061a", "#1b2a6b", "#2f7fd6", "#3fd8c6", "#b6ffd2", "#fff4e0"];
    let colors: Vec<Rgb> = hex.iter().filter_map(|h| Rgb::from_hex(h)).collect();
    Palette::even("fallback", "Fallback", &colors)
}

fn lut_to_lab(lut: &[[u8; 4]; PALETTE_TEXELS]) -> [Lab; PALETTE_TEXELS] {
    let mut out = [[0.0; 3]; PALETTE_TEXELS];
    for (o, t) in out.iter_mut().zip(lut) {
        *o = srgb_to_oklab(Rgb([t[0], t[1], t[2]].map(|c| f32::from(c) / 255.0)));
    }
    out
}

// --- OKLab / OKLCh -----------------------------------------------------------
// Standard OKLab transform (Björn Ottosson's published matrices).

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn srgb_to_oklab(c: Rgb) -> Lab {
    let [r, g, b] = c.0.map(srgb_to_linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLab to linear sRGB (may be out of gamut).
fn oklab_to_linear(lab: Lab) -> [f32; 3] {
    let l = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

fn oklab_to_srgb(lab: Lab) -> Rgb {
    Rgb(oklab_to_linear(lab).map(|c| linear_to_srgb(c.clamp(0.0, 1.0))))
}

/// OKLCh (lightness, chroma, hue in radians) to sRGB, reducing chroma until
/// the colour fits the sRGB gamut so hues stay true instead of clipping.
fn oklch_to_srgb_gamut(l: f32, c: f32, h: f32) -> Rgb {
    let lab = |c: f32| [l, c * h.cos(), c * h.sin()];
    let in_gamut = |c: f32| oklab_to_linear(lab(c)).iter().all(|v| (-1e-4..=1.0001).contains(v));
    if in_gamut(c) {
        return oklab_to_srgb(lab(c));
    }
    let (mut lo, mut hi) = (0.0, c);
    for _ in 0..20 {
        let mid = 0.5 * (lo + hi);
        if in_gamut(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    oklab_to_srgb(lab(lo))
}

/// Generate a gradient around one accent colour: a deep, slightly cooler
/// shade, a darker companion, the accent itself, a warmer analogous
/// companion and a light tint. Hue offsets stay within ±50° so the result
/// reads as one family.
pub(crate) fn accent_palette(accent: Rgb) -> Palette {
    let [l, a, b] = srgb_to_oklab(accent);
    let chroma = (a * a + b * b).sqrt();
    let hue = b.atan2(a);
    // Greys get a gentle tint of their own hue instead of a garish one.
    let c = if chroma < 0.03 { 0.03 } else { chroma.clamp(0.06, 0.3) };
    let deg = |d: f32| d.to_radians();
    let mid_l = l.clamp(0.55, 0.78);
    let stops = [
        (0.0, oklch_to_srgb_gamut(0.14, c * 0.45, hue - deg(28.0))),
        (0.28, oklch_to_srgb_gamut(0.34, c * 0.85, hue - deg(14.0))),
        (0.55, oklch_to_srgb_gamut(mid_l, c, hue)),
        (0.8, oklch_to_srgb_gamut((mid_l + 0.17).min(0.88), c * 0.8, hue + deg(32.0))),
        (1.0, oklch_to_srgb_gamut(0.97, c * 0.18, hue + deg(50.0))),
    ];
    Palette { id: "accent".into(), name: "Accent".into(), stops: stops.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_selectors() {
        assert_eq!(PaletteSelector::from_config_str("preset"), PaletteSelector::Preset);
        assert_eq!(PaletteSelector::from_config_str("auto"), PaletteSelector::Auto);
        assert_eq!(PaletteSelector::from_config_str("accent"), PaletteSelector::Accent(DEFAULT_ACCENT));
        assert_eq!(PaletteSelector::from_config_str("ocean"), PaletteSelector::Named("ocean".into()));
        assert!(matches!(PaletteSelector::from_config_str("#ff0000"), PaletteSelector::Accent(_)));
    }

    #[test]
    fn oklab_round_trips() {
        for hex in ["#000000", "#ffffff", "#ff0000", "#12abef", "#7a5cff"] {
            let c = Rgb::from_hex(hex).unwrap();
            assert_eq!(oklab_to_srgb(srgb_to_oklab(c)).to_hex(), hex);
        }
    }

    #[test]
    fn accent_palette_goes_dark_to_light_through_accent() {
        let accent = Rgb::from_hex("#e0457b").unwrap();
        let p = accent_palette(accent);
        let lum = |c: Rgb| srgb_to_oklab(c)[0];
        let ls: Vec<f32> = p.stops.iter().map(|s| lum(s.1)).collect();
        assert!(ls.windows(2).all(|w| w[0] < w[1]), "lightness rises: {ls:?}");
        let mid = srgb_to_oklab(p.stops[2].1);
        let acc = srgb_to_oklab(accent);
        let hue = |l: Lab| l[2].atan2(l[1]);
        assert!((hue(mid) - hue(acc)).abs() < 0.05, "accent hue kept");
        // Grey accents still produce a valid gradient.
        let grey = accent_palette(Rgb([0.5, 0.5, 0.5]));
        assert!(grey.stops.iter().all(|s| s.1 .0.iter().all(|c| c.is_finite())));
    }

    #[test]
    fn blends_reach_target_and_auto_changes_on_beat() {
        let mut lib = PresetLibrary::empty();
        for (id, hex) in [("a", "#ff0000"), ("b", "#00ff00"), ("c", "#0000ff")] {
            let c = Rgb::from_hex(hex).unwrap();
            lib.insert_palette(Palette::even(id, id, &[c, c]));
        }
        let mut s = PaletteState::new(PaletteSelector::Named("a".into()), 7);
        s.set_selector(PaletteSelector::Named("a".into()), &lib, 0.0);
        assert_eq!(s.take_upload().unwrap()[10], [255, 0, 0, 255]);
        s.set_selector(PaletteSelector::Named("b".into()), &lib, 1.0);
        s.update(0.5, 0, &lib);
        assert!(s.is_blending());
        s.update(0.6, 0, &lib);
        assert!(!s.is_blending());
        assert_eq!(s.take_upload().unwrap()[10], [0, 255, 0, 255]);

        s.set_selector(PaletteSelector::Auto, &lib, 0.0);
        let first = s.target_id.clone();
        s.update(AUTO_INTERVAL + 0.1, 0, &lib); // due, but no beat yet
        assert_eq!(s.target_id, first);
        s.update(0.016, 1, &lib); // beat
        assert_ne!(s.target_id, first);
    }
}
