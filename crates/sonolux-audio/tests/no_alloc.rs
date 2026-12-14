//! `Analyzer::push_interleaved` and `Analyzer::update` must not allocate.
//!
//! A counting global allocator records allocations made by this thread while
//! the analyzer processes a few seconds of music.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use sonolux_audio::{Analyzer, SyntheticSong};
use sonolux_core::config::AnalysisConfig;

struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards to the system allocator unchanged; only counts calls.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            COUNT.with(|c| c.set(c.get() + 1));
        }
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            COUNT.with(|c| c.set(c.get() + 1));
        }
        // SAFETY: same contract as the caller's.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn analysis_hot_path_does_not_allocate() {
    let rate = 48_000;
    let mut analyzer = Analyzer::new(&AnalysisConfig::default(), rate);
    let mut song = SyntheticSong::new(rate);
    let mut buf = vec![0.0f32; 2 * 800];
    // Warm up (first tempo estimate, etc.), then count over 20 s of music
    // covering the groove, breakdown and build-up of the synthetic song.
    for _ in 0..600 {
        song.fill(&mut buf);
        analyzer.push_interleaved(&buf, 2);
        analyzer.update(1.0 / 60.0);
    }
    COUNTING.with(|c| c.set(true));
    for _ in 0..1200 {
        song.fill(&mut buf);
        analyzer.push_interleaved(&buf, 2);
        analyzer.update(1.0 / 60.0);
    }
    COUNTING.with(|c| c.set(false));
    let n = COUNT.with(Cell::get);
    assert!(analyzer.frame().features.beat_count > 10);
    assert_eq!(n, 0, "{n} allocations in the analysis hot path");
}
