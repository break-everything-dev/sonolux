//! Audio capture and music analysis for Sonolux.
//!
//! * [`Analyzer`]: pure, deterministic DSP that turns interleaved samples into
//!   a [`sonolux_core::audio::AudioFrame`] (log spectrum, bands, beats, tempo,
//!   `music_time`, silence, waveforms).
//! * [`decode_file`] (feature `file`): decode WAV/FLAC/MP3/Ogg into memory.
//! * [`SyntheticSong`]: a built-in 120 BPM test song for demos and tests.
//!
//! See `docs/dev/audio.md` for the design and tuning notes.
#![warn(missing_docs)]

pub mod analyzer;
#[cfg(feature = "file")]
mod decode;
pub mod synth;

use std::path::PathBuf;

pub use analyzer::Analyzer;
#[cfg(feature = "file")]
pub use decode::{decode_file, DecodedAudio, FileDecoder};
pub use synth::SyntheticSong;

/// Errors from capture backends and file decoding.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    /// The requested backend was not compiled in (cargo feature disabled).
    #[error("audio backend `{0}` is not available in this build")]
    NotCompiled(&'static str),
    /// No backend could be used (e.g. `auto` with no sound server running).
    #[error("no usable audio backend: {0}")]
    NoBackend(String),
    /// Connecting to the sound server failed.
    #[error("cannot connect to {backend}: {message}")]
    Connect {
        /// Backend name.
        backend: &'static str,
        /// Reason.
        message: String,
    },
    /// The configuration is incomplete or inconsistent (e.g. `file` without a path).
    #[error("invalid audio configuration: {0}")]
    Config(String),
    /// A file could not be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// File involved.
        path: PathBuf,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// A file could not be decoded.
    #[error("cannot decode {path}: {message}")]
    Decode {
        /// File involved.
        path: PathBuf,
        /// Reason.
        message: String,
    },
    /// The capture thread could not be started.
    #[error("cannot start the audio capture thread: {0}")]
    Thread(#[source] std::io::Error),
}
