//! Kick, snare and hi-hat hits, from spectral flux in three bands.
//!
//! [`super::onset::OnsetDetector`] already measures, every ~10 ms, how much
//! each frequency bin rose since ~30 ms earlier (log-compressed, relative to
//! the loudest recent bin). [`Drums`] sums those rises in three bands, each
//! typical of one part of a drum kit:
//!
//! * **kick**: 35-150 Hz, the thump;
//! * **snare** (and claps): 1.2-5 kHz, the rattle;
//! * **hi-hat** (and shakers, rides): 7-16 kHz, the sizzle.
//!
//! A hit is a band's flux crossing an adaptive threshold (recent mean plus
//! `k` standard deviations, above a floor, above a decaying echo of the
//! previous hit). Snares and hats must also rise across much of their band
//! at once: noise does, a melody note's harmonics do not. Each hit sets a
//! pulse to its strength (0.4 to 1, louder hits higher), which then decays
//! with a short time constant.
//!
//! A kick's click is a few milliseconds of noise that rises across the
//! snare band about as much as a snare does in its first hop. So a snare
//! that starts with a kick (as on beats 2 and 4 of four-on-the-floor) is
//! confirmed one hop later, if its band is still rising: a snare's noise
//! lasts, a click has gone (one that has already risen for two hops counts
//! at once). Those snares show ~10 ms later; a snare on its
//! own shows at once. Presets read the pulses as `uKick`,
//! `uSnare` and `uHat`: something to punch, flash and sparkle with.
//!
//! This is not drum transcription: a bass note can count as a kick and a
//! loud consonant as a snare. It is fast (a hit shows within one ~10 ms hop
//! of crossing) and needs no tempo.

/// One band's settings.
#[derive(Debug, Clone, Copy)]
pub(super) struct DrumBand {
    /// Lowest frequency, Hz.
    pub lo_hz: f32,
    /// Highest frequency, Hz.
    pub hi_hz: f32,
    /// Threshold: centre + `k / beat_sensitivity` deviations.
    pub k: f32,
    /// Centre and deviation: median and robust deviation (1.4826 median
    /// absolute deviations), or mean and standard deviation. The median
    /// lets quiet hits between loud ones through (hats between kick
    /// clicks); the mean keeps loud hits lifting the bar (a kick's bass
    /// note after it must not count).
    pub robust: bool,
    /// Lowest threshold (mean log rise per bin).
    pub floor: f32,
    /// Share of the band's bins that must rise at once (0 = any).
    pub min_spread: f32,
    /// Shortest time between hits, seconds.
    pub min_spacing: f32,
    /// Decay time constant of the pulse, seconds.
    pub decay: f32,
    /// After a hit, later hits must exceed this fraction of its strength...
    pub echo: f32,
    /// ...decaying with this time constant, seconds. Keeps a bass note just
    /// after a kick from counting as another kick.
    pub echo_secs: f32,
}

/// Kick drum band.
pub(super) const KICK: DrumBand = DrumBand {
    lo_hz: 35.0,
    hi_hz: 150.0,
    k: 1.6,
    robust: false,
    floor: 0.35,
    min_spread: 0.0,
    min_spacing: 0.12,
    decay: 0.11,
    echo: 0.8,
    echo_secs: 0.3,
};
/// Snare and clap band.
pub(super) const SNARE: DrumBand = DrumBand {
    lo_hz: 1200.0,
    hi_hz: 5000.0,
    k: 4.0,
    robust: true,
    floor: 0.05,
    min_spread: 0.45,
    min_spacing: 0.12,
    decay: 0.14,
    echo: 0.6,
    echo_secs: 0.12,
};
/// Hi-hat band.
pub(super) const HAT: DrumBand = DrumBand {
    lo_hz: 7000.0,
    hi_hz: 16000.0,
    k: 3.0,
    robust: true,
    floor: 0.004,
    min_spread: 0.35,
    min_spacing: 0.06,
    decay: 0.05,
    echo: 0.6,
    echo_secs: 0.06,
};

/// A kick is starting when its band's flux is above this share of its
/// threshold (or it hit in this hop or the one before)...
const KICK_STARTING: f32 = 0.5;
/// ...and a snare crossing then counts if, one hop later, its band still
/// rises by this share of the crossing's flux (a snare about 1, a kick's
/// click about 0.3).
const CONFIRM_SHARE: f32 = 0.6;

/// Seconds of flux history for a band's threshold (the kick)...
const HISTORY_SECS: f32 = 1.0;
/// ...and for the median-based bands (snare, hat): shorter, so that after a
/// riser or other lasting noise stops (typically at a drop), its spread
/// leaves the threshold within half a second instead of hiding the drop's
/// first hits.
const ROBUST_HISTORY_SECS: f32 = 0.5;
/// A hit may fire within this many hops of its flux crossing the threshold.
pub(super) const RUN_HOPS: u32 = 2;
/// A bin counts towards the spread when it rose at least this share of the
/// band's largest rise in the same hop...
const SPREAD_SHARE: f32 = 0.3;
/// ...which must itself be at least this (log units).
const SPREAD_MIN_RISE: f32 = 0.002;

