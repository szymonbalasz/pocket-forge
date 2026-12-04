//! The endpoint's own event sink, next to the window's (OQ-MCP-23, FR-MCP-18).
//!
//! The app hands the core a [`Tee`] of the window's sink and an [`EventHub`]. Core commands emit
//! while they hold the state lock, so [`EventHub::emit`] only records and notifies. Tools wait on
//! the hub with [`EventHub::wait_for`], which never touches the core lock.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use pf_core::context::EventSink;
use serde_json::Value;

/// How many recent events a late waiter can still see.
const KEEP: usize = 512;

#[derive(Debug, Default)]
struct Inner {
    /// Events emitted so far (the sequence number of the newest).
    seq: u64,
    recent: VecDeque<(u64, String, Value)>,
}

/// Recent core events, with a condvar for waiters.
#[derive(Debug, Default)]
pub struct EventHub {
    inner: Mutex<Inner>,
    cv: Condvar,
}

impl EventHub {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The newest event's sequence number: wait for events after it.
    pub fn seq(&self) -> u64 {
        self.lock().seq
    }

    /// Waits up to `timeout` for an event after `after` that `pick` accepts. Holds only the
    /// hub's own lock, and releases it while it sleeps (FR-MCP-18).
    pub fn wait_for<T>(
        &self,
        after: u64,
        timeout: Duration,
        mut pick: impl FnMut(&str, &Value) -> Option<T>,
    ) -> Option<T> {
        let until = Instant::now() + timeout;
        let mut seen = after;
        let mut inner = self.lock();
        loop {
            let from = seen;
            for (seq, name, payload) in inner.recent.iter().filter(|(s, ..)| *s > from) {
                seen = *seq;
                if let Some(t) = pick(name, payload) {
                    return Some(t);
                }
            }
            seen = seen.max(inner.seq);
            let left = until.checked_duration_since(Instant::now())?;
            inner = self
                .cv
                .wait_timeout(inner, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

impl EventSink for EventHub {
    fn emit(&self, event: &str, payload: Value) {
        let mut inner = self.lock();
        inner.seq += 1;
        let seq = inner.seq;
        inner.recent.push_back((seq, event.to_owned(), payload));
        while inner.recent.len() > KEEP {
            inner.recent.pop_front();
        }
        drop(inner);
        self.cv.notify_all();
    }
}

/// Sends every event to each sink in turn (the window's, then the endpoint's).
pub struct Tee(pub Vec<Arc<dyn EventSink>>);

impl EventSink for Tee {
    fn emit(&self, event: &str, payload: Value) {
        for sink in &self.0 {
            sink.emit(event, payload.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::context::RecordedEvents;
    use serde_json::json;

    #[test]
    fn a_tee_reaches_both_sinks_and_a_waiter_sees_only_newer_events() {
        let window = Arc::new(RecordedEvents::default());
        let hub = Arc::new(EventHub::default());
        let tee = Tee(vec![window.clone(), hub.clone()]);
        tee.emit("rgn:job-state", json!({"state": "running"}));
        let after = hub.seq();
        assert_eq!(window.names(), vec!["rgn:job-state"]);
        let h = hub.clone();
        let waiter = std::thread::spawn(move || {
            h.wait_for(after, Duration::from_secs(5), |name, p| {
                (name == "rgn:job-state").then(|| p["state"].clone())
            })
        });
        std::thread::sleep(Duration::from_millis(50));
        tee.emit("other", json!({}));
        tee.emit("rgn:job-state", json!({"state": "succeeded"}));
        assert_eq!(waiter.join().unwrap(), Some(json!("succeeded")));
    }

    #[test]
    fn a_wait_ends_at_its_timeout() {
        let hub = EventHub::default();
        let t0 = Instant::now();
        let got: Option<()> = hub.wait_for(hub.seq(), Duration::from_millis(80), |_, _| Some(()));
        assert_eq!(got, None);
        assert!(t0.elapsed() >= Duration::from_millis(80));
    }
}
