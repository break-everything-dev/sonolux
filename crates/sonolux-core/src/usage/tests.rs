use super::view::{buckets, duration, elapsed, percent, totals, Civil, Span};
use super::*;

/// 2026-12-19 10:00:00 UTC, a Saturday.
const T0: i64 = 1_797_674_400;

fn share(preset: &str, weight: f64, frames: u64) -> PresetShare {
    PresetShare { preset: preset.into(), weight, frames }
}

fn sample(end: i64, secs: f64, cpu: f64, presets: &[PresetShare]) -> Sample<'_> {
    let frames = presets.iter().map(|p| p.frames).sum();
    Sample { end: end as f64, secs, cpu_secs: cpu, frames, software: true, presets }
}

#[test]
fn a_sample_inside_one_slot() {
    let mut h = UsageHistory::default();
    let presets = [share("bars", 3.0, 30), share("edge-glow", 1.0, 30)];
    h.record(&sample(T0 + 100, 10.0, 8.0, &presets));
    assert_eq!(h.slots.len(), 1);
    let s = &h.slots[0];
    assert_eq!(s.start, T0);
    assert_eq!(
        (s.cpu_secs, s.running_secs, s.drawing_secs, s.software_secs, s.frames),
        (8.0, 10.0, 10.0, 10.0, 60)
    );
    assert_eq!(s.presets[0], PresetUse { preset: "bars".into(), cpu_secs: 6.0, frames: 30 });
    assert_eq!(s.presets[1], PresetUse { preset: "edge-glow".into(), cpu_secs: 2.0, frames: 30 });
}

#[test]
fn a_sample_across_slots_is_split_by_time() {
    let mut h = UsageHistory::default();
    // 20 s ending 5 s into a slot: 15 s before, 5 s after.
    let presets = [share("bars", 1.0, 40)];
    h.record(&sample(T0 + 5, 20.0, 4.0, &presets));
    assert_eq!(h.slots.iter().map(|s| s.start).collect::<Vec<_>>(), [T0 - SLOT_SECS, T0]);
    assert!((h.slots[0].cpu_secs - 3.0).abs() < 1e-9);
    assert!((h.slots[1].cpu_secs - 1.0).abs() < 1e-9);
    assert_eq!(h.slots[0].running_secs, 15.0);
    assert_eq!(h.slots[1].running_secs, 5.0);
    assert!((h.slots[0].presets[0].cpu_secs - 3.0).abs() < 1e-9);
    // Frames go to the slot the sample ends in.
    assert_eq!((h.slots[0].frames, h.slots[1].frames), (0, 40));
}

#[test]
fn idle_time_counts_as_running_not_drawing() {
    let mut h = UsageHistory::default();
    h.record(&Sample { end: T0 as f64 + 60.0, secs: 30.0, cpu_secs: 0.01, ..Sample::default() });
    let s = &h.slots[0];
    assert_eq!((s.running_secs, s.drawing_secs, s.software_secs, s.frames), (30.0, 0.0, 0.0, 0));
    assert!(s.presets.is_empty());
}

#[test]
fn hostile_samples_stay_bounded() {
    let mut h = UsageHistory::default();
    for (end, secs, cpu) in [
        (f64::NAN, 1.0, 1.0),
        (f64::INFINITY, 1.0, 1.0),
        (T0 as f64, f64::NAN, f64::NAN),
        (T0 as f64, -5.0, -5.0),
        (T0 as f64, 1e300, 1.0),
        (1e300, 10.0, 1.0),
        (-1e300, 10.0, 1.0),
    ] {
        h.record(&Sample { end, secs, cpu_secs: cpu, frames: 1, ..Sample::default() });
    }
    assert!(h.slots.len() <= MAX_SLOTS);
    for s in &h.slots {
        assert!(s.cpu_secs.is_finite() && s.cpu_secs >= 0.0);
        assert!(s.running_secs.is_finite() && s.running_secs >= 0.0);
    }
    // A sample longer than the history is cut to it.
    let mut h = UsageHistory::default();
    h.record(&Sample { end: T0 as f64, secs: 1e9, cpu_secs: 1.0, ..Sample::default() });
    assert!(h.slots.len() <= MAX_SLOTS);
}

#[test]
fn many_presets_fold_into_others_and_long_ids_are_cut() {
    let mut h = UsageHistory::default();
    let presets: Vec<PresetShare> = (0..100).map(|i| share(&format!("p{i}"), 1.0, 1)).collect();
    h.record(&sample(T0 + 1, 1.0, 100.0, &presets));
    let list = &h.slots[0].presets;
    assert_eq!(list.len(), MAX_PRESETS);
    let others = list.iter().find(|p| p.preset == OTHERS).unwrap();
    assert!((others.cpu_secs - 69.0).abs() < 1e-9, "{}", others.cpu_secs);
    let total: f64 = list.iter().map(|p| p.cpu_secs).sum();
    assert!((total - 100.0).abs() < 1e-9);

    let long = "é".repeat(200);
    h.record(&sample(T0 + 2, 1.0, 1.0, &[share(&long, 1.0, 1)]));
    assert!(h.slots[0].presets.iter().all(|p| p.preset.len() <= MAX_PRESET_ID));
}

