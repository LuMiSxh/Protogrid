// SPDX-License-Identifier: MPL-2.0
//! The single entry point for edits. A call clones the blueprint, applies the op, validates, and
//! only then commits, recording the previous state so undo is a swap.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::catalog::Catalog;
use serde::{Deserialize, Serialize};

use crate::clip::{Clip, ConduitPart};
use crate::document::Document;
use crate::error::{Error, Result};
use crate::geometry::{Rect, Tile};
use crate::model::{Blueprint, FacilityId, SheetId};
use crate::op::{Op, Outcome};

/// Undo steps kept; the oldest are dropped first.
pub const JOURNAL_CAP: usize = 100;

/// Who made an edit, so the UI can follow what an agent does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
	User,
	Agent,
}

/// One committed call and the state it replaced.
#[derive(Debug, Clone)]
pub struct JournalEntry {
	pub id: u64,
	pub origin: Origin,
	pub op: Op,
	/// The blueprint to install when this entry is undone, or redone once it sits on the redo stack.
	state: Blueprint,
}

#[derive(Debug)]
pub struct Session {
	catalog: Arc<Catalog>,
	blueprint: Blueprint,
	undo: VecDeque<JournalEntry>,
	redo: Vec<JournalEntry>,
	next_entry: u64,
	/// Counts every change of the blueprint: each applied call, undo and redo, whoever made it.
	revision: u64,
	/// A temporary region an agent is working in. It is neither saved nor undone.
	focus: Option<(SheetId, Rect)>,
	/// An invalid document opens in this mode so its errors can be fixed; an edit that makes the
	/// blueprint valid turns it off again.
	lenient: bool,
}

impl Session {
	pub fn new(catalog: Arc<Catalog>) -> Self {
		Self::with_blueprint(catalog, Blueprint::default())
	}

	/// Opens a saved document, rejecting it if it does not fit `catalog`.
	pub fn open(catalog: Arc<Catalog>, mut document: Document) -> Result<Self> {
		if document.catalog_version != catalog.version {
			return Err(Error::CatalogMismatch {
				found: document.catalog_version,
				expected: catalog.version.clone(),
			});
		}
		document.blueprint.migrate();
		let lenient = document.blueprint.validate(&catalog).is_err();
		let mut session = Self::with_blueprint(catalog, document.blueprint);
		session.lenient = lenient;
		Ok(session)
	}

	fn with_blueprint(catalog: Arc<Catalog>, blueprint: Blueprint) -> Self {
		Self {
			catalog,
			blueprint,
			undo: VecDeque::new(),
			redo: Vec::new(),
			next_entry: 0,
			revision: 0,
			focus: None,
			lenient: false,
		}
	}

	/// Applies `op` atomically: on error nothing changes. Clears the redo history.
	pub fn call(&mut self, origin: Origin, op: Op) -> Result<Outcome> {
		let (work, outcome) = self.trial(&op)?;
		self.lenient = work.validate(&self.catalog).is_err();
		self.install(origin, op, work);
		Ok(outcome)
	}

	/// Applies ops produced one at a time by `next`, as one atomic, undoable step. `next` sees what the
	/// previous op created, so a caller can turn a temporary name into the id just allocated.
	pub fn call_incremental<E, F>(&mut self, origin: Origin, mut next: F) -> std::result::Result<Outcome, E>
	where
		E: From<Error>,
		F: FnMut(&Outcome) -> std::result::Result<Option<Op>, E>,
	{
		let (work, outcome, ops) = self.trial_incremental(&mut next)?;
		self.lenient = work.validate(&self.catalog).is_err();
		self.install(origin, Op::Batch { ops }, work);
		Ok(outcome)
	}

	/// Whether [`Session::call_incremental`] would accept the ops, without committing them.
	pub fn check_incremental<E, F>(&self, mut next: F) -> std::result::Result<(), E>
	where
		E: From<Error>,
		F: FnMut(&Outcome) -> std::result::Result<Option<Op>, E>,
	{
		self.trial_incremental(&mut next).map(drop)
	}

	fn install(&mut self, origin: Origin, op: Op, work: Blueprint) {
		self.revision += 1;
		self.next_entry += 1;
		let state = std::mem::replace(&mut self.blueprint, work);
		self.undo.push_back(JournalEntry {
			id: self.next_entry,
			origin,
			op,
			state,
		});
		if self.undo.len() > JOURNAL_CAP {
			self.undo.pop_front();
		}
		self.redo.clear();
	}

	/// Whether [`Session::call`] would accept `op`, without committing it.
	pub fn check(&self, op: &Op) -> Result<()> {
		self.trial(op).map(drop)
	}

	fn trial_incremental<E, F>(&self, next: &mut F) -> std::result::Result<(Blueprint, Outcome, Vec<Op>), E>
	where
		E: From<Error>,
		F: FnMut(&Outcome) -> std::result::Result<Option<Op>, E>,
	{
		let mut work = self.blueprint.clone();
		let mut outcome = Outcome::default();
		let mut applied = Vec::new();
		let mut pending = None;
		// The closure sees only what the previous op created, so a ref names the id of the op it was
		// declared on rather than the first id of the same kind in the batch.
		let mut created = Outcome::default();
		while let Some(op) = next(&created)? {
			let index = applied.len();
			created = op
				.apply(&self.catalog, &mut work)
				.map_err(|error| E::from(error.in_batch(index)))?;
			if !self.lenient {
				match work.validate(&self.catalog) {
					Ok(()) => pending = None,
					Err(
						error @ (Error::DepotNeedsBus { .. }
						| Error::DepotFacesBus { .. }
						| Error::DepotSectionNeedsLink { .. }),
					) => pending = Some(error.in_batch(index)),
					Err(error) => return Err(E::from(error.in_batch(index))),
				}
			}
			outcome.absorb(created.clone());
			applied.push(op);
		}
		if let Some(error) = pending {
			return Err(E::from(error));
		}
		Ok((work, outcome, applied))
	}

