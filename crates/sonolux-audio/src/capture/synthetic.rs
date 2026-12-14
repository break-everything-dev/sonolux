//! `synthetic` backend: the built-in demo song, generated in real time.

use std::time::{Duration, Instant};

use sonolux_core::config::AudioConfig;

use super::Sink;
use crate::synth::SyntheticSong;

/// Audio is produced in chunks of this length, paced to the wall clock.
pub(crate) const CHUNK: Duration = Duration::from_millis(10);

/// Generate the synthetic song until stopped.
pub(crate) fn run(cfg: &AudioConfig, mut sink: Sink) {
    let rate = cfg.sample_rate.clamp(8_000, 192_000);
    let mut song = SyntheticSong::new(rate);
    sink.set_format(rate, 2);
    sink.set_device(format!("built-in synthetic song ({} BPM)", crate::synth::SYNTH_BPM));
    sink.set_running();
    let frames = (rate as usize * CHUNK.as_millis() as usize / 1000).max(1);
    let mut buf = vec![0.0f32; frames * 2];
    let mut pacer = Pacer::new();
    loop {
        song.fill(&mut buf);
        sink.push_f32(&buf, 2);
        if pacer.wait(&sink) {
            break;
        }
    }
}

/// Sleeps until the next chunk is due, like a sound card delivering blocks.
#[derive(Debug)]
pub(crate) struct Pacer {
    next: Instant,
}

impl Pacer {
    pub fn new() -> Self {
        Self { next: Instant::now() }
    }

    /// Wait for the next chunk boundary; true when stopped.
    pub fn wait(&mut self, sink: &Sink) -> bool {
        self.next += CHUNK;
        let now = Instant::now();
        // After a stall (suspend, debugger), resynchronise instead of bursting.
        if now > self.next + Duration::from_millis(250) {
            self.next = now;
        }
        sink.wait_until(self.next)
    }
}