#[test]
fn round_trip_and_merge() {
    let mut a = UsageHistory::default();
    a.record(&sample(T0 + 10, 10.0, 2.0, &[share("bars", 1.0, 10)]));
    let (b, dropped) = UsageHistory::from_json(&a.to_json()).unwrap();
    assert_eq!((b.clone(), dropped), (a.clone(), 0));
    let mut merged = a.clone();
    merged.merge(&b);
    assert_eq!(merged.slots.len(), 1);
    assert_eq!(merged.slots[0].cpu_secs, 4.0);
    assert_eq!(merged.slots[0].presets[0].frames, 20);
}

#[test]
fn prune_keeps_the_last_days() {
    let mut h = UsageHistory::default();
    for days in [0, 3, 7, 9, 30] {
        h.record(&sample(T0 - days * 86_400 + 1, 1.0, 1.0, &[]));
    }
    h.record(&sample(T0 + 3 * 86_400, 1.0, 1.0, &[]));
    h.prune(T0);
    let ages: Vec<i64> = h.slots.iter().map(|s| (T0 - s.start) / 86_400).collect();
    assert_eq!(ages, [7, 3, 0]);
}

#[test]
fn hostile_files_never_panic() {
    let ok = |text: &str| UsageHistory::from_json(text);
    assert!(ok("").is_err());
    assert!(ok("42").is_err());
    assert!(ok("\"slots\"").is_err());
    assert!(ok("{\"version\": 99, \"slots\": []}").is_err());
    assert_eq!(ok("{}").unwrap().0, UsageHistory::default());
    // Bad slots are dropped one by one; the good one stays.
    let text = format!(
        "{{\"slots\": [1, \"x\", {{\"start\": 7}}, {{\"start\": \"t\"}}, {{\"start\": 1e300}},\
          {{\"start\": {T0}, \"cpu_secs\": -1, \"running_secs\": 1e308, \"frames\": 18446744073709551615,\
            \"presets\": [{{\"preset\": \"\", \"cpu_secs\": \"NaN\"}}, {{\"preset\": \"bars\", \"cpu_secs\": 2}}]}}]}}"
    );
    let (h, dropped) = ok(&text).unwrap();
    assert_eq!(dropped, 6, "{h:?}");
    assert!(h.is_empty() || h.slots.len() == 1);

    let text = format!(
        "{{\"slots\": [{{\"start\": {T0}, \"cpu_secs\": -1, \"running_secs\": 1e308, \"frames\": 4,\
            \"presets\": [{{\"preset\": \"\", \"cpu_secs\": 1}}, {{\"preset\": \"bars\", \"cpu_secs\": 2}}]}}]}}"
    );
    let (h, dropped) = ok(&text).unwrap();
    assert_eq!(dropped, 0);
    let s = &h.slots[0];
    assert_eq!(s.cpu_secs, 0.0);
    assert!(s.running_secs <= SLOT_SECS as f64 * 4096.0);
    assert_eq!(s.presets.iter().map(|p| p.preset.as_str()).collect::<Vec<_>>(), [OTHERS, "bars"]);

    // A number JSON cannot hold makes the whole file unreadable.
    assert!(ok("{\"slots\": [{\"start\": 1e400}]}").is_err());

    // Deep nesting and long strings.
    let deep = format!("{{\"slots\": [{}{}]}}", "[".repeat(10_000), "]".repeat(10_000));
    assert!(ok(&deep).is_err());
    let long = format!(
        "{{\"slots\": [{{\"start\": {T0}, \"presets\": [{{\"preset\": \"{}\"}}]}}]}}",
        "a".repeat(1 << 20)
    );
    let (h, _) = ok(&long).unwrap();
    assert!(h.slots[0].presets[0].preset.len() <= MAX_PRESET_ID);

    // Far too many slots: only the newest are kept.
    let many: Vec<String> =
        (0..MAX_SLOTS as i64 * 3).map(|i| format!("{{\"start\": {}}}", T0 + i * SLOT_SECS)).collect();
    let (h, dropped) = ok(&format!("{{\"slots\": [{}]}}", many.join(","))).unwrap();
    assert_eq!(h.slots.len(), MAX_SLOTS);
    assert_eq!(dropped, MAX_SLOTS);
    assert_eq!(h.slots.last().unwrap().start, T0 + (MAX_SLOTS as i64 * 3 - 1) * SLOT_SECS);
}