/// One band's detector.
#[derive(Debug, Clone)]
pub(super) struct Drum {
    band: DrumBand,
    /// First and last FFT bin of the band.
    pub bins: (usize, usize),
    history: Vec<f32>,
    pos: usize,
    filled: usize,
    /// Hops the flux has been above the threshold (0 below it).
    above_for: u32,
    /// Whether this run above the threshold already gave a hit.
    fired: bool,
    /// The previous hop's flux.
    last_flux: f32,
    since_hit: u32,
    last_strength: f32,
    min_spacing: u32,
    echo_decay: f32,
    pulse: f32,
    pulse_decay: f32,
    /// Reused for the median.
    scratch: Vec<f32>,
    /// Hits since creation (wraps).
    pub hits: u32,
    /// This hop's flux over its threshold (1 = just enough for a hit).
    level: f32,
    /// Flux of a crossing waiting one hop for confirmation.
    pending: Option<f32>,
}

impl Drum {
    /// A detector for `band`, run `frame_rate` times a second on an FFT with
    /// `n_bins` bins of `df` Hz.
    pub fn new(band: DrumBand, frame_rate: f32, df: f32, n_bins: usize) -> Self {
        let top = n_bins.saturating_sub(1).max(1);
        let lo = ((band.lo_hz / df).round() as usize).clamp(1, top);
        let hi = ((band.hi_hz / df).round() as usize).clamp(lo, top);
        let secs = if band.robust { ROBUST_HISTORY_SECS } else { HISTORY_SECS };
        let len = ((secs * frame_rate) as usize).max(8);
        Self {
            band,
            bins: (lo, hi),
            history: vec![0.0; len],
            pos: 0,
            filled: 0,
            above_for: 0,
            fired: false,
            last_flux: 0.0,
            since_hit: u32::MAX,
            last_strength: 0.0,
            min_spacing: (band.min_spacing * frame_rate).round() as u32,
            echo_decay: (-1.0 / (band.echo_secs * frame_rate)).exp(),
            pulse: 0.0,
            pulse_decay: (-1.0 / (band.decay * frame_rate)).exp(),
            scratch: Vec::with_capacity(len),
            hits: 0,
            level: 0.0,
            pending: None,
        }
    }

    /// One hop: `flux` is the band's mean log rise per bin, `spread` the
    /// share of its bins that rose. `allowed` is false while the noise gate
    /// is closed. With `defer`, a crossing waits a hop and counts only if
    /// the band is then still rising by [`CONFIRM_SHARE`] of it.
    pub fn process(&mut self, flux: f32, band_spread: f32, allowed: bool, sensitivity: f32, defer: bool) {
        let flux = if flux.is_finite() { flux.max(0.0) } else { 0.0 };
        self.pulse *= self.pulse_decay;
        self.since_hit = self.since_hit.saturating_add(1);
        let m = self.filled;
        if m >= 8 {
            let (mean, deviation) = if self.band.robust {
                median_mad(&self.history[..m], &mut self.scratch)
            } else {
                let (mut sum, mut sum2) = (0.0f32, 0.0f32);
                for &v in &self.history[..m] {
                    sum += v;
                    sum2 += v * v;
                }
                let mean = sum / m as f32;
                (mean, (sum2 / m as f32 - mean * mean).max(0.0).sqrt())
            };
            let sensitivity = sensitivity.max(0.05);
            let mut threshold =
                (mean + self.band.k / sensitivity * deviation).max(self.band.floor / sensitivity);
            if self.since_hit < 1_000 {
                let echo = self.band.echo * self.last_strength * self.echo_decay.powi(self.since_hit as i32);
                threshold = threshold.max(echo);
            }
            self.level = flux / threshold.max(1e-6);
            let above = flux > threshold;
            let spread_ok = band_spread >= self.band.min_spread;
            // A hit fires once per run above the threshold, on the first hop
            // where everything holds, within the run's first two hops: the
            // rise can cross a hop before it has spread across the band.
            self.above_for = if above { self.above_for.saturating_add(1) } else { 0 };
            if !above {
                self.fired = false;
            }
            let crossing = above
                && self.above_for <= RUN_HOPS
                && !self.fired
                && spread_ok
                && allowed
                && self.since_hit >= self.min_spacing;
            if let Some(first) = self.pending.take() {
                if allowed && flux >= CONFIRM_SHARE * first {
                    self.hit(first.max(flux), mean, threshold);
                }
            } else if crossing && defer && self.last_flux < CONFIRM_SHARE * flux {
                // Rising for the first hop: wait one more to tell a snare
                // from a click. (Already rising for two hops: a click has
                // gone by then, so it counts at once.)
                self.pending = Some(flux);
                self.fired = true;
            } else if crossing {
                self.hit(flux, mean, threshold);
                self.fired = true;
            }
        }
        self.last_flux = flux;
        self.history[self.pos] = flux;
        self.pos = (self.pos + 1) % self.history.len();
        self.filled = (self.filled + 1).min(self.history.len());
    }

