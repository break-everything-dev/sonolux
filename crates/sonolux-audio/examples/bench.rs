//! Times `Analyzer::update` (and sample intake) on the synthetic song.
//!
//! ```text
//! cargo run -p sonolux-audio --example bench [-- --fft 4096 --fps 60 --secs 30]
//! ```
//! Numbers from the default `dev` profile (opt-level 1) are pessimistic;
//! add `--release` for production-like timings. Wall-clock times include
//! preemption on a busy machine; thread CPU time does not.

use std::time::{Duration, Instant};

use sonolux_audio::{Analyzer, SyntheticSong};
use sonolux_core::config::AnalysisConfig;

/// CPU time consumed by the calling thread.
fn thread_cpu() -> Duration {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid, writable timespec.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

fn main() {
    let mut fft_size = 4096usize;
    let mut fps = 60.0f32;
    let mut secs = 30.0f32;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let v = args.next().unwrap_or_default();
        match a.as_str() {
            "--fft" => fft_size = v.parse().unwrap_or(fft_size),
            "--fps" => fps = v.parse().unwrap_or(fps),
            "--secs" => secs = v.parse().unwrap_or(secs),
            _ => {
                eprintln!("usage: bench [--fft N] [--fps F] [--secs S]");
                return;
            }
        }
    }
    let rate = 48_000;
    let cfg = AnalysisConfig { fft_size, ..AnalysisConfig::default() };
    let mut analyzer = Analyzer::new(&cfg, rate);
    let mut song = SyntheticSong::new(rate);
    let per_tick = (rate as f32 / fps) as usize;
    let mut buf = vec![0.0f32; 2 * per_tick];
    let ticks = (secs * fps) as usize;
    let (mut push_time, mut update_time) = (Duration::ZERO, Duration::ZERO);
    let mut worst = Duration::ZERO;
    let mut times = Vec::with_capacity(ticks);
    let mut cpu_times = Vec::with_capacity(ticks);
    for _ in 0..ticks {
        song.fill(&mut buf);
        let t0 = Instant::now();
        analyzer.push_interleaved(&buf, 2);
        let t1 = Instant::now();
        let c1 = thread_cpu();
        analyzer.update(1.0 / fps);
        let c2 = thread_cpu();
        let t2 = Instant::now();
        cpu_times.push((c2 - c1).as_secs_f64() * 1e6);
        push_time += t1 - t0;
        update_time += t2 - t1;
        worst = worst.max(t2 - t1);
        times.push((t2 - t1).as_secs_f64() * 1e6);
    }
    times.sort_by(f64::total_cmp);
    cpu_times.sort_by(f64::total_cmp);
    let n = ticks as f64;
    println!(
        "fft {fft_size}, {fps} fps, {ticks} ticks: update mean {:.1} us, median {:.1} us, p99 {:.1} us, max {:.1} us; \
         push (sample intake incl. onset FFTs) mean {:.1} us/tick",
        update_time.as_secs_f64() * 1e6 / n,
        times[ticks / 2],
        times[(ticks * 99) / 100],
        worst.as_secs_f64() * 1e6,
        push_time.as_secs_f64() * 1e6 / n,
    );
    println!(
        "update thread CPU time: mean {:.1} us, median {:.1} us, p99 {:.1} us, max {:.1} us",
        cpu_times.iter().sum::<f64>() / n,
        cpu_times[ticks / 2],
        cpu_times[(ticks * 99) / 100],
        cpu_times[ticks - 1]
    );
    println!(
        "analysis CPU at {fps} fps: {:.2} % of one core",
        (push_time + update_time).as_secs_f64() / secs as f64 * 100.0
    );
}