#[test]
fn load_bounds_the_file_size() {
    let dir = std::env::temp_dir().join(format!("sonolux-usage-load-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("usage.json");
    assert_eq!(UsageHistory::load(&path).unwrap().0, UsageHistory::default(), "missing file");
    std::fs::write(&path, vec![b' '; MAX_FILE_BYTES as usize + 10]).unwrap();
    assert!(matches!(UsageHistory::load(&path), Err(UsageFileError::Format { .. })));
    std::fs::write(&path, "{\"slots\": []}").unwrap();
    assert!(UsageHistory::load(&path).unwrap().0.is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn buckets_follow_local_hours_in_half_hour_zones() {
    // India is UTC+5:30: a local hour spans two half-hours of UTC slots.
    let ist = |_: i64| 5 * 3600 + 1800;
    let mut h = UsageHistory::default();
    // 10:00-10:15 UTC is 15:30-15:45 IST; 10:30-10:45 UTC is 16:00-16:15 IST.
    h.record(&sample(T0 + 900, 900.0, 90.0, &[share("bars", 1.0, 1)]));
    h.record(&sample(T0 + 2700, 900.0, 30.0, &[share("bars", 1.0, 1)]));
    let now = T0 + 3000;
    let b = buckets(&h.slots, now, Span::Day, &ist);
    assert_eq!(b.len(), 24);
    let last = &b[23];
    assert_eq!(Civil::from_local(last.local_start).hour, 16);
    assert_eq!(last.totals.cpu_secs, 30.0);
    assert_eq!(Civil::from_local(b[22].local_start).hour, 15);
    assert_eq!(b[22].totals.cpu_secs, 90.0);
    // 10:50 UTC = 16:20 IST: 20 minutes of the current hour have passed.
    assert_eq!(last.elapsed_secs, 1200.0);
    let t = totals(&b);
    assert_eq!(t.cpu_secs, 120.0);
    assert_eq!(t.presets[0].cpu_secs, 120.0);
    assert!((elapsed(&b) - (23.0 * 3600.0 + 1200.0)).abs() < 1e-9);
}

#[test]
fn week_buckets_are_local_days() {
    let utc = |_: i64| 0;
    let mut h = UsageHistory::default();
    for days in 0..10 {
        h.record(&sample(T0 - days * 86_400 + 60, 60.0, 6.0, &[]));
    }
    let b = buckets(&h.slots, T0 + 60, Span::Week, &utc);
    assert_eq!(b.len(), 7);
    assert!(b.iter().all(|b| b.totals.cpu_secs == 6.0));
    let today = Civil::from_local(b[6].local_start);
    assert_eq!((today.year, today.month, today.day, today.weekday_name()), (2026, 12, 19, "Sat"));
    assert_eq!(Civil::from_local(b[0].local_start).weekday_name(), "Sun");
    // Idle CPU time is what no visualization accounts for.
    assert_eq!(totals(&b).idle_cpu_secs(), 42.0);
}

#[test]
fn civil_dates() {
    let c = Civil::from_local(0);
    assert_eq!((c.year, c.month, c.day, c.weekday_name(), c.hour), (1970, 1, 1, "Thu", 0));
    let c = Civil::from_local(951_782_400 + 13 * 3600 + 5 * 60); // 2000-02-29 13:05
    assert_eq!((c.year, c.month, c.day, c.hour, c.minute, c.month_name()), (2000, 2, 29, 13, 5, "Feb"));
    let c = Civil::from_local(-1);
    assert_eq!((c.year, c.month, c.day, c.hour, c.minute), (1969, 12, 31, 23, 59));
    // Extreme values do not panic.
    let _ = Civil::from_local(i64::MAX / 2);
    let _ = Civil::from_local(i64::MIN / 2);
}

#[test]
fn formatting_for_people() {
    assert_eq!(duration(0.0), "0 s");
    assert_eq!(duration(40.4), "40 s");
    assert_eq!(duration(12.0 * 60.0), "12 min");
    assert_eq!(duration(2.0 * 3600.0 + 5.0 * 60.0), "2 h 05 min");
    assert_eq!(duration(f64::NAN), "0 s");
    assert_eq!(duration(-5.0), "0 s");
    assert_eq!(percent(0.0), "0%");
    assert_eq!(percent(0.0004), "<0.1%");
    assert_eq!(percent(0.0712), "7.1%");
    assert_eq!(percent(0.25), "25%");
    assert_eq!(percent(f64::NAN), "0%");
    assert_eq!(view::Totals::default().share_of(0.0, 8), 0.0);
}

#[test]
fn local_offset_is_sane() {
    // Whatever zone the test machine is in, offsets are within a day.
    for t in [0, T0, -86_400, i64::MAX, i64::MIN] {
        assert!(super::view::local_offset(t).abs() <= 86_400);
    }
}
