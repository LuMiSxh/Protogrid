// SPDX-License-Identifier: MPL-2.0
//! The session handle the UI thread and the MCP tasks both hold.

#[cfg(not(target_arch = "wasm32"))]
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[cfg(not(target_arch = "wasm32"))]
use protogrid_core::JOURNAL_CAP;
use protogrid_core::{Outcome, Session};

/// Locks `mutex` even after a holder panicked: every guarded value here changes in whole steps, so
/// what a poisoned lock holds is still consistent.
pub(crate) fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What an agent did to the session, for the UI's follow mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
	/// A batch of ops was committed; the outcome names what it created.
	Applied(Outcome),
	Undone,
	Redone,
}

/// One revision-advancing step, as an agent polling the journal sees it.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
	Applied { entry: u64 },
	Undone,
	Redone,
}

/// Agent steps in revision order; the revision counts every one of them, so undo and redo advance
/// it where the core's journal ids would not.
#[derive(Debug, Default)]
struct History {
	revision: u64,
	#[cfg(not(target_arch = "wasm32"))]
	recent: VecDeque<(u64, Step)>,
}

/// A cloneable handle to one [`Session`]. The UI edits through [`SharedSession::lock`]; agent
/// edits additionally announce themselves as a [`Change`] and call the waker.
///
/// The lock is only ever held for one synchronous session call, never across an await.
#[derive(Clone)]
pub struct SharedSession {
	session: Arc<Mutex<Session>>,
	history: Arc<Mutex<History>>,
	#[cfg_attr(
		target_arch = "wasm32",
		allow(dead_code, reason = "the browser has no agent side to announce edits")
	)]
	changes: Sender<Change>,
	#[cfg_attr(
		target_arch = "wasm32",
		allow(dead_code, reason = "the browser has no agent side that needs waking")
	)]
	wake: Arc<dyn Fn() + Send + Sync>,
}

impl SharedSession {
	/// `wake` runs after each change is queued, so a UI that sleeps between frames can drain
	/// the receiver promptly.
	pub fn new(session: Session, wake: impl Fn() + Send + Sync + 'static) -> (Self, Receiver<Change>) {
		let (changes, receiver) = mpsc::channel();
		let shared = Self {
			session: Arc::new(Mutex::new(session)),
			history: Arc::default(),
			changes,
			wake: Arc::new(wake),
		};
		(shared, receiver)
	}

	/// A session call is atomic, so the state behind a poisoned lock is still consistent.
	pub fn lock(&self) -> MutexGuard<'_, Session> {
		lock_unpoisoned(&self.session)
	}

	/// Installs a whole new session, as opening a file does. Steps before it cannot be replayed, so the
	/// history restarts: an agent asking for an older revision gets the reset answer.
	pub fn replace(&self, session: Session) {
		let mut current = self.lock();
		let mut session = session;
		session.succeed(&current);
		*current = session;
		let mut history = lock_unpoisoned(&self.history);
		history.revision += 1;
		#[cfg(not(target_arch = "wasm32"))]
		history.recent.clear();
	}

	/// Records an agent step and returns its revision. Call it while still holding the session
	/// lock, so revisions follow commit order.
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn record(&self, step: Step, change: Change) -> u64 {
		let revision = {
			let mut history = lock_unpoisoned(&self.history);
			history.revision += 1;
			let revision = history.revision;
			history.recent.push_back((revision, step));
			if history.recent.len() > JOURNAL_CAP {
				history.recent.pop_front();
			}
			revision
		};
		// The receiver is gone when the app shuts down; nobody is left to follow.
		if self.changes.send(change).is_ok() {
			(self.wake)();
		}
		revision
	}

	/// The current revision and the steps after `since`, or `None` when `since` is not a revision
	/// this history still covers, so the caller must re-read the whole journal.
	#[cfg(not(target_arch = "wasm32"))]
	pub(crate) fn steps_since(&self, since: u64) -> (u64, Option<Vec<(u64, Step)>>) {
		let history = lock_unpoisoned(&self.history);
		let covered = since <= history.revision
			&& history
				.recent
				.front()
				.map_or(since == history.revision, |&(oldest, _)| oldest <= since + 1);
		let steps = covered.then(|| {
			history
				.recent
				.iter()
				.filter(|&&(rev, _)| rev > since)
				.copied()
				.collect()
		});
		(history.revision, steps)
	}
}

#[cfg(test)]
mod tests;
