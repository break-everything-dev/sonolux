//! What the Usage page shows, computed from a [`UsageReport`] without any
//! drawing, so it can be tested: the bars of the chart, the visualizations
//! they are split into, and the figures above them.

use sonolux_core::usage::view::{self, buckets, Bucket, Civil, Span, Totals};
use sonolux_core::usage::{UsageReport, OTHERS};

/// Visualizations with a colour of their own; the rest share one.
pub const NAMED_SERIES: usize = 3;

/// One coloured part of the chart and one row of the breakdown.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// What it is.
    pub kind: SeriesKind,
    /// Preset id, for [`SeriesKind::Preset`].
    pub id: Option<String>,
    /// Display name.
    pub name: String,
    /// CPU time over the period, seconds.
    pub cpu_secs: f64,
    /// Share of the period's CPU time, 0..=1.
    pub share: f64,
}

/// Which series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeriesKind {
    /// One of the [`NAMED_SERIES`] largest visualizations (index = colour).
    Preset(usize),
    /// All other visualizations.
    Others,
    /// CPU time while nothing was drawn (waiting for sound, paused).
    Idle,
}

/// One bar of the chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// The hour or day.
    pub bucket: Bucket,
    /// Average share of the processor over the bar's elapsed time, 0..=1.
    pub share: f64,
    /// That share split by series (same order as [`Model::series`]).
    pub parts: Vec<f64>,
    /// Axis label ("06:00", "Sat"), if this bar gets one.
    pub label: Option<String>,
    /// Tooltip title ("15:00–16:00", "Saturday 19 Dec").
    pub title: String,
    /// The current, unfinished hour or day.
    pub current: bool,
}

/// Everything the page shows for one period.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// The period.
    pub span: Span,
    /// Bars, oldest first.
    pub bars: Vec<Bar>,
    /// Series: the largest visualizations, others, then idle.
    pub series: Vec<Series>,
    /// Sums over the period.
    pub totals: Totals,
    /// Average share of the processor over the period, 0..=1.
    pub average: f64,
    /// Top of the chart's scale, a round share (0.01 = 1%).
    pub scale: f64,
    /// Logical CPUs.
    pub cpus: u32,
}

impl Model {
    /// Build the model. `name` turns preset ids into display names; `offset`
    /// is the local time zone at a Unix time.
    pub fn new(
        report: &UsageReport,
        span: Span,
        name: &dyn Fn(&str) -> String,
        offset: &dyn Fn(i64) -> i64,
    ) -> Self {
        let cpus = report.cpus.max(1);
        let list = buckets(&report.slots, report.at, span, offset);
        let totals = view::totals(&list);
        let average = totals.share_of(view::elapsed(&list), cpus);
        let series = series(&totals, name);
        let last = list.len().saturating_sub(1);
        let bars: Vec<Bar> = list
            .into_iter()
            .enumerate()
            .map(|(i, bucket)| bar(bucket, span, &series, cpus, i == last))
            .collect();
        let top = bars.iter().map(|b| b.share).fold(0.0, f64::max);
        Self { span, bars, series, totals, average, scale: nice_scale(top), cpus }
    }

    /// Whether anything was recorded in the period.
    pub fn is_empty(&self) -> bool {
        self.totals.running_secs <= 0.0 && self.totals.cpu_secs <= 0.0
    }

