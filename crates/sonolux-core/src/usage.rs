//! How much CPU time the visualizer used, when, and on which visualization.
//!
//! Each visualizer process (the daemon, `sonolux run`, a full-screen window)
//! records its own CPU time, all threads included, from the kernel's
//! per-process clock. Time is kept in 15-minute [`UsageSlot`]s of UTC time
//! for [`KEEP_DAYS`] days, in `$XDG_STATE_HOME/sonolux/usage.json`
//! ([`crate::paths::usage_file`]). Fifteen minutes divides every time zone's
//! offset from UTC, so [`view`] can group slots into local hours and days.
//!
//! Which visualization used the time is an estimate: each sample's CPU time
//! is shared among the visualizations drawn during it, by pixels drawn with
//! software rendering (where the cost follows the pixels) and by frames on
//! the GPU (where the CPU's part is mostly per frame).
//!
//! The file is untrusted input: [`UsageHistory::from_json`] keeps what it can
//! use, drops slots it cannot, and bounds every value and the file's size.

pub mod view;

use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Length of a slot, seconds.
pub const SLOT_SECS: i64 = 900;
/// Days of history kept: enough for "the last 7 days" in any time zone.
pub const KEEP_DAYS: i64 = 8;
/// Most slots a history holds.
pub const MAX_SLOTS: usize = (KEEP_DAYS * 86_400 / SLOT_SECS) as usize + 4;
/// Most visualizations recorded per slot; the rest are summed as [`OTHERS`].
pub const MAX_PRESETS: usize = 32;
/// Longest preset id kept (longer ids are cut).
pub const MAX_PRESET_ID: usize = 128;
/// Largest history file read.
pub const MAX_FILE_BYTES: u64 = 4 << 20;
/// Preset id under which visualizations beyond [`MAX_PRESETS`] are summed.
pub const OTHERS: &str = "(others)";
/// Version of the file format.
const FORMAT: u32 = 1;
/// Upper bound for one slot's seconds-type values: many processes on many
/// cores. Anything above is nonsense from a damaged or hostile file.
const MAX_SLOT_VALUE: f64 = SLOT_SECS as f64 * 4096.0;
/// Upper bound for frame counts per slot.
const MAX_FRAMES: u64 = 1 << 40;

/// One 15-minute slot of resource use.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageSlot {
    /// Start, Unix seconds (a multiple of [`SLOT_SECS`]).
    pub start: i64,
    /// CPU time of the visualizer, all threads, seconds.
    pub cpu_secs: f64,
    /// Seconds a visualizer was running (summed over processes).
    pub running_secs: f64,
    /// Seconds it was drawing, rather than idle in silence or paused.
    pub drawing_secs: f64,
    /// Of `drawing_secs`, seconds drawn with software rendering (on the CPU).
    pub software_secs: f64,
    /// Frames drawn, all surfaces.
    pub frames: u64,
    /// Estimated CPU time by visualization, largest first after
    /// [`UsageHistory::sort_presets`].
    pub presets: Vec<PresetUse>,
}

/// CPU time spent on one visualization.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PresetUse {
    /// Preset id, or [`OTHERS`].
    pub preset: String,
    /// Estimated CPU time, seconds.
    pub cpu_secs: f64,
    /// Frames drawn.
    pub frames: u64,
}

/// One visualization's part of a [`Sample`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PresetShare {
    /// Preset id.
    pub preset: String,
    /// Relative weight: pixels (software rendering) or frames (GPU).
    pub weight: f64,
    /// Frames drawn.
    pub frames: u64,
}

/// What a process measured between two moments.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sample<'a> {
    /// End, Unix seconds.
    pub end: f64,
    /// Length, seconds of monotonic time (a suspended computer does not count).
    pub secs: f64,
    /// CPU time used, seconds.
    pub cpu_secs: f64,
    /// Frames drawn.
    pub frames: u64,
    /// Drawn with software rendering.
    pub software: bool,
    /// The visualizations drawn; their weights share `cpu_secs`.
    pub presets: &'a [PresetShare],
}

