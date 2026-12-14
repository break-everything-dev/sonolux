//! `file` backend: decode a file and play it back in real time, looping.

use std::path::Path;

use super::synthetic::{Pacer, CHUNK};
use super::{Backoff, Sink};
use crate::FileDecoder;

/// Play `path` in a loop, paced to the wall clock, until stopped.
pub(crate) fn run(path: &Path, mut sink: Sink) {
    sink.set_device(path.display().to_string());
    let mut backoff = Backoff::new();
    // Decoded samples not yet pushed, and the read position in them.
    let mut pending: Vec<f32> = Vec::new();
    let mut pos = 0usize;
    'files: while !sink.stopped() {
        let mut decoder = match FileDecoder::open(path) {
            Ok(d) => d,
            Err(e) => {
                sink.set_error(e.to_string());
                if backoff.wait(&sink) {
                    return;
                }
                continue;
            }
        };
        let mut pacer = Pacer::new();
        let mut announced = (0, 0);
        let mut decoded_any = false;
        loop {
            // Top up the pending buffer with whole packets.
            let (rate, channels) = (decoder.sample_rate().max(1), usize::from(decoder.channels()).max(1));
            let want = (rate as usize * CHUNK.as_millis() as usize / 1000).max(1) * channels;
            while pending.len() - pos < want {
                match decoder.next_chunk() {
                    Ok(Some(chunk)) => {
                        decoded_any = true;
                        pending.drain(..pos);
                        pos = 0;
                        pending.extend_from_slice(chunk);
                    }
                    // End of file: loop from the start, keeping what is pending.
                    Ok(None) if decoded_any => continue 'files,
                    Ok(None) => {
                        sink.set_error(format!("{} contains no audio", path.display()));
                        if backoff.wait(&sink) {
                            return;
                        }
                        continue 'files;
                    }
                    Err(e) => {
                        sink.set_error(e.to_string());
                        if backoff.wait(&sink) {
                            return;
                        }
                        continue 'files;
                    }
                }
            }
            let (rate, channels) = (decoder.sample_rate(), decoder.channels());
            if (rate, channels) != announced {
                sink.set_format(rate, channels);
                sink.set_running();
                backoff.reset();
                announced = (rate, channels);
            }
            sink.push_f32(&pending[pos..pos + want], usize::from(channels));
            pos += want;
            if pacer.wait(&sink) {
                return;
            }
        }
    }
}