    /// Share of drawing time done with software rendering, 0..=1.
    pub fn software_share(&self) -> f64 {
        if self.totals.drawing_secs > 0.0 {
            (self.totals.software_secs / self.totals.drawing_secs).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

fn series(totals: &Totals, name: &dyn Fn(&str) -> String) -> Vec<Series> {
    let total = totals.cpu_secs.max(f64::MIN_POSITIVE);
    let mut out: Vec<Series> = Vec::new();
    let mut others = 0.0;
    // `totals.presets` is sorted largest first, "others" last.
    for p in &totals.presets {
        if p.preset != OTHERS && out.len() < NAMED_SERIES {
            out.push(Series {
                kind: SeriesKind::Preset(out.len()),
                id: Some(p.preset.clone()),
                name: name(&p.preset),
                cpu_secs: p.cpu_secs,
                share: p.cpu_secs / total,
            });
        } else {
            others += p.cpu_secs;
        }
    }
    if others > 0.0 {
        out.push(Series {
            kind: SeriesKind::Others,
            id: None,
            name: "Other visualizations".into(),
            cpu_secs: others,
            share: others / total,
        });
    }
    let idle = totals.idle_cpu_secs();
    if idle > 0.0 {
        out.push(Series {
            kind: SeriesKind::Idle,
            id: None,
            name: "Not drawing".into(),
            cpu_secs: idle,
            share: idle / total,
        });
    }
    out
}

fn bar(bucket: Bucket, span: Span, series: &[Series], cpus: u32, current: bool) -> Bar {
    let t = &bucket.totals;
    let share = t.share_of(bucket.elapsed_secs, cpus);
    // Per series, as a share of the processor like `share`.
    let scale = if t.cpu_secs > 0.0 { share / t.cpu_secs } else { 0.0 };
    let mut parts = vec![0.0; series.len()];
    let mut others = 0.0;
    for p in &t.presets {
        match series.iter().position(|s| s.id.as_deref() == Some(p.preset.as_str())) {
            Some(i) => parts[i] += p.cpu_secs * scale,
            None => others += p.cpu_secs * scale,
        }
    }
    if let Some(i) = series.iter().position(|s| s.kind == SeriesKind::Others) {
        parts[i] += others;
    }
    if let Some(i) = series.iter().position(|s| s.kind == SeriesKind::Idle) {
        parts[i] += t.idle_cpu_secs() * scale;
    }
    let civil = Civil::from_local(bucket.local_start);
    let (label, title) = match span {
        Span::Day => {
            let label = civil.hour.is_multiple_of(6).then(|| format!("{:02}:00", civil.hour));
            let end = (civil.hour + 1) % 24;
            let title = if current {
                format!("{:02}:00 to now", civil.hour)
            } else {
                format!("{:02}:00\u{2013}{end:02}:00", civil.hour)
            };
            (label, title)
        }
        Span::Week => {
            let label = Some(if current { "Today".to_owned() } else { civil.weekday_name().to_owned() });
            let title = format!("{} {} {}", civil.weekday_name(), civil.day, civil.month_name());
            (label, title)
        }
    };
    Bar { bucket, share, parts, label, title, current }
}

/// A round top for the chart's scale: 1%, 2%, 5%, 10%, 20%, 50% or 100%.
pub fn nice_scale(top: f64) -> f64 {
    const STEPS: [f64; 7] = [0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0];
    STEPS.into_iter().find(|s| *s >= top * 1.05).unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::usage::{PresetShare, Sample, UsageHistory};

    /// 2026-12-19 10:00:00 UTC, a Saturday.
    const T0: i64 = 1_797_674_400;

    fn report() -> UsageReport {
        let mut h = UsageHistory::default();
        let presets: Vec<PresetShare> = ["bars", "edge-glow", "wave", "aurora", "nebula"]
            .iter()
            .enumerate()
            .map(|(i, p)| PresetShare { preset: (*p).into(), weight: 5.0 - i as f64, frames: 10 })
            .collect();
        // Two hours of drawing, with some idle time in between.
        h.record(&Sample {
            end: (T0 - 1800) as f64,
            secs: 3600.0,
            cpu_secs: 600.0,
            frames: 50,
            software: true,
            presets: &presets,
        });
        h.record(&Sample { end: (T0 - 600) as f64, secs: 600.0, cpu_secs: 30.0, ..Sample::default() });
        h.sort_presets();
        UsageReport { slots: h.slots, cpus: 4, at: T0 + 600, saved: true, ..UsageReport::default() }
    }

    fn names(id: &str) -> String {
        match id {
            "bars" => "Bars".into(),
            "edge-glow" => "Edge Glow".into(),
            other => other.to_owned(),
        }
    }

    #[test]
    fn day_model_splits_bars_by_visualization() {
        let m = Model::new(&report(), Span::Day, &names, &|_| 0);
        assert_eq!(m.bars.len(), 24);
        assert!(m.bars[23].current && m.bars[23].title == "10:00 to now");
        assert_eq!(m.bars[22].title, "09:00\u{2013}10:00");
        assert_eq!(
            m.bars.iter().filter_map(|b| b.label.as_deref()).collect::<Vec<_>>(),
            ["12:00", "18:00", "00:00", "06:00"]
        );
        let kinds: Vec<&SeriesKind> = m.series.iter().map(|s| &s.kind).collect();
        assert_eq!(
            kinds,
            [
                &SeriesKind::Preset(0),
                &SeriesKind::Preset(1),
                &SeriesKind::Preset(2),
                &SeriesKind::Others,
                &SeriesKind::Idle
            ]
        );
        assert_eq!((m.series[0].name.as_str(), m.series[1].name.as_str()), ("Bars", "Edge Glow"));
        let shares: f64 = m.series.iter().map(|s| s.share).sum();
        assert!((shares - 1.0).abs() < 1e-9);
        // Parts add up to the bar.
        for b in &m.bars {
            let sum: f64 = b.parts.iter().sum();
            assert!((sum - b.share).abs() < 1e-9, "{} {sum} {}", b.title, b.share);
            assert!(b.share <= m.scale);
        }
        assert_eq!(m.software_share(), 1.0);
        assert!(m.average > 0.0 && m.average < 1.0);
        assert!(!m.is_empty());
    }

    #[test]
    fn week_model_and_empty_history() {
        let m = Model::new(&report(), Span::Week, &names, &|_| 3600);
        assert_eq!(m.bars.len(), 7);
        assert_eq!(m.bars[6].label.as_deref(), Some("Today"));
        assert_eq!(m.bars[6].title, "Sat 19 Dec");
        assert_eq!(m.bars[5].label.as_deref(), Some("Fri"));

        let empty = UsageReport { at: T0, ..UsageReport::default() };
        let m = Model::new(&empty, Span::Week, &names, &|_| 0);
        assert!(m.is_empty() && m.series.is_empty());
        assert_eq!(m.scale, 0.01);
        assert!(m.bars.iter().all(|b| b.share == 0.0 && b.parts.is_empty()));
    }

    #[test]
    fn scales_are_round() {
        assert_eq!(nice_scale(0.0), 0.01);
        assert_eq!(nice_scale(0.004), 0.01);
        assert_eq!(nice_scale(0.012), 0.02);
        assert_eq!(nice_scale(0.3), 0.5);
        assert_eq!(nice_scale(0.99), 1.0);
        assert_eq!(nice_scale(5.0), 1.0);
        assert_eq!(nice_scale(f64::NAN), 1.0);
    }
}