    /// Count a hit of `flux` against this hop's `mean` and `threshold`.
    fn hit(&mut self, flux: f32, mean: f32, threshold: f32) {
        self.hits = self.hits.wrapping_add(1);
        self.since_hit = 0;
        self.last_strength = flux;
        // 0.4 at the threshold, 1 at twice its height above the mean.
        let accent = ((flux - mean) / (threshold - mean).max(1e-6) - 1.0).clamp(0.0, 1.0);
        self.pulse = pulse_at_hit(self.pulse, accent);
    }

    /// The pulse now: 0.4..1 at a hit, decaying towards 0.
    pub fn pulse(&self) -> f32 {
        self.pulse
    }
}

/// The three detectors.
#[derive(Debug, Clone)]
pub(super) struct Drums {
    /// Kick.
    pub kick: Drum,
    /// Snare and claps.
    pub snare: Drum,
    /// Hi-hats.
    pub hat: Drum,
}

impl Drums {
    /// Detectors for an FFT of `n_bins` bins of `df` Hz, run `frame_rate`
    /// times a second.
    pub fn new(frame_rate: f32, df: f32, n_bins: usize) -> Self {
        Self {
            kick: Drum::new(KICK, frame_rate, df, n_bins),
            snare: Drum::new(SNARE, frame_rate, df, n_bins),
            hat: Drum::new(HAT, frame_rate, df, n_bins),
        }
    }

    /// Highest FFT bin any band reads.
    pub fn top_bin(&self) -> usize {
        self.kick.bins.1.max(self.snare.bins.1).max(self.hat.bins.1)
    }

    /// One hop, from the per-bin rises (`rise[k]` for FFT bin `k`). The
    /// kick goes first, so that a snare starting with it can be deferred.
    pub fn process(&mut self, rise: &[f32], allowed: bool, sensitivity: f32) {
        let (flux, spread) = band_rise(rise, self.kick.bins);
        self.kick.process(flux, spread, allowed, sensitivity, false);
        let kicking = self.kick.since_hit <= 1 || self.kick.level > KICK_STARTING;
        let (flux, spread) = band_rise(rise, self.snare.bins);
        self.snare.process(flux, spread, allowed, sensitivity, kicking);
        let (flux, spread) = band_rise(rise, self.hat.bins);
        self.hat.process(flux, spread, allowed, sensitivity, false);
    }
}

/// A band's mean rise per bin and the share of its bins that rose, from the
/// per-bin rises and the band's first and last bin.
fn band_rise(rise: &[f32], (lo, hi): (usize, usize)) -> (f32, f32) {
    let hi = hi.min(rise.len().saturating_sub(1));
    if lo > hi {
        return (0.0, 0.0);
    }
    let band = &rise[lo..=hi];
    let n = band.len() as f32;
    let flux = band.iter().sum::<f32>() / n;
    // Relative to the band's largest rise: noise lifts many bins about
    // equally, a note's harmonics only a few.
    let top = band.iter().copied().fold(0.0f32, f32::max);
    let spread = if top > SPREAD_MIN_RISE {
        band.iter().filter(|&&r| r > SPREAD_SHARE * top).count() as f32 / n
    } else {
        0.0
    };
    (flux, spread)
}

/// Median of `values` and their median absolute deviation scaled to a
/// standard deviation (×1.4826), robust to the outliers that hits are.
/// `scratch` is reused to avoid allocating; (0, 0) when empty.
pub(super) fn median_mad(values: &[f32], scratch: &mut Vec<f32>) -> (f32, f32) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    scratch.clear();
    scratch.extend_from_slice(values);
    let mid = values.len() / 2;
    let median = *scratch.select_nth_unstable_by(mid, f32::total_cmp).1;
    for v in scratch.iter_mut() {
        *v = (*v - median).abs();
    }
    (median, 1.4826 * *scratch.select_nth_unstable_by(mid, f32::total_cmp).1)
}

/// The pulse after a hit of `accent` (0..1): 0.4 + 0.6 · accent, but always
/// at least [`HIT_JUMP`] above the decaying pulse it replaces (up to 1), so
/// that every hit is a visible jump, also a soft hit right after a loud one.
/// Presets find hits by such jumps.
pub(super) fn pulse_at_hit(pulse: f32, accent: f32) -> f32 {
    (0.4 + 0.6 * accent.clamp(0.0, 1.0)).max((pulse + HIT_JUMP).min(1.0))
}

/// The least a pulse jumps at a hit (unless it is already near 1). At 30
/// frames a second a frame can land up to 33 ms after a hit, by when the
/// note pulse has decayed by a fifth: 0.5 keeps the jump between frames
/// above 0.3 for notes 125 ms apart.
pub(super) const HIT_JUMP: f32 = 0.5;