	fn trial(&self, op: &Op) -> Result<(Blueprint, Outcome)> {
		let mut work = self.blueprint.clone();
		let outcome = match op {
			Op::Batch { ops } => {
				let mut outcome = Outcome::default();
				// A depot part and its bus may land in either order, so a part that lacks its bus
				// is only fatal once the batch ends.
				let mut pending = None;
				for (index, op) in ops.iter().enumerate() {
					let applied = op
						.apply(&self.catalog, &mut work)
						.map_err(|error| error.in_batch(index))?;
					if !self.lenient {
						match work.validate(&self.catalog) {
							Ok(()) => pending = None,
							Err(
								error @ (Error::DepotNeedsBus { .. }
								| Error::DepotFacesBus { .. }
								| Error::DepotSectionNeedsLink { .. }),
							) => {
								pending = Some(error.in_batch(index));
							}
							Err(error) => return Err(error.in_batch(index)),
						}
					}
					outcome.absorb(applied);
				}
				if let Some(error) = pending {
					return Err(error);
				}
				outcome
			}
			_ => {
				let outcome = op.apply(&self.catalog, &mut work)?;
				if !self.lenient {
					work.validate(&self.catalog)?;
				}
				outcome
			}
		};
		Ok((work, outcome))
	}

	/// Whether there is an edit to undo.
	pub fn can_undo(&self) -> bool {
		!self.undo.is_empty()
	}

	/// Whether there is an undone edit to redo.
	pub fn can_redo(&self) -> bool {
		!self.redo.is_empty()
	}

	pub fn undo(&mut self) -> Result<()> {
		let entry = self.undo.pop_back().ok_or(Error::NothingToUndo)?;
		let entry = self.swap_state(entry);
		self.redo.push(entry);
		Ok(())
	}

	pub fn redo(&mut self) -> Result<()> {
		let entry = self.redo.pop().ok_or(Error::NothingToRedo)?;
		let entry = self.swap_state(entry);
		self.undo.push_back(entry);
		Ok(())
	}

	/// Installs the entry's state and returns the entry holding the state it replaced.
	fn swap_state(&mut self, mut entry: JournalEntry) -> JournalEntry {
		self.revision += 1;
		std::mem::swap(&mut self.blueprint, &mut entry.state);
		entry
	}

	/// A counter that advances on every change of the blueprint (an applied call, an undo or a redo)
	/// and never on a refused one, so a holder of an older value knows its copy is stale.
	pub fn revision(&self) -> u64 {
		self.revision
	}

	/// Makes this session's revisions come after those of `replaced`, which it is about to take the
	/// place of, so a holder of one of the old revisions never mistakes the new document for its own.
	pub fn succeed(&mut self, replaced: &Session) {
		self.revision += replaced.revision + 1;
	}

	pub fn blueprint(&self) -> &Blueprint {
		&self.blueprint
	}

	/// Why the blueprint would be rejected, or `None` when it is valid.
	pub fn validation_error(&self) -> Option<Error> {
		self.blueprint.validate(&self.catalog).err()
	}

	pub fn catalog(&self) -> &Catalog {
		&self.catalog
	}

	/// The catalog as a shared handle, for holders that must read it without locking the session.
	pub fn shared_catalog(&self) -> Arc<Catalog> {
		Arc::clone(&self.catalog)
	}

	/// Undoable entries, oldest first.
	pub fn journal(&self) -> impl ExactSizeIterator<Item = &JournalEntry> {
		self.undo.iter()
	}

	pub fn copy(&self, facilities: &[FacilityId]) -> Result<Clip> {
		self.blueprint.copy(facilities)
	}

	pub fn copy_parts(&self, facilities: &[FacilityId], conduits: &[ConduitPart]) -> Result<Clip> {
		self.blueprint.copy_parts(facilities, conduits)
	}

	pub fn document(&self) -> Document {
		Document::new(self.catalog.version.clone(), self.blueprint.clone())
	}

	/// The temporary region an agent is working in, if any.
	pub fn focus(&self) -> Option<(SheetId, Rect)> {
		self.focus
	}

	/// Marks a non-empty area of `sheet` as the temporary focus. Recorded in no journal and no
	/// document, so it never undoes or dirties the blueprint.
	pub fn set_focus(&mut self, sheet: SheetId, area: Rect) -> Result<()> {
		let found = self.blueprint.sheet(sheet).ok_or(Error::UnknownSheet(sheet))?;
		let bounds = Rect {
			min: Tile::new(0, 0),
			w: i32::from(found.w),
			h: i32::from(found.h),
		};
		if area.w <= 0 || area.h <= 0 || !bounds.contains_rect(area) {
			return Err(Error::InvalidFocus { sheet, area });
		}
		self.focus = Some((sheet, area));
		Ok(())
	}

	pub fn clear_focus(&mut self) {
		self.focus = None;
	}
}
