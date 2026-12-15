//! On-screen display: a title and subtitle in the bottom-left corner that
//! fade in, hold and fade out (e.g. the preset name after a switch).
//!
//! Text is rasterised with `fontdue` (Inter, OFL-1.1, embedded) into a small
//! RG8 texture once per message (R = title, G = subtitle), and drawn as one
//! quad with a soft shadow so it stays readable over bright visuals.

use std::sync::OnceLock;

use glow::HasContext;

use crate::gl_util::{bind_texture_unit, create_texture, engine_program, uniform, Sampling, TexFormat};
use crate::runtime::apply_blend;
use crate::RenderError;
use sonolux_core::preset::Blend;

const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.otf");

const FADE_IN: f32 = 0.35;
const FADE_OUT: f32 = 0.8;
/// Padding around the text in the texture, room for the shadow.
const PAD: usize = 6;
/// Extra room around the text when it sits on a plate.
const PANEL_PAD: usize = 14;
/// Opacity of that plate.
const PANEL_ALPHA: f32 = 0.72;

const VS: &str = "#version 330 core
uniform vec4 uRect;   // x, y, w, h in pixels (y from the bottom)
uniform vec2 uOut;    // output size
out vec2 vUv;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    vUv = vec2(c.x, 1.0 - c.y);
    vec2 px = uRect.xy + c * uRect.zw;
    gl_Position = vec4(px / uOut * 2.0 - 1.0, 0.0, 1.0);
}
";

const FS: &str = "#version 330 core
in vec2 vUv;
out vec4 fragColor;
uniform sampler2D uText;
uniform vec2 uTexel;
uniform float uAlpha;
uniform float uPanel; // opacity of a dark rounded plate behind the text (0 = none)
void main() {
    vec2 t = texture(uText, vUv).rg;
    float cov = max(t.r * 0.95, t.g * 0.72);
    // Soft drop shadow: blurred coverage, offset down and right.
    float sh = 0.0;
    vec2 o = vec2(1.0, 1.5) * uTexel;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 s = texture(uText, vUv - o + vec2(float(x), float(y)) * uTexel * 1.5).rg;
            sh += max(s.r, s.g);
        }
    }
    sh = min(sh / 9.0 * 1.4, 1.0);
    float a = cov + sh * 0.5 * (1.0 - cov);
    if (uPanel > 0.0) {
        // Rounded plate over the whole texture so text stays readable on
        // bright scenes; the text is composited on top (premultiplied).
        vec2 size = 1.0 / uTexel;
        vec2 q = abs((vUv - 0.5) * size) - (size * 0.5 - 12.0);
        float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - 10.0;
        float plate = (1.0 - smoothstep(-1.0, 1.0, d)) * uPanel;
        a = a + plate * (1.0 - a);
    }
    fragColor = vec4(vec3(cov), a) * uAlpha;
}
";

fn font() -> Option<&'static fontdue::Font> {
    static FONT: OnceLock<Option<fontdue::Font>> = OnceLock::new();
    FONT.get_or_init(|| match fontdue::Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default()) {
        Ok(f) => Some(f),
        Err(e) => {
            tracing::warn!("OSD font failed to load: {e}");
            None
        }
    })
    .as_ref()
}

#[derive(Debug)]
struct TextTexture {
    tex: glow::Texture,
    width: u32,
    height: u32,
    /// Output height it was rasterised for (font size depends on it).
    for_height: u32,
    /// Drawn on a dark plate (multi-line help text).
    panel: bool,
}

#[derive(Debug)]
pub(crate) struct Osd {
    program: glow::Program,
    locs: [Option<glow::UniformLocation>; 6],
    title: String,
    subtitle: String,
    duration: f32,
    elapsed: f32,
    active: bool,
    texture: Option<TextTexture>,
}

