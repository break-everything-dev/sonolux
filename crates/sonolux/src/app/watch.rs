//! `--watch`: poll user preset directories and reload when files change.
//!
//! Polling once a second is simple, portable and cheap for a few dozen small
//! files; it avoids an inotify dependency for a developer feature.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use super::{AppEvent, EventSink};

/// Poll interval.
const INTERVAL: Duration = Duration::from_secs(1);
/// Directory depth scanned (presets/<id>/<file>, presets/_lib/<file>).
const MAX_DEPTH: usize = 3;

/// Stops the watcher thread when dropped.
#[derive(Debug)]
pub struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

/// A hash over every file's path, size and modification time.
pub fn fingerprint(dirs: &[PathBuf]) -> u64 {
    fn walk(dir: &Path, depth: usize, h: &mut DefaultHasher) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        for path in paths {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            path.hash(h);
            if meta.is_dir() {
                if depth < MAX_DEPTH {
                    walk(&path, depth + 1, h);
                }
            } else {
                meta.len().hash(h);
                meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).hash(h);
            }
        }
    }
    let mut h = DefaultHasher::new();
    for d in dirs {
        walk(d, 1, &mut h);
    }
    h.finish()
}

/// Start polling `dirs`; sends [`AppEvent::PresetsChanged`] on changes.
pub fn spawn(dirs: Vec<PathBuf>, sink: EventSink) -> std::io::Result<Watcher> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let thread = std::thread::Builder::new().name("preset-watch".into()).spawn(move || {
        let mut last = fingerprint(&dirs);
        while !flag.load(Ordering::Relaxed) {
            std::thread::park_timeout(INTERVAL);
            if flag.load(Ordering::Relaxed) {
                break;
            }
            let now = fingerprint(&dirs);
            if now != last {
                last = now;
                tracing::info!("preset files changed; reloading");
                if !sink(AppEvent::PresetsChanged) {
                    break;
                }
            }
        }
    })?;
    tracing::info!("watching preset directories for changes");
    Ok(Watcher { stop, thread: Some(thread) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_changes_with_files() {
        let dir = std::env::temp_dir().join(format!("sonolux-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dirs = vec![dir.clone()];
        let empty = fingerprint(&dirs);
        std::fs::create_dir_all(dir.join("demo")).unwrap();
        std::fs::write(dir.join("demo/main.frag"), "a").unwrap();
        let one = fingerprint(&dirs);
        assert_ne!(empty, one);
        assert_eq!(one, fingerprint(&dirs));
        std::fs::write(dir.join("demo/main.frag"), "ab").unwrap();
        assert_ne!(one, fingerprint(&dirs));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
