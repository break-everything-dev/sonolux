//! Oscilloscope helpers: trigger alignment and channel downmix.

use super::history::StereoHistory;

/// How many samples back from the newest one the waveform window must end so
/// that it *starts* on a rising zero crossing of the low-passed mono signal
/// (compensating the low-pass delay). Searches at most `search` samples back;
/// returns 0 (latest window) when no crossing is found, e.g. for silence or DC.
pub fn trigger_offset(history: &StereoHistory, len: usize, search: usize, available: usize) -> usize {
    let delay = history.trigger_delay();
    if len < 2 || available < len + delay + 2 {
        return 0;
    }
    let search = search.min(available - len - delay - 2);
    // `end_back` indexes the audio; the matching trigger sample is `delay` newer.
    let trig = |end_back: usize| history.trigger_back(end_back + len - 1 - delay);
    let mut newer = trig(delay);
    for end_back in delay..delay + search {
        let older = trig(end_back + 1);
        if older < 0.0 && newer >= 0.0 {
            return end_back;
        }
        newer = older;
    }
    0
}

/// Maximum channel count accepted by [`super::Analyzer::push_interleaved`];
/// extra channels beyond this are ignored.
pub const MAX_CHANNELS: usize = 64;

/// Downmix one interleaved frame to stereo.
///
/// Channel order follows the common WAV/PulseAudio/PipeWire convention:
/// FL, FR, FC, LFE, then surround pairs (left, right, left, right...). The
/// result is a weighted average, so a signal present identically on every
/// channel keeps its level.
#[inline]
pub fn downmix(frame: &[f32]) -> (f32, f32) {
    match frame.len() {
        0 => (0.0, 0.0),
        1 => (frame[0], frame[0]),
        2 => (frame[0], frame[1]),
        n => {
            const CENTRE: f32 = std::f32::consts::FRAC_1_SQRT_2;
            const LFE: f32 = 0.5;
            const SURROUND: f32 = std::f32::consts::FRAC_1_SQRT_2;
            let (mut l, mut r) = (frame[0] + CENTRE * frame[2], frame[1] + CENTRE * frame[2]);
            let (mut wl, mut wr) = (1.0 + CENTRE, 1.0 + CENTRE);
            if n >= 4 {
                l += LFE * frame[3];
                r += LFE * frame[3];
                wl += LFE;
                wr += LFE;
            }
            for (k, &x) in frame.iter().enumerate().skip(4) {
                if k % 2 == 0 {
                    l += SURROUND * x;
                    wl += SURROUND;
                } else {
                    r += SURROUND * x;
                    wr += SURROUND;
                }
            }
            (l / wl, r / wr)
        }
    }
}

/// Replace NaN/inf by 0, flush denormals, clamp absurd values.
#[inline]
pub fn sanitize(x: f32) -> f32 {
    if !x.is_finite() || x.abs() < 1e-30 {
        0.0
    } else {
        x.clamp(-16.0, 16.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_preserves_identical_channels() {
        for n in 1..=8 {
            let frame = vec![0.25; n];
            let (l, r) = downmix(&frame);
            assert!((l - 0.25).abs() < 1e-6 && (r - 0.25).abs() < 1e-6, "{n} channels");
        }
    }

    #[test]
    fn trigger_finds_rising_crossing() {
        let rate = 48_000;
        let mut h = StereoHistory::new(8192, rate);
        let n = 6000;
        for i in 0..n {
            let s = (2.0 * std::f32::consts::PI * 100.0 * i as f32 / rate as f32).sin();
            h.push(s, s);
        }
        let len = 1024;
        let off = trigger_offset(&h, len, 2000, n);
        let start = off + len - 1 - h.trigger_delay();
        assert!(h.trigger_back(start + 1) < 0.0 && h.trigger_back(start) >= 0.0);
    }

    #[test]
    fn sanitize_handles_garbage() {
        assert_eq!(sanitize(f32::NAN), 0.0);
        assert_eq!(sanitize(f32::INFINITY), 0.0);
        assert_eq!(sanitize(1e-38), 0.0);
        assert_eq!(sanitize(100.0), 16.0);
    }
}
