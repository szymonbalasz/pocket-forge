//! Requests that wait for the window's answer without holding the state lock (FR-MCP-18):
//! RGN's agent confirm (`rgn_confirm_request`, FR-RGN-48) and PRJ's show request
//! (`project_show_request`, FR-PRJ-62).
//!
//! A request is recorded (under the state lock, by its command), then waits here on a condvar
//! that pairs with this module's own small lock, never the state lock. Lock order: state first,
//! then a [`Waits`] lock. The deadline is read from the clock seam, in short real-time slices,
//! so a test's manual clock can reach it.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use ulid::Ulid;

use crate::time::Timestamp;

/// How long a waiting request sleeps before it reads the clock seam again.
const SLICE: Duration = Duration::from_millis(20);

/// Pending requests by id, each with its answer once given.
#[derive(Debug)]
pub struct Waits<A> {
    slots: Mutex<HashMap<Ulid, Option<A>>>,
    answered: Condvar,
}

impl<A> Default for Waits<A> {
    fn default() -> Self {
        Waits {
            slots: Mutex::new(HashMap::new()),
            answered: Condvar::new(),
        }
    }
}

impl<A> Waits<A> {
    fn slots(&self) -> MutexGuard<'_, HashMap<Ulid, Option<A>>> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Records a request that waits for an answer.
    pub fn register(&self, id: Ulid) {
        self.slots().insert(id, None);
    }

    /// True while the request waits for its answer.
    pub fn is_pending(&self, id: Ulid) -> bool {
        matches!(self.slots().get(&id), Some(None))
    }

    /// Answers a waiting request. False if it isn't waiting (unknown, timed out, or answered).
    pub fn answer(&self, id: Ulid, answer: A) -> bool {
        let mut slots = self.slots();
        match slots.get_mut(&id) {
            Some(slot @ None) => {
                *slot = Some(answer);
                self.answered.notify_all();
                true
            }
            _ => false,
        }
    }

    /// Waits for the answer until `deadline` on the clock seam (`now`). `None` = no answer in
    /// time; the request is then gone, so a late answer is refused. An answer given before the
    /// deadline is always returned, even if the clock passed it meanwhile.
    pub fn wait(&self, id: Ulid, deadline: Timestamp, now: impl Fn() -> Timestamp) -> Option<A> {
        let mut slots = self.slots();
        loop {
            match slots.get(&id) {
                None => return None,
                Some(Some(_)) => return slots.remove(&id).flatten(),
                Some(None) if now() >= deadline => {
                    slots.remove(&id);
                    return None;
                }
                Some(None) => {}
            }
            slots = self
                .answered
                .wait_timeout(slots, SLICE)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Drops every waiting request (they read as "no answer").
    pub fn clear(&self) {
        self.slots().clear();
        self.answered.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    #[test]
    fn fr_mcp_18_an_answer_wakes_the_waiter() {
        let w = Arc::new(Waits::<&'static str>::default());
        let id = Ulid::from_parts(1, 1);
        w.register(id);
        assert!(w.is_pending(id));
        let w2 = w.clone();
        let t = std::thread::spawn(move || w2.wait(id, Timestamp(i64::MAX), || Timestamp(0)));
        std::thread::sleep(Duration::from_millis(30));
        assert!(w.answer(id, "yes"));
        assert_eq!(t.join().unwrap(), Some("yes"));
        assert!(!w.answer(id, "again"), "answered once");
    }

    #[test]
    fn fr_mcp_18_the_deadline_follows_the_clock_seam_and_a_late_answer_is_refused() {
        let w = Arc::new(Waits::<u8>::default());
        let id = Ulid::from_parts(1, 2);
        w.register(id);
        let clock = Arc::new(AtomicI64::new(0));
        let (w2, c2) = (w.clone(), clock.clone());
        let t = std::thread::spawn(move || {
            w2.wait(id, Timestamp(1000), || Timestamp(c2.load(Ordering::SeqCst)))
        });
        std::thread::sleep(Duration::from_millis(30));
        clock.store(1000, Ordering::SeqCst);
        assert_eq!(t.join().unwrap(), None);
        assert!(!w.answer(id, 1), "a late answer finds no request");
    }
}
