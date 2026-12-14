//! Colour palettes.
//!
//! Palettes are gradients defined by colour stops in `_palettes.toml`:
//!
//! ```toml
//! [[palette]]
//! id = "aurora"
//! name = "Aurora"
//! colors = ["#001018", "#00a39a", "#4dffb8", "#b8f7ff", "#ff66c4"]
//! # optional explicit positions (0..1, ascending); default: evenly spaced
//! positions = [0.0, 0.3, 0.55, 0.8, 1.0]
//! ```
//!
//! Sampling interpolates in OKLab, a perceptually uniform space, so gradients
//! stay vivid instead of turning muddy between hues. The renderer uploads
//! [`Palette::lut`] as a 256x1 texture (`uPalette`).

use serde::{Deserialize, Serialize};

/// An sRGB colour with components in 0..1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rgb(pub [f32; 3]);

impl Rgb {
    /// Parse `#rrggbb` or `rrggbb`.
    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('#');
        if s.len() != 6 || !s.is_ascii() {
            return None;
        }
        let c = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok().map(|v| f32::from(v) / 255.0);
        Some(Self([c(0)?, c(2)?, c(4)?]))
    }

    /// Format as `#rrggbb`.
    pub fn to_hex(self) -> String {
        let [r, g, b] = self.to_srgb8();
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// Quantise to 8-bit sRGB.
    pub fn to_srgb8(self) -> [u8; 3] {
        self.0.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
    }

    fn to_oklab(self) -> [f32; 3] {
        let lin = self.0.map(srgb_to_linear);
        let l = 0.412_221_46 * lin[0] + 0.536_332_55 * lin[1] + 0.051_445_995 * lin[2];
        let m = 0.211_903_5 * lin[0] + 0.680_699_5 * lin[1] + 0.107_396_96 * lin[2];
        let s = 0.088_302_46 * lin[0] + 0.281_718_85 * lin[1] + 0.629_978_7 * lin[2];
        let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
        [
            0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        ]
    }

    fn from_oklab(lab: [f32; 3]) -> Self {
        let l = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
        let m = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
        let s = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
        let (l, m, s) = (l * l * l, m * m * m, s * s * s);
        let lin = [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ];
        Self(lin.map(|c| linear_to_srgb(c.clamp(0.0, 1.0))))
    }
}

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

/// A gradient palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Palette {
    /// Identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Stops as (position 0..1, colour), sorted by position.
    pub stops: Vec<(f32, Rgb)>,
}

impl Palette {
    /// Build a palette from evenly spaced colours.
    pub fn even(id: impl Into<String>, name: impl Into<String>, colors: &[Rgb]) -> Self {
        let n = colors.len().max(2) - 1;
        Self {
            id: id.into(),
            name: name.into(),
            stops: colors.iter().enumerate().map(|(i, c)| (i as f32 / n as f32, *c)).collect(),
        }
    }

    /// Colour at `t` (clamped to 0..1), interpolated in OKLab.
    pub fn sample(&self, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        match self.stops.as_slice() {
            [] => Rgb([0.0; 3]),
            [only] => only.1,
            stops => {
                let i = stops.iter().position(|(p, _)| *p >= t).unwrap_or(stops.len() - 1);
                if i == 0 {
                    return stops[0].1;
                }
                let (p0, c0) = stops[i - 1];
                let (p1, c1) = stops[i];
                let f = if p1 > p0 { (t - p0) / (p1 - p0) } else { 0.0 };
                let (a, b) = (c0.to_oklab(), c1.to_oklab());
                Rgb::from_oklab([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * f))
            }
        }
    }

    /// `n` RGBA8 texels sampled evenly across the palette (alpha 255).
    pub fn lut(&self, n: usize) -> Vec<[u8; 4]> {
        let denom = n.saturating_sub(1).max(1) as f32;
        (0..n)
            .map(|i| {
                let [r, g, b] = self.sample(i as f32 / denom).to_srgb8();
                [r, g, b, 255]
            })
            .collect()
    }
}

/// A palette selector as written in `render.palette`, `sonolux palette`,
/// `--palette` and the IPC `set_palette` request. This is the single parser
/// for those strings; on the wire and in the config it stays a plain string
/// (see [`PaletteChoice::to_string`]).
///
/// * `"preset"` (or empty): each visualization's own palette;
/// * `"auto"`: slowly cycle through the library;
/// * `"accent"`: the desktop accent colour;
/// * `"#rrggbb"`: a palette generated from that colour;
/// * anything else: a palette id from the library.
#[derive(Debug, Clone, PartialEq)]
pub enum PaletteChoice {
    /// The visualization's suggested palette.
    Preset,
    /// Cycle through all palettes.
    Auto,
    /// The desktop accent colour.
    Accent,
    /// A palette generated from one colour.
    Color(Rgb),
    /// A palette from the library, by id.
    Named(String),
}

impl PaletteChoice {
    /// Check that a [`PaletteChoice::Named`] palette exists, with a helpful message.
    pub fn check(&self, library: &crate::preset::PresetLibrary) -> Result<(), String> {
        match self {
            Self::Named(id) if library.palette(id).is_none() => Err(format!(
                "unknown palette {id:?}; use preset, auto, accent, a colour like \"#ff8800\" \
                 or an id from `sonolux list palettes`"
            )),
            _ => Ok(()),
        }
    }
}

