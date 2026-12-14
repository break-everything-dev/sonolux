//! Broadcasting [`Event`]s to subscribed IPC clients.
//!
//! Each subscribed connection has a bounded queue drained by its own writer
//! thread, so publishing from the main (render) thread never blocks on a slow
//! client: if a client's queue is full the event is dropped for that client.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};

use sonolux_core::ipc::{Event, ServerMessage};

/// One encoded JSON line, shared between all subscribers.
pub type Line = Arc<[u8]>;

/// Encode a server message as a JSON line.
pub fn encode(msg: &ServerMessage) -> Line {
    let mut v = serde_json::to_vec(msg).unwrap_or_else(|e| {
        // Serialising our own plain data types cannot fail; keep the
        // connection alive with a diagnostic rather than panicking.
        tracing::error!("cannot encode IPC message: {e}");
        b"{}".to_vec()
    });
    v.push(b'\n');
    v.into()
}

#[derive(Debug)]
struct Subscriber {
    conn: u64,
    tx: SyncSender<Line>,
    levels: bool,
}

#[derive(Debug, Default)]
struct Inner {
    subscribers: Mutex<Vec<Subscriber>>,
    level_subscribers: AtomicUsize,
}

/// Fan-out of daemon events to IPC subscribers. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct EventBus {
    inner: Arc<Inner>,
}

impl EventBus {
    /// A bus with no subscribers.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Subscriber>> {
        // A panic while holding this lock leaves a plain Vec behind, which is
        // still consistent; keep serving rather than propagating the poison.
        self.inner.subscribers.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Register connection `conn`. Subscribing again updates the `levels` flag.
    pub fn subscribe(&self, conn: u64, tx: SyncSender<Line>, levels: bool) {
        let mut subs = self.lock();
        subs.retain(|s| s.conn != conn);
        subs.push(Subscriber { conn, tx, levels });
        self.recount(&subs);
    }

    /// Forget connection `conn` (no-op if it never subscribed).
    pub fn unsubscribe(&self, conn: u64) {
        let mut subs = self.lock();
        subs.retain(|s| s.conn != conn);
        self.recount(&subs);
    }

    /// Drop every subscriber (their writer threads then finish and exit).
    pub fn close(&self) {
        let mut subs = self.lock();
        subs.clear();
        self.recount(&subs);
    }

    fn recount(&self, subs: &[Subscriber]) {
        self.inner.level_subscribers.store(subs.iter().filter(|s| s.levels).count(), Ordering::Relaxed);
    }

    /// True if any client asked for audio levels (so the app can skip the work otherwise).
    pub fn wants_levels(&self) -> bool {
        self.inner.level_subscribers.load(Ordering::Relaxed) > 0
    }

    /// Number of subscribed connections.
    #[cfg(test)]
    pub fn subscriber_count(&self) -> usize {
        self.lock().len()
    }

    /// Send `event` to every subscriber (levels only to those who asked).
    pub fn publish(&self, event: Event) {
        let is_levels = matches!(event, Event::Levels { .. });
        let mut subs = self.lock();
        if subs.is_empty() || (is_levels && !subs.iter().any(|s| s.levels)) {
            return;
        }
        let line = encode(&ServerMessage::event(event));
        let before = subs.len();
        subs.retain(|s| {
            if is_levels && !s.levels {
                return true;
            }
            match s.tx.try_send(line.clone()) {
                Ok(()) => true,
                Err(TrySendError::Full(_)) => {
                    tracing::debug!("IPC subscriber {} is not keeping up; event dropped", s.conn);
                    true
                }
                Err(TrySendError::Disconnected(_)) => false,
            }
        });
        if subs.len() != before {
            self.recount(&subs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    fn levels() -> Event {
        Event::Levels { energy: 0.5, bass: 0.1, mid: 0.2, treble: 0.3, beat: 0.0 }
    }

    #[test]
    fn events_reach_subscribers_and_levels_only_when_asked() {
        let bus = EventBus::new();
        let (tx_a, rx_a) = sync_channel(8);
        let (tx_b, rx_b) = sync_channel(8);
        bus.subscribe(1, tx_a, false);
        assert!(!bus.wants_levels());
        bus.subscribe(2, tx_b, true);
        assert!(bus.wants_levels());

        bus.publish(Event::ConfigReloaded);
        bus.publish(levels());
        assert!(std::str::from_utf8(&rx_a.try_recv().unwrap()).unwrap().contains("config_reloaded"));
        assert!(rx_a.try_recv().is_err());
        assert!(std::str::from_utf8(&rx_b.try_recv().unwrap()).unwrap().contains("config_reloaded"));
        assert!(std::str::from_utf8(&rx_b.try_recv().unwrap()).unwrap().contains("levels"));
    }

    #[test]
    fn disconnected_subscribers_are_dropped() {
        let bus = EventBus::new();
        let (tx, rx) = sync_channel(1);
        bus.subscribe(1, tx, true);
        drop(rx);
        bus.publish(levels());
        assert_eq!(bus.subscriber_count(), 0);
        assert!(!bus.wants_levels());
    }

    #[test]
    fn full_queues_do_not_block() {
        let bus = EventBus::new();
        let (tx, rx) = sync_channel(1);
        bus.subscribe(1, tx, false);
        for _ in 0..10 {
            bus.publish(Event::ConfigReloaded);
        }
        assert_eq!(bus.subscriber_count(), 1);
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn encoded_lines_are_newline_terminated_json() {
        let line = encode(&ServerMessage::event(Event::ShuttingDown));
        assert_eq!(line.last(), Some(&b'\n'));
        let back: ServerMessage = serde_json::from_slice(&line).unwrap();
        assert_eq!(back.event, Some(Event::ShuttingDown));
    }
}