/// Recorded slots, in time order, at most one per start.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct UsageHistory {
    /// The slots.
    pub slots: Vec<UsageSlot>,
}

/// Reply to [`crate::ipc::Request::Usage`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageReport {
    /// Recorded slots, oldest first, up to the current one.
    pub slots: Vec<UsageSlot>,
    /// CPU in use over the last few seconds, in cores (1.0 = one core busy).
    pub now_cores: Option<f64>,
    /// Logical CPUs available to the visualizer.
    pub cpus: u32,
    /// The visualizer draws with software rendering (on the CPU).
    pub software: bool,
    /// It is drawing right now (not idle in silence, not paused).
    pub drawing: bool,
    /// The history is saved (`false`: only this run, kept in memory).
    pub saved: bool,
    /// It is not saved because the config file says so (`usage.history`).
    pub switched_off: bool,
    /// When the report was made, Unix seconds.
    pub at: i64,
}

/// Where the history is kept: nowhere if `usage.history` is off, else the
/// file `SONOLUX_USAGE_FILE` names (empty: nowhere), else
/// [`crate::paths::usage_file`].
pub fn history_file(config: &crate::config::UsageConfig) -> Option<PathBuf> {
    if !config.history {
        return None;
    }
    match std::env::var_os("SONOLUX_USAGE_FILE") {
        Some(p) if p.is_empty() => None,
        Some(p) => Some(PathBuf::from(p)),
        None => Some(crate::paths::usage_file()),
    }
}

/// The report for a history file when no visualizer is there to ask. `at` is
/// the current Unix time. A missing file is an empty history.
pub fn saved_report(path: &Path, at: i64) -> Result<UsageReport, UsageFileError> {
    let (mut history, _) = UsageHistory::load(path)?;
    history.prune(at);
    history.sort_presets();
    Ok(UsageReport {
        slots: history.slots,
        cpus: std::thread::available_parallelism().map_or(1, |n| u32::try_from(n.get()).unwrap_or(u32::MAX)),
        saved: true,
        at,
        ..UsageReport::default()
    })
}