impl Osd {
    pub fn new(gl: &glow::Context) -> Result<Self, RenderError> {
        let program = engine_program(gl, "osd", VS, FS)?;
        let locs = ["uRect", "uOut", "uTexel", "uAlpha", "uText", "uPanel"].map(|n| uniform(gl, program, n));
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.use_program(Some(program));
            gl.uniform_1_i32(locs[4].as_ref(), 0);
            gl.use_program(None);
        }
        Ok(Self {
            program,
            locs,
            title: String::new(),
            subtitle: String::new(),
            duration: 0.0,
            elapsed: 0.0,
            active: false,
            texture: None,
        })
    }

    /// Start showing a message (replaces any current one).
    pub fn show(&mut self, gl: &glow::Context, title: &str, subtitle: &str, duration: f32) {
        self.title = title.trim().to_owned();
        self.subtitle = subtitle.trim().to_owned();
        self.duration = duration.max(FADE_IN + FADE_OUT);
        // Keep it fully visible if a message replaces one that is showing.
        self.elapsed = if self.active { self.elapsed.min(FADE_IN) } else { 0.0 };
        self.active = !(self.title.is_empty() && self.subtitle.is_empty());
        self.delete_texture(gl);
    }

    pub fn hide(&mut self, gl: &glow::Context) {
        self.active = false;
        self.delete_texture(gl);
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Advance and draw over the currently bound output.
    pub fn draw(&mut self, gl: &glow::Context, delta: f32, out: (u32, u32), opacity: f32) {
        if !self.active {
            return;
        }
        self.elapsed += delta;
        if self.elapsed >= self.duration {
            self.hide(gl);
            return;
        }
        if self.texture.as_ref().is_none_or(|t| t.for_height != out.1) {
            self.delete_texture(gl);
            self.texture = self.rasterize(gl, out);
        }
        let Some(tex) = &self.texture else { return };
        let fade_in = (self.elapsed / FADE_IN).min(1.0);
        let fade_in = 1.0 - (1.0 - fade_in).powi(3);
        let fade_out = ((self.duration - self.elapsed) / FADE_OUT).clamp(0.0, 1.0);
        let alpha = fade_in * fade_out * fade_out * (3.0 - 2.0 * fade_out) * opacity.clamp(0.0, 1.0);
        let margin = (out.0.min(out.1) as f32 * 0.045).round().max(8.0);
        let slide = (1.0 - fade_in) * -8.0;
        let inset = if tex.panel { 0.0 } else { PAD as f32 };
        let x = margin - inset;
        let y = margin - inset + slide;
        apply_blend(gl, Blend::Premultiplied);
        bind_texture_unit(gl, 0, Some(tex.tex));
        let l = &self.locs;
        // SAFETY: crate-wide GL contract (see gl_util). The caller has bound
        // the output framebuffer, its viewport and an empty VAO.
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_4_f32(l[0].as_ref(), x, y, tex.width as f32, tex.height as f32);
            gl.uniform_2_f32(l[1].as_ref(), out.0 as f32, out.1 as f32);
            gl.uniform_2_f32(l[2].as_ref(), 1.0 / tex.width as f32, 1.0 / tex.height as f32);
            gl.uniform_1_f32(l[3].as_ref(), alpha);
            gl.uniform_1_f32(l[5].as_ref(), if tex.panel { PANEL_ALPHA } else { 0.0 });
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.use_program(None);
        }
        bind_texture_unit(gl, 0, None);
        apply_blend(gl, Blend::None);
    }

    fn rasterize(&self, gl: &glow::Context, out: (u32, u32)) -> Option<TextTexture> {
        let font = font()?;
        let h = out.1.max(1) as f32;
        // Several lines (the key help) go on a plate, in smaller type.
        let panel = self.subtitle.contains('\n');
        let title_px = (h * 0.05).clamp(14.0, 56.0);
        let sub_px = if panel { (title_px * 0.55).max(11.0) } else { (title_px * 0.62).max(11.0) };
        let max_width = (out.0 as f32 * if panel { 0.9 } else { 0.7 }).max(64.0);
        let pad = if panel { PAD + PANEL_PAD } else { PAD };
        let title = fit(font, &self.title, title_px, max_width);
        let lines: Vec<String> =
            self.subtitle.lines().map(|l| fit(font, l.trim(), sub_px, max_width)).collect();
        let title_w = text_width(font, &title, title_px);
        let sub_w = lines.iter().map(|l| text_width(font, l, sub_px)).fold(0.0, f32::max);
        let lt = font.horizontal_line_metrics(title_px)?;
        let ls = font.horizontal_line_metrics(sub_px)?;
        let title_h = if title.is_empty() { 0.0 } else { lt.ascent - lt.descent };
        let line_h = ls.ascent - ls.descent + if panel { sub_px * 0.3 } else { 0.0 };
        let sub_h = if lines.is_empty() {
            0.0
        } else {
            line_h * lines.len() as f32 - if panel { sub_px * 0.3 } else { 0.0 }
        };
        let gap = if title.is_empty() || lines.is_empty() { 0.0 } else { sub_px * 0.35 };
        let width = title_w.max(sub_w).ceil() as usize + 2 * pad;
        let height = (title_h + gap + sub_h).ceil() as usize + 2 * pad;
        let mut pixels = vec![0u8; width * height * 2];
        // Rows top-down in this buffer; the shader flips v.
        let title_base = pad as f32 + lt.ascent;
        draw_line(font, &title, title_px, title_base, pad, &mut pixels, (width, height), 0);
        for (n, line) in lines.iter().enumerate() {
            let base = pad as f32 + title_h + gap + ls.ascent + n as f32 * line_h;
            draw_line(font, line, sub_px, base, pad, &mut pixels, (width, height), 1);
        }

        let tex = create_texture(
            gl,
            width as u32,
            height as u32,
            TexFormat { internal: glow::RG8, format: glow::RG, ty: glow::UNSIGNED_BYTE },
            Sampling::LINEAR_CLAMP,
        )
        .ok()?;
        // SAFETY: crate-wide GL contract (see gl_util); `pixels` holds
        // width * height RG8 texels, rows tightly packed (alignment 1).
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                width as i32,
                height as i32,
                glow::RG,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&pixels)),
            );
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        Some(TextTexture { tex, width: width as u32, height: height as u32, for_height: out.1, panel })
    }

    fn delete_texture(&mut self, gl: &glow::Context) {
        if let Some(t) = self.texture.take() {
            // SAFETY: crate-wide GL contract (see gl_util).
            unsafe { gl.delete_texture(t.tex) };
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        self.delete_texture(gl);
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe { gl.delete_program(self.program) };
    }
}

