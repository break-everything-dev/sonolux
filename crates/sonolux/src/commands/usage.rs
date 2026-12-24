//! `sonolux usage`: how much CPU time the visualizer used over the last
//! day and week, and on which visualizations (see [`sonolux_core::usage`]).
//!
//! The running visualizer answers with its history plus what it is using
//! now. Without one, the saved history file is read instead.

use std::fmt::Write as _;

use anyhow::{anyhow, Context, Result};
use sonolux_core::config::{Config, UsageConfig};
use sonolux_core::ipc::{Request, Response};
use sonolux_core::usage::view::{self, buckets, duration, percent, Bucket, Civil, Span, Totals};
use sonolux_core::usage::{clear_history, history_file, saved_report, UsageReport, OTHERS};

use super::control::{connect, request, sanitize, RemoteError};
use super::{config_path, ExitError, EXIT_NOT_RUNNING};
use crate::cli::{GlobalArgs, UsageArgs};
use crate::table::{printable, truncate};

/// Width of the bars in the tables.
const BAR: usize = 20;
/// Widest visualization name shown.
const NAME: usize = 24;

/// Run `sonolux usage`.
pub fn usage(global: &GlobalArgs, args: &UsageArgs) -> Result<()> {
    if args.clear {
        return clear(global);
    }
    let (report, note) = fetch(global)?;
    if global.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let now = report.at;
    print!("{}", format_usage(&report, note.as_deref(), args.hours, now, &view::local_offset));
    Ok(())
}

/// The report from the running visualizer, or the saved history with a note
/// saying why.
fn fetch(global: &GlobalArgs) -> Result<(UsageReport, Option<String>)> {
    let not_running =
        |e: &anyhow::Error| e.downcast_ref::<ExitError>().is_some_and(|x| x.code == EXIT_NOT_RUNNING);
    match connect(global) {
        Ok(mut client) => match request(&mut client, Request::Usage) {
            Ok(Response::Usage(report)) => Ok((*report, None)),
            Ok(_) => Err(anyhow!("unexpected reply from the daemon")),
            // A visualizer older than this command does not know the request.
            Err(e) if e.downcast_ref::<RemoteError>().is_some() => from_file(
                global,
                "The running visualizer is older than this command: showing the saved history.",
            ),
            Err(e) => Err(e),
        },
        Err(e) if not_running(&e) => from_file(global, "Sonolux is not running: showing the saved history."),
        Err(e) => Err(e),
    }
}

/// The history file to read: also when recording is switched off, for what
/// was saved before.
fn saved_file() -> std::path::PathBuf {
    history_file(&UsageConfig { history: true }).unwrap_or_else(sonolux_core::paths::usage_file)
}

fn from_file(global: &GlobalArgs, note: &str) -> Result<(UsageReport, Option<String>)> {
    let at =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let mut report = saved_report(&saved_file(), at)?;
    // A config file with a mistake is `config check`'s business.
    report.switched_off = Config::load(&config_path(global)).is_ok_and(|c| !c.usage.history);
    Ok((sanitize(report), Some(note.to_owned())))
}

/// `sonolux usage --clear`.
fn clear(global: &GlobalArgs) -> Result<()> {
    let path = saved_file();
    let found = clear_history(&path).with_context(|| format!("cannot delete {}", path.display()))?;
    if global.json {
        println!("{}", serde_json::json!({ "cleared": found, "path": path }));
    } else if !global.quiet {
        println!("{}", if found { "Deleted the usage history." } else { "There is no saved usage history." });
    }
    Ok(())
}