/// Delete the saved history: the file, and a damaged one set aside earlier.
/// Returns whether there was one.
pub fn clear_history(path: &Path) -> std::io::Result<bool> {
    let mut found = false;
    for p in [path.to_owned(), path.with_extension("json.bad"), path.with_extension("lock")] {
        match std::fs::remove_file(&p) {
            Ok(()) => found |= p != path.with_extension("lock"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

/// A history file that could not be read at all.
#[derive(Debug, thiserror::Error)]
pub enum UsageFileError {
    /// Reading failed.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// Why.
        source: std::io::Error,
    },
    /// Not a history file.
    #[error("{path} is not a usage history: {message}")]
    Format {
        /// The file.
        path: String,
        /// Why.
        message: String,
    },
}

/// The file as stored: slots are read one by one, so one bad slot does not
/// lose the rest.
#[derive(Deserialize)]
struct RawFile {
    #[serde(default)]
    version: Option<u32>,
    #[serde(default)]
    slots: Vec<serde_json::Value>,
}

#[derive(Serialize)]
struct FileOut<'a> {
    version: u32,
    slot_secs: i64,
    slots: &'a [UsageSlot],
}

/// Start of the slot holding Unix time `t`.
pub fn slot_start(t: f64) -> i64 {
    let t = if t.is_finite() { t.clamp(i64::MIN as f64 / 2.0, i64::MAX as f64 / 2.0) } else { 0.0 };
    (t / SLOT_SECS as f64).floor() as i64 * SLOT_SECS
}

fn nonneg(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        0.0
    }
}

impl UsageHistory {
    /// Parse a history file, leniently: slots that are not valid are
    /// dropped, values are bounded, duplicates merged. Fails only when the
    /// text is not a history file at all. Returns the history and how many
    /// slots were dropped.
    pub fn from_json(text: &str) -> Result<(Self, usize), String> {
        let raw: RawFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if raw.version.is_some_and(|v| v != FORMAT) {
            return Err(format!("unknown format version {}", raw.version.unwrap_or_default()));
        }
        let mut history = Self::default();
        let mut dropped = 0;
        let total = raw.slots.len();
        // Only the newest slots can be kept anyway.
        for value in raw.slots.into_iter().skip(total.saturating_sub(MAX_SLOTS * 2)) {
            match serde_json::from_value::<UsageSlot>(value) {
                Ok(slot) if slot.start % SLOT_SECS == 0 => history.add_slot(&sanitized(slot)),
                _ => dropped += 1,
            }
        }
        dropped += total.saturating_sub(MAX_SLOTS * 2);
        history.trim();
        Ok((history, dropped))
    }

    /// Read a history file. A missing file is an empty history.
    pub fn load(path: &Path) -> Result<(Self, usize), UsageFileError> {
        let shown = path.display().to_string();
        let file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Self::default(), 0)),
            Err(source) => return Err(UsageFileError::Io { path: shown, source }),
        };
        let mut text = String::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|source| UsageFileError::Io { path: shown.clone(), source })?;
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(UsageFileError::Format {
                path: shown,
                message: format!("larger than {} MiB", MAX_FILE_BYTES >> 20),
            });
        }
        Self::from_json(&text).map_err(|message| UsageFileError::Format { path: shown, message })
    }

    /// The file text.
    pub fn to_json(&self) -> String {
        let out = FileOut { version: FORMAT, slot_secs: SLOT_SECS, slots: &self.slots };
        // Plain data (strings and finite numbers): serialising cannot fail.
        serde_json::to_string(&out).unwrap_or_default()
    }

    /// Add what `sample` measured, split across the slots it spans.
    pub fn record(&mut self, sample: &Sample<'_>) {
        if !sample.end.is_finite() {
            return;
        }
        let secs = nonneg(sample.secs).min((KEEP_DAYS * 86_400) as f64);
        let cpu = nonneg(sample.cpu_secs);
        let total_weight: f64 = sample.presets.iter().map(|p| nonneg(p.weight)).sum();
        let mut t = sample.end - secs;
        loop {
            let start = slot_start(t);
            let upto = ((start + SLOT_SECS) as f64).min(sample.end);
            let last = upto >= sample.end || upto <= t;
            let length = (upto - t).max(0.0);
            let part = if secs > 0.0 { length / secs } else { 1.0 };
            let slot = self.slot_mut(start);
            slot.cpu_secs += cpu * part;
            slot.running_secs += length;
            if sample.frames > 0 {
                slot.drawing_secs += length;
                if sample.software {
                    slot.software_secs += length;
                }
            }
            if last {
                slot.frames = slot.frames.saturating_add(sample.frames);
            }
            for p in sample.presets {
                let share =
                    if total_weight > 0.0 { cpu * part * nonneg(p.weight) / total_weight } else { 0.0 };
                let frames = if last { p.frames } else { 0 };
                add_preset(&mut slot.presets, &p.preset, share, frames);
            }
            if last {
                break;
            }
            t = upto;
        }
        self.trim();
    }

    /// Add every slot of `other` to this history.
    pub fn merge(&mut self, other: &UsageHistory) {
        for slot in &other.slots {
            self.add_slot(slot);
        }
        self.trim();
    }

    /// Drop slots older than [`KEEP_DAYS`] days before `now`, or more than a
    /// day after it (a clock that was wrong).
    pub fn prune(&mut self, now: i64) {
        let oldest = now.saturating_sub(KEEP_DAYS * 86_400);
        let newest = now.saturating_add(86_400);
        self.slots.retain(|s| s.start >= oldest && s.start <= newest);
    }

    /// Order each slot's visualizations by CPU time, largest first.
    pub fn sort_presets(&mut self) {
        for slot in &mut self.slots {
            slot.presets
                .sort_by(|a, b| b.cpu_secs.total_cmp(&a.cpu_secs).then_with(|| a.preset.cmp(&b.preset)));
        }
    }

    /// Whether nothing is recorded.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    fn add_slot(&mut self, from: &UsageSlot) {
        let slot = self.slot_mut(from.start);
        slot.cpu_secs = (slot.cpu_secs + from.cpu_secs).min(MAX_SLOT_VALUE);
        slot.running_secs = (slot.running_secs + from.running_secs).min(MAX_SLOT_VALUE);
        slot.drawing_secs = (slot.drawing_secs + from.drawing_secs).min(MAX_SLOT_VALUE);
        slot.software_secs = (slot.software_secs + from.software_secs).min(MAX_SLOT_VALUE);
        slot.frames = slot.frames.saturating_add(from.frames).min(MAX_FRAMES);
        for p in &from.presets {
            add_preset(&mut slot.presets, &p.preset, p.cpu_secs, p.frames);
        }
    }

    fn slot_mut(&mut self, start: i64) -> &mut UsageSlot {
        let i = match self.slots.binary_search_by_key(&start, |s| s.start) {
            Ok(i) => i,
            Err(i) => {
                self.slots.insert(i, UsageSlot { start, ..UsageSlot::default() });
                i
            }
        };
        &mut self.slots[i]
    }

    /// Keep at most [`MAX_SLOTS`], the newest.
    fn trim(&mut self) {
        let extra = self.slots.len().saturating_sub(MAX_SLOTS);
        self.slots.drain(..extra);
    }
}

