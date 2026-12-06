// SPDX-License-Identifier: MPL-2.0
//! The autosave writer: a background thread that keeps the frame thread off the disk.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use protogrid_core::Document;

use super::{Error, save};

/// What the frame thread and the writer thread hand each other.
#[derive(Default)]
struct Slot {
	/// The newest snapshot not yet taken by the writer; a newer one replaces it.
	pending: Option<Document>,
	/// Whether the writer is inside a write.
	writing: bool,
	/// Set on drop: the writer drains `pending`, then ends.
	closed: bool,
	/// Set when the writer ended without being asked, so a flush does not wait for it forever.
	dead: bool,
	/// The last write error, until it is taken.
	failure: Option<String>,
}

#[derive(Default)]
struct Shared {
	slot: Mutex<Slot>,
	/// Signalled on every change to the slot, by either side.
	changed: Condvar,
}

impl Shared {
	fn lock(&self) -> MutexGuard<'_, Slot> {
		self.slot.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn wait<'a>(&self, slot: MutexGuard<'a, Slot>) -> MutexGuard<'a, Slot> {
		self.changed.wait(slot).unwrap_or_else(PoisonError::into_inner)
	}
}

/// Marks the writer dead and wakes a waiting flush, however the thread ends.
struct Ending(Arc<Shared>);

impl Drop for Ending {
	fn drop(&mut self) {
		self.0.lock().dead = true;
		self.0.changed.notify_all();
	}
}

/// Writes autosaves on its own thread. One write is in flight at a time, and the writer always takes
/// the newest snapshot, so an older snapshot is never written after a newer one.
pub struct Autosaver {
	path: PathBuf,
	shared: Arc<Shared>,
	worker: Option<JoinHandle<()>>,
}

impl Autosaver {
	/// A writer for the autosave file at `path`; `wake` runs after a failed write, so the frame that
	/// reports it gets built.
	pub fn open(path: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
		let target = path.clone();
		Self::with_writer(path, wake, move |document| save(&target, document))
	}

	/// A writer that hands each snapshot to `write` on the writer thread, and runs `wake` once a
	/// failure is stored for [`Autosaver::take_failure`].
	fn with_writer(
		path: PathBuf,
		wake: impl Fn() + Send + 'static,
		mut write: impl FnMut(&Document) -> Result<(), Error> + Send + 'static,
	) -> Self {
		let shared = Arc::<Shared>::default();
		let ending = Ending(Arc::clone(&shared));
		let worker = thread::spawn(move || {
			let shared = Arc::clone(&ending.0);
			let mut slot = shared.lock();
			loop {
				if let Some(document) = slot.pending.take() {
					slot.writing = true;
					drop(slot);
					let result = write(&document);
					slot = shared.lock();
					slot.writing = false;
					let failed = result.is_err();
					if let Err(error) = result {
						slot.failure = Some(error.to_string());
					}
					shared.changed.notify_all();
					if failed {
						drop(slot);
						wake();
						slot = shared.lock();
					}
				} else if slot.closed {
					break;
				} else {
					slot = shared.wait(slot);
				}
			}
		});
		Self {
			path,
			shared,
			worker: Some(worker),
		}
	}

	/// The autosave file this writes.
	pub fn path(&self) -> &Path {
		&self.path
	}

	/// Queues `document` for writing, replacing a snapshot that has not started writing yet.
	pub fn submit(&self, document: Document) {
		self.shared.lock().pending = Some(document);
		self.shared.changed.notify_all();
	}

	/// The error of a write that failed since the last call, if any.
	pub fn take_failure(&self) -> Option<String> {
		self.shared.lock().failure.take()
	}

	/// Blocks until everything submitted so far is written. For shutdown, not for a frame.
	pub fn flush(&self) {
		let mut slot = self.shared.lock();
		while (slot.pending.is_some() || slot.writing) && !slot.dead {
			slot = self.shared.wait(slot);
		}
	}
}

impl Drop for Autosaver {
	fn drop(&mut self) {
		self.shared.lock().closed = true;
		self.shared.changed.notify_all();
		if let Some(worker) = self.worker.take() {
			// A panicked writer has nothing left to flush.
			let _ = worker.join();
		}
	}
}

#[cfg(test)]
mod tests;
