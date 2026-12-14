//! Audio and palette textures shared by all passes.
//!
//! | Sampler     | Size      | Format  | Contents                                  |
//! |-------------|-----------|---------|-------------------------------------------|
//! | `uSpectrum` | 512 x 1   | RGBA32F | mono, left, right, peak                   |
//! | `uWaveform` | 1024 x 1  | RGBA32F | left, right, high-passed left and right   |
//! | `uHistory`  | 512 x 256 | R16F    | mono spectrum ring buffer (`uHistoryHead`) |
//! | `uPalette`  | 256 x 1   | RGBA8   | palette gradient                          |
//!
//! Staging buffers are allocated once, so uploads do not allocate.

use glow::HasContext;
use sonolux_core::audio::{AudioFrame, HISTORY_ROWS, SPECTRUM_BINS, WAVEFORM_SAMPLES};

use crate::gl_util::{bind_texture_unit, create_texture, Sampling, TexFormat};
use crate::shader::{UNIT_HISTORY, UNIT_PALETTE, UNIT_SPECTRUM, UNIT_WAVEFORM};
use crate::RenderError;

/// Rows pushed into the history per second, independent of the frame rate,
/// so `history(x, 1.0)` is always about 4.3 s ago.
const HISTORY_RATE_HZ: f64 = 60.0;

/// Number of texels in the palette lookup texture.
pub(crate) const PALETTE_TEXELS: usize = 256;

/// Half-width of each of the two box blurs whose result the waveform's
/// high-passed channels subtract. Together they make a triangular low-pass
/// (sigma about 25 samples), so the high-pass keeps roughly what lies
/// above 250 Hz at 48 kHz: bass no longer pushes the trace off-centre.
const HIGH_PASS_RADIUS: usize = 30;

/// Scratch space for the waveform high-pass (allocated once).
#[derive(Debug)]
struct HighPass {
    prefix: Vec<f64>,
    a: Vec<f32>,
    b: Vec<f32>,
}

impl HighPass {
    fn new(n: usize) -> Self {
        Self { prefix: vec![0.0; n + 1], a: vec![0.0; n], b: vec![0.0; n] }
    }

    /// `src` minus its triangular local mean, through `out(i, value)`.
    fn run(&mut self, src: &[f32], mut out: impl FnMut(usize, f32)) {
        let n = src.len().min(self.a.len());
        box_mean(&src[..n], &mut self.a[..n], &mut self.prefix);
        box_mean(&self.a[..n], &mut self.b[..n], &mut self.prefix);
        for (i, (&x, &m)) in src.iter().zip(&self.b[..n]).enumerate() {
            out(i, x - m);
        }
    }
}

/// Centred moving average of half-width [`HIGH_PASS_RADIUS`] (shorter at
/// the ends), via prefix sums: O(n), no allocation.
fn box_mean(src: &[f32], dst: &mut [f32], prefix: &mut [f64]) {
    let n = src.len();
    prefix[0] = 0.0;
    for (i, &x) in src.iter().enumerate() {
        prefix[i + 1] = prefix[i] + f64::from(x);
    }
    for (i, d) in dst.iter_mut().enumerate().take(n) {
        let lo = i.saturating_sub(HIGH_PASS_RADIUS);
        let hi = (i + HIGH_PASS_RADIUS + 1).min(n);
        *d = ((prefix[hi] - prefix[lo]) / (hi - lo) as f64) as f32;
    }
}

#[derive(Debug)]
pub(crate) struct AudioTextures {
    spectrum: glow::Texture,
    waveform: glow::Texture,
    history: glow::Texture,
    palette: glow::Texture,
    spectrum_staging: Vec<f32>,
    waveform_staging: Vec<f32>,
    high_pass: HighPass,
    /// Row index of the newest history row.
    history_head: usize,
    /// Fractional rows owed to the history (time-based advance).
    history_accum: f64,
}

impl AudioTextures {
    pub fn new(gl: &glow::Context) -> Result<Self, RenderError> {
        let linear = Sampling::LINEAR_CLAMP;
        let spectrum = create_texture(gl, SPECTRUM_BINS as u32, 1, TexFormat::RGBA32F, linear)?;
        let waveform = create_texture(gl, WAVEFORM_SAMPLES as u32, 1, TexFormat::RGBA32F, linear)?;
        // Repeat vertically so linear filtering wraps around the ring buffer.
        let history = create_texture(
            gl,
            SPECTRUM_BINS as u32,
            HISTORY_ROWS as u32,
            TexFormat::R16F,
            Sampling { filter: glow::LINEAR, wrap_s: glow::CLAMP_TO_EDGE, wrap_t: glow::REPEAT },
        )?;
        let palette = create_texture(gl, PALETTE_TEXELS as u32, 1, TexFormat::RGBA8, linear)?;
        let mut this = Self {
            spectrum,
            waveform,
            history,
            palette,
            spectrum_staging: vec![0.0; SPECTRUM_BINS * 4],
            waveform_staging: vec![0.0; WAVEFORM_SAMPLES * 4],
            high_pass: HighPass::new(WAVEFORM_SAMPLES),
            history_head: 0,
            history_accum: 0.0,
        };
        this.clear_history(gl);
        this.upload_spectrum(gl);
        this.upload_waveform(gl);
        Ok(this)
    }

