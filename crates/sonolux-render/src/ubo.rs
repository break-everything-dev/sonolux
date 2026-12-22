//! The `SonoluxFrame` uniform block: CPU mirror and per-frame upload.
//!
//! Each pass sees its own `uResolution`, so the buffer holds one std140 block
//! per pass ("slot"), aligned to `GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT`. All
//! slots are written into a reusable staging buffer and uploaded with a
//! single call per frame; each pass then binds its slot with
//! `glBindBufferRange`.

use glow::HasContext;

use crate::RenderError;

/// Binding point of the `SonoluxFrame` block in every preset program.
pub(crate) const FRAME_BINDING: u32 = 0;

/// CPU mirror of the std140 `SonoluxFrame` block (see [`crate::shader::FRAME_BLOCK`]).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FrameUniforms {
    pub resolution: [f32; 2],
    pub output_resolution: [f32; 2],
    pub time: f32,
    pub delta: f32,
    pub music_time: f32,
    pub frame: f32,
    pub bass: f32,
    pub low_mid: f32,
    pub mid: f32,
    pub high_mid: f32,
    pub treble: f32,
    pub energy: f32,
    pub beat: f32,
    pub beat_count: f32,
    pub onset: f32,
    pub bpm: f32,
    pub silence: f32,
    pub opacity: f32,
    pub history_head: f32,
    pub seed: f32,
    pub transparent: f32,
    pub aspect: f32,
    pub music_rate: f32,
    pub energy_left: f32,
    pub energy_right: f32,
    pub balance: f32,
    pub width: f32,
    pub kick: f32,
    pub snare: f32,
    pub hat: f32,
    pub note: f32,
    pub note_pitch: f32,
    pub noise: f32,
    /// std140 rounds the block up to a multiple of 16 bytes.
    pub _pad: f32,
}

/// GLSL member names and their byte offsets in [`FrameUniforms`].
#[cfg(test)]
pub(crate) const FRAME_FIELDS: &[(&str, usize)] = {
    use std::mem::offset_of;
    type F = FrameUniforms;
    &[
        ("uResolution", offset_of!(F, resolution)),
        ("uOutputResolution", offset_of!(F, output_resolution)),
        ("uTime", offset_of!(F, time)),
        ("uDelta", offset_of!(F, delta)),
        ("uMusicTime", offset_of!(F, music_time)),
        ("uFrame", offset_of!(F, frame)),
        ("uBass", offset_of!(F, bass)),
        ("uLowMid", offset_of!(F, low_mid)),
        ("uMid", offset_of!(F, mid)),
        ("uHighMid", offset_of!(F, high_mid)),
        ("uTreble", offset_of!(F, treble)),
        ("uEnergy", offset_of!(F, energy)),
        ("uBeat", offset_of!(F, beat)),
        ("uBeatCount", offset_of!(F, beat_count)),
        ("uOnset", offset_of!(F, onset)),
        ("uBpm", offset_of!(F, bpm)),
        ("uSilence", offset_of!(F, silence)),
        ("uOpacity", offset_of!(F, opacity)),
        ("uHistoryHead", offset_of!(F, history_head)),
        ("uSeed", offset_of!(F, seed)),
        ("uTransparent", offset_of!(F, transparent)),
        ("uAspect", offset_of!(F, aspect)),
        ("uMusicRate", offset_of!(F, music_rate)),
        ("uEnergyL", offset_of!(F, energy_left)),
        ("uEnergyR", offset_of!(F, energy_right)),
        ("uBalance", offset_of!(F, balance)),
        ("uWidth", offset_of!(F, width)),
        ("uKick", offset_of!(F, kick)),
        ("uSnare", offset_of!(F, snare)),
        ("uHat", offset_of!(F, hat)),
        ("uNote", offset_of!(F, note)),
        ("uNotePitch", offset_of!(F, note_pitch)),
        ("uNoise", offset_of!(F, noise)),
    ]
};