/// The report for people. `now` and `offset` (the local time zone at a Unix
/// time) are parameters so tests can fix them.
pub fn format_usage(
    report: &UsageReport,
    note: Option<&str>,
    hours: bool,
    now: i64,
    offset: &dyn Fn(i64) -> i64,
) -> String {
    let cpus = report.cpus.max(1);
    let mut out = String::new();
    if let Some(note) = note {
        let _ = writeln!(out, "{note}");
    }
    let mode = if report.software { ", software rendering" } else { "" };
    let _ = writeln!(out, "Sonolux CPU use ({cpus} CPUs{mode})");
    if let Some(cores) = report.now_cores {
        let share = cores / f64::from(cpus);
        let doing = if report.drawing { "drawing" } else { "not drawing" };
        let _ = writeln!(out, "Now: {cores:.2} cores, {} of the CPU, {doing}.", percent(share));
    }
    match (report.saved, report.switched_off) {
        (true, false) => {}
        // Not running, or saved before it was switched off.
        (true, true) => {
            let _ =
                writeln!(out, "The history is switched off (usage.history = false): nothing new is saved.");
            let _ = writeln!(out, "`sonolux usage --clear` deletes what was saved before.");
        }
        (false, true) => {
            let _ = writeln!(
                out,
                "The history is switched off (usage.history = false): this run only, not saved."
            );
        }
        (false, false) => {
            let _ = writeln!(out, "The history is not saved: it covers this run only.");
        }
    }

    let day = buckets(&report.slots, now, Span::Day, offset);
    let day_total = view::totals(&day);
    let _ = writeln!(out);
    let _ = writeln!(out, "{}", summary("Last 24 hours", &day_total, view::elapsed(&day), cpus));
    write_presets(&mut out, &day_total);

    if hours {
        let _ = writeln!(out);
        let _ = writeln!(out, "By hour");
        write_buckets(&mut out, &day, cpus, |b| {
            let c = Civil::from_local(b.local_start);
            format!("{:02}:00", c.hour)
        });
    }

    let week = buckets(&report.slots, now, Span::Week, offset);
    let week_total = view::totals(&week);
    let _ = writeln!(out);
    let _ = writeln!(out, "{}", summary("Last 7 days", &week_total, view::elapsed(&week), cpus));
    write_buckets(&mut out, &week, cpus, |b| {
        let c = Civil::from_local(b.local_start);
        format!("{} {:>2} {}", c.weekday_name(), c.day, c.month_name())
    });
    if week_total.software_secs > week_total.drawing_secs * 0.5 && week_total.drawing_secs > 0.0 {
        let _ = writeln!(out);
        let _ = writeln!(out, "Most of it was drawn with software rendering, on the CPU.");
        let _ = writeln!(out, "With render.gpu = \"auto\" the GPU draws instead, for far less CPU time;");
        let _ = writeln!(out, "a lower render.desktop_fps also helps.");
    }
    out
}

fn summary(title: &str, t: &Totals, secs: f64, cpus: u32) -> String {
    if t.running_secs <= 0.0 && t.cpu_secs <= 0.0 {
        return format!("{title}: nothing recorded.");
    }
    format!(
        "{title}: {} of CPU time, {} of the CPU on average; drew for {}.",
        duration(t.cpu_secs),
        percent(t.share_of(secs, cpus)),
        duration(t.drawing_secs)
    )
}

fn write_presets(out: &mut String, t: &Totals) {
    if t.cpu_secs <= 0.0 {
        return;
    }
    let mut rows: Vec<(String, f64)> = t
        .presets
        .iter()
        .map(|p| (if p.preset == OTHERS { "(others)".to_owned() } else { printable(&p.preset) }, p.cpu_secs))
        .collect();
    let idle = t.idle_cpu_secs();
    if idle > 0.5 {
        rows.push(("(not drawing)".to_owned(), idle));
    }
    let width = rows.iter().map(|(n, _)| n.chars().count().min(NAME)).max().unwrap_or(0);
    for (name, secs) in rows {
        let _ = writeln!(
            out,
            "  {:<width$}  {:>12}  {:>5}",
            truncate(&name, NAME),
            duration(secs),
            percent(secs / t.cpu_secs)
        );
    }
}

fn write_buckets(out: &mut String, list: &[Bucket], cpus: u32, label: impl Fn(&Bucket) -> String) {
    let shares: Vec<f64> = list.iter().map(|b| b.totals.share_of(b.elapsed_secs, cpus)).collect();
    let top = shares.iter().copied().fold(0.0_f64, f64::max);
    for (b, share) in list.iter().zip(&shares) {
        let cpu = if b.totals.cpu_secs > 0.0 { duration(b.totals.cpu_secs) } else { "-".to_owned() };
        let _ = writeln!(out, "  {}  {}  {:>12}  {:>5}", label(b), bar(*share, top), cpu, percent(*share));
    }
}