    /// Upload the frame's spectrum and waveform, and advance the history by
    /// `delta` seconds' worth of rows.
    pub fn upload(&mut self, gl: &glow::Context, frame: &AudioFrame, delta: f32) {
        debug_assert!(frame.is_well_formed(), "malformed AudioFrame");
        let sources = [&frame.spectrum, &frame.spectrum_left, &frame.spectrum_right, &frame.peaks];
        for (channel, src) in sources.into_iter().enumerate() {
            for i in 0..SPECTRUM_BINS {
                self.spectrum_staging[i * 4 + channel] = sanitize(src.get(i).copied().unwrap_or(0.0));
            }
        }
        for i in 0..WAVEFORM_SAMPLES {
            self.waveform_staging[i * 4] = sanitize(frame.waveform_left.get(i).copied().unwrap_or(0.0));
            self.waveform_staging[i * 4 + 1] = sanitize(frame.waveform_right.get(i).copied().unwrap_or(0.0));
        }
        // b, a: high-passed copies of r, g (computed from the sanitised values).
        for channel in 0..2 {
            let staging = &mut self.waveform_staging;
            let mut src = [0.0_f32; WAVEFORM_SAMPLES];
            for (i, v) in src.iter_mut().enumerate() {
                *v = staging[i * 4 + channel];
            }
            self.high_pass.run(&src, |i, v| staging[i * 4 + 2 + channel] = v);
        }
        self.upload_spectrum(gl);
        self.upload_waveform(gl);

        self.history_accum += f64::from(delta.max(0.0)) * HISTORY_RATE_HZ;
        // After a long pause, refill the whole ring with the current row once.
        let rows = (self.history_accum.floor() as usize).min(HISTORY_ROWS);
        self.history_accum -= self.history_accum.floor();
        for _ in 0..rows {
            self.history_head = (self.history_head + 1) % HISTORY_ROWS;
            self.upload_history_row(gl);
        }
    }

    /// `uHistoryHead`: texture coordinate of the newest history row.
    pub fn history_head(&self) -> f32 {
        (self.history_head as f32 + 0.5) / HISTORY_ROWS as f32
    }

    /// Replace the palette gradient.
    pub fn set_palette(&self, gl: &glow::Context, lut: &[[u8; 4]; PALETTE_TEXELS]) {
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.palette));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                PALETTE_TEXELS as i32,
                1,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(lut.as_flattened())),
            );
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    /// Bind the four textures to their fixed units.
    pub fn bind(&self, gl: &glow::Context) {
        bind_texture_unit(gl, UNIT_SPECTRUM, Some(self.spectrum));
        bind_texture_unit(gl, UNIT_WAVEFORM, Some(self.waveform));
        bind_texture_unit(gl, UNIT_HISTORY, Some(self.history));
        bind_texture_unit(gl, UNIT_PALETTE, Some(self.palette));
    }

    pub fn delete(&self, gl: &glow::Context) {
        // SAFETY: crate-wide GL contract (see gl_util).
        unsafe {
            for t in [self.spectrum, self.waveform, self.history, self.palette] {
                gl.delete_texture(t);
            }
        }
    }

    fn upload_spectrum(&self, gl: &glow::Context) {
        upload_row(gl, self.spectrum, 0, SPECTRUM_BINS, glow::RGBA, &self.spectrum_staging);
    }

    fn upload_waveform(&self, gl: &glow::Context) {
        upload_row(gl, self.waveform, 0, WAVEFORM_SAMPLES, glow::RGBA, &self.waveform_staging);
    }

    fn upload_history_row(&self, gl: &glow::Context) {
        // The mono channel is every 4th value of the interleaved staging
        // buffer; gather it into a small stack array (no heap allocation).
        let mut row = [0.0_f32; SPECTRUM_BINS];
        for (i, v) in row.iter_mut().enumerate() {
            *v = self.spectrum_staging[i * 4];
        }
        upload_row(gl, self.history, self.history_head, SPECTRUM_BINS, glow::RED, &row);
    }

    fn clear_history(&mut self, gl: &glow::Context) {
        let zeros = [0.0_f32; SPECTRUM_BINS];
        for row in 0..HISTORY_ROWS {
            upload_row(gl, self.history, row, SPECTRUM_BINS, glow::RED, &zeros);
        }
        self.history_head = 0;
    }
}

fn sanitize(x: f32) -> f32 {
    if x.is_finite() {
        x
    } else {
        0.0
    }
}

fn upload_row(gl: &glow::Context, tex: glow::Texture, row: usize, width: usize, format: u32, data: &[f32]) {
    // SAFETY: crate-wide GL contract (see gl_util); `data` holds exactly one
    // row of `width` texels in `format`.
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            0,
            0,
            row as i32,
            width as i32,
            1,
            format,
            glow::FLOAT,
            glow::PixelUnpackData::Slice(Some(bytemuck::cast_slice(data))),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn high_pass(src: &[f32]) -> Vec<f32> {
        let mut hp = HighPass::new(src.len());
        let mut out = vec![0.0; src.len()];
        hp.run(src, |i, v| out[i] = v);
        out
    }

    #[test]
    fn high_pass_removes_dc_and_bass_keeps_highs() {
        let n = WAVEFORM_SAMPLES;
        let dc = high_pass(&vec![0.7; n]);
        assert!(dc.iter().all(|v| v.abs() < 1e-5), "DC removed");
        let sine = |period: f32| -> Vec<f32> {
            (0..n).map(|i| (i as f32 / period * std::f32::consts::TAU).sin()).collect()
        };
        let rms = |v: &[f32]| (v[64..n - 64].iter().map(|x| x * x).sum::<f32>() / (n - 128) as f32).sqrt();
        // 48 kHz: a 60 Hz bass is a period of 800 samples, 4 kHz is 12.
        let bass = rms(&high_pass(&sine(800.0)));
        let high = rms(&high_pass(&sine(12.0)));
        assert!(bass < 0.05, "bass mostly removed: {bass}");
        assert!(high > 0.65, "highs kept: {high}");
    }
}
