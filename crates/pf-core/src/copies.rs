//! Copies into the open project that run without the state lock (FR-PRJ-71, 72):
//! `project_folder_add` and `project_base_from_file`.
//!
//! A copy is registered under the state lock when its command is checked, before it waits for
//! its turn. So a rename or delete of that folder can refuse it (`busy`), and a close or an open
//! stops it, whether it runs or still waits. Lock order: the turn, then `state`; the register's
//! own lock is a leaf (nothing is locked while it is held).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use crate::core::State;
use crate::error::{CoreError, CoreResult, ErrorCode};
use crate::library;
use crate::project::OpenProject;

/// The copies under way (see the module).
#[derive(Debug, Default)]
pub struct Copies {
    /// Held by the copy that runs: a second one waits for it.
    turn: Mutex<()>,
    running: Mutex<Vec<Arc<Entry>>>,
    /// Notified when a copy ends.
    ended: Condvar,
}

#[derive(Debug)]
struct Entry {
    dir: PathBuf,
    /// The project was closed or another was opened: stop after the current file.
    stop: AtomicBool,
}

impl Copies {
    fn entries(&self) -> MutexGuard<'_, Vec<Arc<Entry>>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Registers a copy into `p`. Call it under the state lock.
    pub(crate) fn begin(&self, p: &OpenProject) -> RunningCopy<'_> {
        let entry = Arc::new(Entry {
            dir: p.dir.clone(),
            stop: AtomicBool::new(false),
        });
        self.entries().push(entry.clone());
        RunningCopy {
            copies: self,
            entry,
        }
    }

    /// The open project is being closed or replaced: its copies stop after their current file.
    /// A close or an open calls it under the state lock, once it goes ahead.
    pub(crate) fn stop_all(&self) {
        for e in self.entries().iter() {
            e.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Quitting: stops every copy and waits until they have ended, at most `within`. False if one
    /// still runs then. Never takes the state lock, so a busy command can't hold up the quit.
    pub(crate) fn finish(&self, within: Duration) -> bool {
        self.stop_all();
        let (left, _) = self
            .ended
            .wait_timeout_while(self.entries(), within, |r| !r.is_empty())
            .unwrap_or_else(|e| e.into_inner());
        left.is_empty()
    }

    /// `busy` while files are copied into the project in `dir`, open or closed (a rename or a
    /// delete would take the folder away). Call it under the state lock.
    pub(crate) fn refuse(&self, dir: &Path) -> CoreResult<()> {
        if self
            .entries()
            .iter()
            .any(|e| library::same_folder(&e.dir, dir))
        {
            return Err(CoreError::new(
                ErrorCode::Busy,
                "Files are being copied into this project. Try again in a moment.",
            ));
        }
        Ok(())
    }

    /// True once every copy was told to stop.
    #[cfg(test)]
    pub(crate) fn stopping(&self) -> bool {
        self.entries().iter().all(|e| e.stop.load(Ordering::SeqCst))
    }

    /// Copies that run or wait.
    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.entries().len()
    }
}

/// One registered copy; dropping it ends the registration.
#[derive(Debug)]
pub(crate) struct RunningCopy<'a> {
    copies: &'a Copies,
    entry: Arc<Entry>,
}

impl<'a> RunningCopy<'a> {
    /// Waits for the copies before this one. Never call it with the state lock held.
    pub(crate) fn turn(&self) -> MutexGuard<'a, ()> {
        self.copies.turn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The folder of the project it copies into.
    pub(crate) fn dir(&self) -> &Path {
        &self.entry.dir
    }

    pub(crate) fn stopped(&self) -> bool {
        self.entry.stop.load(Ordering::SeqCst)
    }

    /// The project the copy was started for, if it is still open in the same folder; else
    /// `canceled`. A close or an open always stops the copy, and a rename or delete is refused
    /// meanwhile, so a copy that wasn't stopped still has its project.
    pub(crate) fn project<'s>(&self, state: &'s mut State) -> CoreResult<&'s mut OpenProject> {
        state
            .project
            .as_mut()
            .filter(|p| !self.stopped() && p.dir == self.entry.dir)
            .ok_or_else(|| {
                CoreError::new(
                    ErrorCode::Canceled,
                    "The project was closed while files were being copied into it.",
                )
            })
    }
}

impl Drop for RunningCopy<'_> {
    fn drop(&mut self) {
        self.copies
            .entries()
            .retain(|e| !Arc::ptr_eq(e, &self.entry));
        self.copies.ended.notify_all();
    }
}
