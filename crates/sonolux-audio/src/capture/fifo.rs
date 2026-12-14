//! `fifo` backend: raw signed 16-bit little-endian stereo PCM from a named
//! pipe, e.g. MPD's `fifo` output:
//!
//! ```text
//! audio_output {
//!     type   "fifo"
//!     name   "sonolux"
//!     path   "/tmp/mpd.fifo"
//!     format "44100:16:2"
//! }
//! ```
//!
//! We also open the FIFO for writing ourselves. With a writer always present
//! the read end never reports end-of-file or hang-up when the real writer
//! (MPD) stops or restarts, so `poll` simply blocks until data arrives instead
//! of spinning.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::Path;
use std::time::Duration;

use sonolux_core::config::AudioConfig;

use super::{Backoff, Sink};

/// FIFO data is always stereo.
const CHANNELS: usize = 2;
/// Longest blocking wait before re-checking the stop flag.
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Read the FIFO until stopped, reopening it when it disappears.
pub(crate) fn run(cfg: &AudioConfig, mut sink: Sink) {
    let path = cfg.fifo_path.clone();
    let rate = cfg.fifo_sample_rate.clamp(8_000, 384_000);
    sink.set_device(path.display().to_string());
    let mut backoff = Backoff::new();
    while !sink.stopped() {
        sink.set_connecting();
        let (reader, _keepalive) = match open(&path) {
            Ok(pair) => pair,
            Err(e) => {
                sink.set_error(e);
                if backoff.wait(&sink) {
                    return;
                }
                continue;
            }
        };
        backoff.reset();
        sink.set_format(rate, CHANNELS as u16);
        sink.set_running();
        match pump(reader, &mut sink) {
            Ok(()) => return,
            Err(e) => sink.set_error(format!("{}: {e}", path.display())),
        }
        if backoff.wait(&sink) {
            return;
        }
    }
}

/// Open the read end (non-blocking) and a keep-alive write end.
fn open(path: &Path) -> Result<(File, File), String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("{}: {e} (waiting for the FIFO)", path.display()))?;
    if !meta.file_type().is_fifo() {
        return Err(format!("{} is not a FIFO", path.display()));
    }
    let reader = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    // Succeeds without blocking because a reader (us) exists.
    let writer = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((reader, writer))
}

/// Wait for data with `poll`, read it and push it; returns `Ok` when stopped.
fn pump(mut reader: File, sink: &mut Sink) -> std::io::Result<()> {
    let mut buf = vec![0u8; 16 * 1024];
    // Bytes of an incomplete frame carried to the next read.
    let mut carry = 0usize;
    let frame_bytes = 2 * CHANNELS;
    while !sink.stopped() {
        let mut pfd = libc::pollfd { fd: reader.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: `pfd` is a valid pollfd for the duration of the call and the
        // count (1) matches.
        let r = unsafe { libc::poll(&mut pfd, 1, POLL_INTERVAL.as_millis() as libc::c_int) };
        if r < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        if r == 0 || pfd.revents & libc::POLLIN == 0 {
            if pfd.revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
                return Err(std::io::Error::other("FIFO error"));
            }
            continue;
        }
        match reader.read(&mut buf[carry..]) {
            Ok(0) => return Err(std::io::Error::other("FIFO closed")),
            Ok(n) => {
                let total = carry + n;
                let whole = total - total % frame_bytes;
                sink.push_s16le(&buf[..whole], CHANNELS);
                buf.copy_within(whole..total, 0);
                carry = total - whole;
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