impl std::str::FromStr for PaletteChoice {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        Ok(match s {
            "" | "preset" => Self::Preset,
            "auto" => Self::Auto,
            "accent" => Self::Accent,
            hex if hex.starts_with('#') => Self::Color(
                Rgb::from_hex(hex)
                    .ok_or_else(|| format!("{hex:?} is not a colour; write it as \"#rrggbb\""))?,
            ),
            id if id.len() <= 64
                && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) =>
            {
                Self::Named(id.to_owned())
            }
            other => {
                let shown: String =
                    other.chars().map(|c| if c.is_control() { '\u{fffd}' } else { c }).collect();
                return Err(format!(
                    "{shown:?} is not a palette; use preset, auto, accent, a colour like \"#ff8800\" \
                     or a palette id"
                ));
            }
        })
    }
}

impl std::fmt::Display for PaletteChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Preset => f.write_str("preset"),
            Self::Auto => f.write_str("auto"),
            Self::Accent => f.write_str("accent"),
            Self::Color(rgb) => f.write_str(&rgb.to_hex()),
            Self::Named(id) => f.write_str(id),
        }
    }
}

/// Parser for `_palettes.toml`.
#[derive(Debug, Deserialize)]
pub struct PaletteFile {
    #[serde(default, rename = "palette")]
    palettes: Vec<RawPalette>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPalette {
    id: String,
    name: String,
    colors: Vec<String>,
    #[serde(default)]
    positions: Option<Vec<f32>>,
}

impl PaletteFile {
    /// Parse and validate palette definitions.
    pub fn parse(text: &str) -> Result<Vec<Palette>, String> {
        let file: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        file.palettes
            .into_iter()
            .map(|raw| {
                if raw.colors.len() < 2 {
                    return Err(format!("palette {:?}: needs at least two colours", raw.id));
                }
                let colors = raw
                    .colors
                    .iter()
                    .map(|c| {
                        Rgb::from_hex(c).ok_or_else(|| format!("palette {:?}: bad colour {c:?}", raw.id))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let mut palette = Palette::even(raw.id.clone(), raw.name, &colors);
                if let Some(pos) = raw.positions {
                    let ascending = pos.windows(2).all(|w| w[0] <= w[1]);
                    if pos.len() != colors.len() || !ascending || pos.iter().any(|p| !(0.0..=1.0).contains(p))
                    {
                        return Err(format!(
                            "palette {:?}: positions must be ascending 0..1, one per colour",
                            raw.id
                        ));
                    }
                    palette.stops = pos.into_iter().zip(colors).collect();
                }
                Ok(palette)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let c = Rgb::from_hex("#ff8800").unwrap();
        assert_eq!(c.to_hex(), "#ff8800");
        assert!(Rgb::from_hex("#ff88").is_none());
        assert!(Rgb::from_hex("zzzzzz").is_none());
    }

    #[test]
    fn oklab_round_trip() {
        for hex in ["#000000", "#ffffff", "#ff0000", "#00ff00", "#0000ff", "#12abef"] {
            let c = Rgb::from_hex(hex).unwrap();
            assert_eq!(Rgb::from_oklab(c.to_oklab()).to_hex(), hex);
        }
    }

    #[test]
    fn sampling_hits_endpoints() {
        let p =
            Palette::even("t", "T", &[Rgb::from_hex("#000000").unwrap(), Rgb::from_hex("#ffffff").unwrap()]);
        assert_eq!(p.sample(0.0).to_hex(), "#000000");
        assert_eq!(p.sample(1.0).to_hex(), "#ffffff");
        assert_eq!(p.lut(256).len(), 256);
    }

    #[test]
    fn palette_choices_parse_and_print() {
        use std::str::FromStr;
        let cases = [
            ("preset", PaletteChoice::Preset),
            ("", PaletteChoice::Preset),
            ("auto", PaletteChoice::Auto),
            (" accent ", PaletteChoice::Accent),
            ("#ff8800", PaletteChoice::Color(Rgb::from_hex("#ff8800").unwrap())),
            ("ocean", PaletteChoice::Named("ocean".into())),
        ];
        for (text, want) in cases {
            assert_eq!(PaletteChoice::from_str(text).unwrap(), want, "{text:?}");
        }
        assert_eq!(PaletteChoice::from_str("#FF8800").unwrap().to_string(), "#ff8800");
        assert_eq!(PaletteChoice::Named("ocean".into()).to_string(), "ocean");
        assert!(PaletteChoice::from_str("#12").is_err());
        assert!(PaletteChoice::from_str("two words").is_err());
        assert!(!PaletteChoice::from_str("\u{1b}[31m").unwrap_err().contains('\u{1b}'));

        let mut lib = crate::preset::PresetLibrary::empty();
        lib.insert_palette(Palette::even("ocean", "Ocean", &[Rgb([0.0; 3]), Rgb([1.0; 3])]));
        assert!(PaletteChoice::Named("ocean".into()).check(&lib).is_ok());
        assert!(PaletteChoice::Named("nope".into()).check(&lib).is_err());
        assert!(PaletteChoice::Color(Rgb([0.5; 3])).check(&lib).is_ok());
    }

    #[test]
    fn parses_file() {
        let pals = PaletteFile::parse(
            r##"
            [[palette]]
            id = "a"
            name = "A"
            colors = ["#000000", "#ff0000", "#ffffff"]
            positions = [0.0, 0.2, 1.0]
            "##,
        )
        .unwrap();
        assert_eq!(pals[0].stops[1].0, 0.2);
        assert!(PaletteFile::parse("[[palette]]\nid='x'\nname='X'\ncolors=['#000000']").is_err());
    }
}