fn text_width(font: &fontdue::Font, text: &str, px: f32) -> f32 {
    let mut w = 0.0;
    let mut prev = None;
    for ch in text.chars() {
        if let Some(p) = prev {
            w += font.horizontal_kern(p, ch, px).unwrap_or(0.0);
        }
        w += font.metrics(ch, px).advance_width;
        prev = Some(ch);
    }
    w
}

/// Truncate `text` with an ellipsis so it fits `max_width`.
fn fit(font: &fontdue::Font, text: &str, px: f32, max_width: f32) -> String {
    if text_width(font, text, px) <= max_width {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>().trim_end().to_owned() + "…";
        if text_width(font, &candidate, px) <= max_width {
            return candidate;
        }
    }
    String::new()
}

#[allow(clippy::too_many_arguments)]
fn draw_line(
    font: &fontdue::Font,
    text: &str,
    px: f32,
    baseline: f32,
    left: usize,
    pixels: &mut [u8],
    (width, height): (usize, usize),
    channel: usize,
) {
    let mut pen = left as f32;
    let mut prev = None;
    for ch in text.chars() {
        if let Some(p) = prev {
            pen += font.horizontal_kern(p, ch, px).unwrap_or(0.0);
        }
        let (m, bitmap) = font.rasterize(ch, px);
        let gx = (pen + m.xmin as f32).round() as isize;
        let gy = (baseline - m.height as f32 - m.ymin as f32).round() as isize;
        for row in 0..m.height {
            for col in 0..m.width {
                let (x, y) = (gx + col as isize, gy + row as isize);
                if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
                    continue;
                }
                let i = (y as usize * width + x as usize) * 2 + channel;
                pixels[i] = pixels[i].max(bitmap[row * m.width + col]);
            }
        }
        pen += m.advance_width;
        prev = Some(ch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_loads_and_fits_text() {
        let font = font().expect("embedded font parses");
        let long = "A very long track title that certainly does not fit in a small box";
        let fitted = fit(font, long, 20.0, 200.0);
        assert!(fitted.ends_with('…'));
        assert!(text_width(font, &fitted, 20.0) <= 200.0);
        assert_eq!(fit(font, "Short", 20.0, 200.0), "Short");
    }
}