/// A uniform buffer holding one [`FrameUniforms`] slot per pass.
#[derive(Debug)]
pub(crate) struct FrameUbo {
    buffer: glow::Buffer,
    stride: usize,
    staging: Vec<u8>,
    slots: usize,
}

impl FrameUbo {
    pub fn new(gl: &glow::Context) -> Result<Self, RenderError> {
        // SAFETY: GL context is current (crate-wide contract, see gl_util).
        unsafe {
            let align = gl.get_parameter_i32(glow::UNIFORM_BUFFER_OFFSET_ALIGNMENT).max(16) as usize;
            let size = std::mem::size_of::<FrameUniforms>();
            let stride = size.div_ceil(align) * align;
            let buffer = gl.create_buffer().map_err(RenderError::Gl)?;
            Ok(Self { buffer, stride, staging: Vec::with_capacity(stride * 8), slots: 0 })
        }
    }

    /// Start a new frame: forget all slots (keeps the allocation).
    pub fn begin(&mut self) {
        self.staging.clear();
        self.slots = 0;
    }

    /// Append a slot and return its index.
    pub fn push(&mut self, uniforms: &FrameUniforms) -> usize {
        let start = self.slots * self.stride;
        self.staging.extend_from_slice(bytemuck::bytes_of(uniforms));
        self.staging.resize(start + self.stride, 0);
        self.slots += 1;
        self.slots - 1
    }

    /// Upload all slots of this frame (one GL call).
    pub fn upload(&self, gl: &glow::Context) {
        if self.staging.is_empty() {
            return;
        }
        // SAFETY: see `new`. Re-specifying the whole store lets the driver
        // orphan the previous frame's storage instead of stalling.
        unsafe {
            gl.bind_buffer(glow::UNIFORM_BUFFER, Some(self.buffer));
            gl.buffer_data_u8_slice(glow::UNIFORM_BUFFER, &self.staging, glow::STREAM_DRAW);
            gl.bind_buffer(glow::UNIFORM_BUFFER, None);
        }
    }

    /// Bind `slot` to [`FRAME_BINDING`].
    pub fn bind(&self, gl: &glow::Context, slot: usize) {
        // SAFETY: see `new`.
        unsafe {
            gl.bind_buffer_range(
                glow::UNIFORM_BUFFER,
                FRAME_BINDING,
                Some(self.buffer),
                (slot * self.stride) as i32,
                std::mem::size_of::<FrameUniforms>() as i32,
            );
        }
    }

    pub fn delete(&self, gl: &glow::Context) {
        // SAFETY: see `new`.
        unsafe { gl.delete_buffer(self.buffer) };
    }
}

/// Bind `program`'s `SonoluxFrame` block (if it uses it) to [`FRAME_BINDING`].
pub(crate) fn bind_block(gl: &glow::Context, program: glow::Program) {
    // SAFETY: see `FrameUbo::new`.
    unsafe {
        if let Some(index) = gl.get_uniform_block_index(program, "SonoluxFrame") {
            gl.uniform_block_binding(program, index, FRAME_BINDING);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_std140_compatible() {
        assert_eq!(std::mem::size_of::<FrameUniforms>(), 144);
        // vec2 members are 8-byte aligned, floats are packed after them.
        let offsets: Vec<usize> = FRAME_FIELDS.iter().map(|f| f.1).collect();
        assert_eq!(offsets[0], 0);
        assert_eq!(offsets[1], 8);
        for (i, off) in offsets.iter().enumerate().skip(2) {
            assert_eq!(*off, 16 + (i - 2) * 4);
        }
    }

    #[test]
    fn field_names_match_glsl_block() {
        for (name, _) in FRAME_FIELDS {
            assert!(crate::shader::FRAME_BLOCK.contains(&format!(" {name};")), "{name}");
        }
        assert_eq!(crate::shader::FRAME_BLOCK.matches(';').count(), FRAME_FIELDS.len() + 1);
    }
}
