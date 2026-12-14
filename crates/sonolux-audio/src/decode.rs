//! Audio file decoding with symphonia (WAV, FLAC, MP3, Ogg Vorbis).

use std::fs::File;
use std::path::{Path, PathBuf};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::AudioError;

/// A fully decoded audio file.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedAudio {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channel count of `samples`.
    pub channels: u16,
    /// Interleaved samples in -1..1.
    pub samples: Vec<f32>,
}

impl DecodedAudio {
    /// Duration in seconds.
    pub fn duration_secs(&self) -> f64 {
        if self.channels == 0 || self.sample_rate == 0 {
            return 0.0;
        }
        self.samples.len() as f64 / f64::from(self.channels) / f64::from(self.sample_rate)
    }
}

/// Decode a whole audio file into memory.
///
/// Corrupt packets are skipped; a file with no decodable audio track is an error.
pub fn decode_file(path: &Path) -> Result<DecodedAudio, AudioError> {
    let mut reader = FileDecoder::open(path)?;
    let mut samples = Vec::new();
    while let Some(chunk) = reader.next_chunk()? {
        samples.extend_from_slice(chunk);
    }
    if reader.channels() == 0 {
        return Err(decode_err(path, "no audio channels"));
    }
    Ok(DecodedAudio { sample_rate: reader.sample_rate(), channels: reader.channels(), samples })
}

/// Streaming decoder: yields interleaved chunks of f32 samples, packet by
/// packet, without loading the whole file. Used by the live `file` backend.
pub struct FileDecoder {
    path: PathBuf,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    sample_rate: u32,
    channels: u16,
    buffer: Option<SampleBuffer<f32>>,
}

impl std::fmt::Debug for FileDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileDecoder")
            .field("path", &self.path)
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

fn decode_err(path: &Path, message: impl std::fmt::Display) -> AudioError {
    AudioError::Decode { path: path.to_owned(), message: message.to_string() }
}

impl FileDecoder {
    /// Open and probe `path`.
    pub fn open(path: &Path) -> Result<Self, AudioError> {
        let file = File::open(path).map_err(|source| AudioError::Io { path: path.to_owned(), source })?;
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let probed = symphonia::default::get_probe()
            .format(&hint, stream, &FormatOptions::default(), &MetadataOptions::default())
            .map_err(|e| decode_err(path, e))?;
        let format = probed.format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| decode_err(path, "no audio track"))?;
        let track_id = track.id;
        let sample_rate = track.codec_params.sample_rate.unwrap_or(0);
        let channels = track.codec_params.channels.map(|c| c.count() as u16).unwrap_or(0);
        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| decode_err(path, e))?;
        Ok(Self { path: path.to_owned(), format, decoder, track_id, sample_rate, channels, buffer: None })
    }

    /// Sample rate (Hz); may be refined after the first chunk.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Channels per frame of the chunks returned.
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Next decoded chunk, or `None` at the end of the file.
    pub fn next_chunk(&mut self) -> Result<Option<&[f32]>, AudioError> {
        if self.decode_next()? {
            Ok(self.buffer.as_ref().map(|b| b.samples()))
        } else {
            Ok(None)
        }
    }

    /// Decode the next packet of our track into `self.buffer`; false at the end.
    fn decode_next(&mut self) -> Result<bool, AudioError> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(false)
                }
                Err(SymphoniaError::ResetRequired) => return Ok(false),
                Err(e) => return Err(decode_err(&self.path, e)),
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                // A corrupt frame: skip it, as players do.
                Err(SymphoniaError::DecodeError(e)) => {
                    tracing::debug!(path = %self.path.display(), "skipping undecodable packet: {e}");
                    continue;
                }
                Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(false)
                }
                Err(e) => return Err(decode_err(&self.path, e)),
            };
            let spec = *decoded.spec();
            if decoded.frames() == 0 {
                continue;
            }
            self.sample_rate = spec.rate;
            self.channels = spec.channels.count() as u16;
            let frames = decoded.capacity() as u64;
            let needed = decoded.capacity() * spec.channels.count();
            if self.buffer.as_ref().is_none_or(|b| b.capacity() < needed) {
                self.buffer = Some(SampleBuffer::new(frames, spec));
            }
            let Some(buf) = self.buffer.as_mut() else { continue };
            buf.copy_interleaved_ref(decoded);
            return Ok(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Write a tiny 16-bit stereo WAV by hand.
    fn write_wav(path: &Path, rate: u32, frames: &[(i16, i16)]) {
        let mut b = Vec::new();
        let data_len = (frames.len() * 4) as u32;
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data_len).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 4).to_le_bytes());
        b.extend_from_slice(&4u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data_len.to_le_bytes());
        for (l, r) in frames {
            b.extend_from_slice(&l.to_le_bytes());
            b.extend_from_slice(&r.to_le_bytes());
        }
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn decodes_wav() {
        let dir = std::env::temp_dir().join(format!("sonolux-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.wav");
        let frames: Vec<(i16, i16)> = (0..4410).map(|i| ((i % 100) as i16 * 100, -16384)).collect();
        write_wav(&path, 44_100, &frames);
        let d = decode_file(&path).unwrap();
        assert_eq!((d.sample_rate, d.channels), (44_100, 2));
        assert_eq!(d.samples.len(), 4410 * 2);
        assert!((d.samples[1] + 0.5).abs() < 1e-3);
        assert!((d.duration_secs() - 0.1).abs() < 1e-6);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_and_garbage_files_are_errors() {
        assert!(matches!(decode_file(Path::new("/nonexistent/x.wav")), Err(AudioError::Io { .. })));
        let dir = std::env::temp_dir().join(format!("sonolux-decode-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bad.wav");
        std::fs::write(&path, b"this is not audio").unwrap();
        assert!(matches!(decode_file(&path), Err(AudioError::Decode { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
