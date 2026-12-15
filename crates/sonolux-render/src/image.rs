//! A minimal RGBA8 image for offline rendering and PNG export.

use std::io::Write;
use std::path::Path;

use crate::RenderError;

/// An 8-bit RGBA image, rows top to bottom.
///
/// Images produced by [`crate::OfflineRenderer`] hold **premultiplied**
/// colour (exactly what a compositor receives); [`RgbaImage::save_png`]
/// converts to the straight alpha PNG expects.
#[derive(Clone, PartialEq, Eq)]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, row-major, top row first.
    pub data: Vec<u8>,
}

impl std::fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RgbaImage({}x{})", self.width, self.height)
    }
}

impl RgbaImage {
    /// A transparent black image.
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, data: vec![0; width as usize * height as usize * 4] }
    }

    /// Pixel at (x, y), (0, 0) = top left. Panics when out of bounds.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }

    /// Convert premultiplied colour to straight alpha.
    pub fn unpremultiplied(&self) -> Self {
        let mut out = self.clone();
        for px in out.data.as_chunks_mut::<4>().0.iter_mut() {
            let a = u32::from(px[3]);
            if a == 0 {
                px[..3].fill(0);
            } else if a < 255 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }

    /// Composite this premultiplied image over an opaque background image of
    /// the same size (used for previews over wallpapers).
    pub fn over(&self, background: &Self) -> Self {
        let mut out = background.clone();
        for (dst, src) in out.data.as_chunks_mut::<4>().0.iter_mut().zip(self.data.as_chunks::<4>().0.iter())
        {
            let inv = 255 - u32::from(src[3]);
            for k in 0..3 {
                let v = u32::from(src[k]) + (u32::from(dst[k]) * inv + 127) / 255;
                dst[k] = v.min(255) as u8;
            }
            dst[3] = 255;
        }
        out
    }

    /// Encode as PNG (straight alpha) into `writer`.
    pub fn write_png<W: Write>(&self, writer: W) -> Result<(), String> {
        let mut enc = png::Encoder::new(writer, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&self.unpremultiplied().data).map_err(|e| e.to_string())
    }

    /// Save as a PNG file (straight alpha).
    pub fn save_png(&self, path: &Path) -> Result<(), RenderError> {
        let io = |message: String| RenderError::Io { path: path.display().to_string(), message };
        let file = std::fs::File::create(path).map_err(|e| io(e.to_string()))?;
        self.write_png(std::io::BufWriter::new(file)).map_err(io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpremultiply_and_over() {
        let mut img = RgbaImage::new(2, 1);
        img.data.copy_from_slice(&[64, 0, 0, 128, 0, 0, 0, 0]);
        let straight = img.unpremultiplied();
        assert_eq!(straight.pixel(0, 0), [128, 0, 0, 128]);
        let mut bg = RgbaImage::new(2, 1);
        bg.data.copy_from_slice(&[0, 200, 0, 255, 10, 20, 30, 255]);
        let out = img.over(&bg);
        assert_eq!(out.pixel(0, 0), [64, 100, 0, 255]);
        assert_eq!(out.pixel(1, 0), [10, 20, 30, 255]);
    }
}