fn add_preset(list: &mut Vec<PresetUse>, preset: &str, cpu_secs: f64, frames: u64) {
    let preset = clip_id(preset);
    let at = match list.iter().position(|p| p.preset == preset) {
        Some(i) => i,
        None if list.len() + 1 < MAX_PRESETS => {
            list.push(PresetUse { preset: preset.to_owned(), ..PresetUse::default() });
            list.len() - 1
        }
        // Full: one entry is kept for the rest.
        None => match list.iter().position(|p| p.preset == OTHERS) {
            Some(i) => i,
            None => {
                list.push(PresetUse { preset: OTHERS.to_owned(), ..PresetUse::default() });
                list.len() - 1
            }
        },
    };
    let entry = &mut list[at];
    entry.cpu_secs = (entry.cpu_secs + nonneg(cpu_secs)).min(MAX_SLOT_VALUE);
    entry.frames = entry.frames.saturating_add(frames).min(MAX_FRAMES);
}

/// A preset id cut to [`MAX_PRESET_ID`] bytes on a character boundary;
/// empty ids count as [`OTHERS`].
fn clip_id(id: &str) -> &str {
    let id = id.trim();
    if id.is_empty() {
        return OTHERS;
    }
    let mut end = id.len().min(MAX_PRESET_ID);
    while !id.is_char_boundary(end) {
        end -= 1;
    }
    &id[..end]
}

/// A slot from a file with every value made finite, non-negative and bounded.
fn sanitized(slot: UsageSlot) -> UsageSlot {
    let bound = |v: f64| nonneg(v).min(MAX_SLOT_VALUE);
    let mut presets: Vec<PresetUse> = Vec::new();
    for p in slot.presets.into_iter().take(MAX_PRESETS * 4) {
        add_preset(&mut presets, &p.preset, bound(p.cpu_secs), p.frames.min(MAX_FRAMES));
    }
    UsageSlot {
        start: slot.start,
        cpu_secs: bound(slot.cpu_secs),
        running_secs: bound(slot.running_secs),
        drawing_secs: bound(slot.drawing_secs),
        software_secs: bound(slot.software_secs),
        frames: slot.frames.min(MAX_FRAMES),
        presets,
    }
}

#[cfg(test)]
mod tests;