/// A horizontal bar of [`BAR`] cells, `value` relative to `top`, in
/// eighths of a cell.
fn bar(value: f64, top: f64) -> String {
    const PARTS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let eighths = if top > 0.0 { (value / top * (BAR * 8) as f64).round() as usize } else { 0 };
    let eighths = eighths.min(BAR * 8);
    let mut s = "█".repeat(eighths / 8);
    if eighths % 8 > 0 {
        s.push(PARTS[eighths % 8]);
    }
    let pad = BAR - s.chars().count();
    s.push_str(&" ".repeat(pad));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonolux_core::usage::{PresetShare, Sample, UsageHistory};

    /// 2026-12-19 10:00:00 UTC.
    const T0: i64 = 1_797_674_400;

    fn report() -> UsageReport {
        let mut h = UsageHistory::default();
        let presets = [
            PresetShare { preset: "bars".into(), weight: 3.0, frames: 30 },
            PresetShare { preset: "edge-glow".into(), weight: 1.0, frames: 30 },
        ];
        for hours in 0..30 {
            let end = (T0 - hours * 3600) as f64;
            h.record(&Sample {
                end,
                secs: 600.0,
                cpu_secs: 120.0,
                frames: 60,
                software: true,
                presets: &presets,
            });
            h.record(&Sample { end: end - 900.0, secs: 300.0, cpu_secs: 6.0, ..Sample::default() });
        }
        h.sort_presets();
        UsageReport {
            slots: h.slots,
            now_cores: Some(1.5),
            cpus: 8,
            software: true,
            drawing: true,
            saved: true,
            switched_off: false,
            at: T0,
        }
    }

    #[test]
    fn reads_like_a_report() {
        let text = format_usage(&report(), None, true, T0, &|_| 9 * 3600 + 1800);
        assert!(text.contains("Sonolux CPU use (8 CPUs, software rendering)"), "{text}");
        assert!(text.contains("Now: 1.50 cores, 19% of the CPU, drawing."), "{text}");
        assert!(text.contains("Last 24 hours: "), "{text}");
        assert!(text.contains("  bars "), "{text}");
        assert!(text.contains("(not drawing)"), "{text}");
        assert!(text.contains("By hour"), "{text}");
        assert!(text.contains("19:00"), "local hours: {text}");
        assert!(text.contains("Sat 19 Dec"), "{text}");
        assert!(text.contains("software rendering, on the CPU"), "{text}");
        // 24 hourly rows and 7 daily rows.
        assert_eq!(
            text.lines().filter(|l| l.starts_with("  ") && l.contains(':') && l.len() > 30).count(),
            24
        );
        assert_eq!(text.lines().filter(|l| l.contains(" Dec ") || l.contains(" Dec  ")).count(), 7);
    }

    #[test]
    fn empty_history_and_hostile_names() {
        let empty = UsageReport { cpus: 0, at: T0, ..UsageReport::default() };
        let text = format_usage(
            &empty,
            Some("Sonolux is not running: showing the saved history."),
            false,
            T0,
            &|_| 0,
        );
        assert!(text.starts_with("Sonolux is not running"), "{text}");
        assert!(text.contains("Last 24 hours: nothing recorded."), "{text}");
        assert!(text.contains("not saved"), "{text}");
        assert!(!text.contains("By hour"));

        let mut r = report();
        let evil = format!("\x1b]0;owned\x07{}", "x".repeat(500));
        r.slots.last_mut().unwrap().presets[0].preset = evil;
        let text = format_usage(&r, None, false, T0, &|_| 0);
        assert!(!text.contains('\x1b') && !text.contains('\x07'), "{text}");
        assert!(text.lines().all(|l| l.chars().count() < 120), "{text}");
    }

    #[test]
    fn bars_use_eighths() {
        assert_eq!(bar(0.0, 0.0).chars().count(), BAR);
        assert_eq!(bar(1.0, 1.0), "█".repeat(BAR));
        assert_eq!(bar(0.5, 1.0).trim_end(), "█".repeat(BAR / 2));
        assert_eq!(bar(1.0 / 160.0, 1.0).trim_end(), "▏");
        assert_eq!(bar(f64::NAN, 1.0).chars().count(), BAR);
        assert_eq!(bar(5.0, 1.0).chars().count(), BAR);
    }

    #[test]
    fn says_that_the_history_is_switched_off() {
        let off = UsageReport { switched_off: true, saved: false, ..report() };
        let text = format_usage(&off, None, false, T0, &|_| 0);
        assert!(text.contains("switched off (usage.history = false): this run only"), "{text}");
        let old = UsageReport { switched_off: true, ..report() };
        let text = format_usage(&old, None, false, T0, &|_| 0);
        assert!(text.contains("nothing new is saved") && text.contains("--clear"), "{text}");
    }
}
