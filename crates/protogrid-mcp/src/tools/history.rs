// SPDX-License-Identifier: MPL-2.0
//! `undo`, `redo` and `get_journal`: stepping through and reading what happened to the session.

use protogrid_core::{Error, JournalEntry, Session};
use serde::Deserialize;
use serde_json::{Value, json};

use super::AgentTools;
use super::error::ToolError;
use crate::shared::{Change, Step};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SinceArgs {
	#[serde(default)]
	pub(super) since: u64,
}

impl AgentTools {
	pub(super) fn step_history(
		&self,
		step: fn(&mut Session) -> Result<(), Error>,
		recorded: Step,
		change: Change,
	) -> Result<Value, ToolError> {
		let mut session = self.shared.lock();
		step(&mut session)?;
		let revision = self.shared.record(recorded, change);
		Ok(json!({ "revision": revision }))
	}

	pub(super) fn get_journal(&self, since: u64) -> Value {
		let session = self.shared.lock();
		match self.shared.steps_since(since) {
			(revision, Some(steps)) => {
				let events: Vec<Value> = steps
					.into_iter()
					.map(|(rev, step)| step_json(&session, rev, step))
					.collect();
				json!({ "revision": revision, "reset": false, "events": events })
			}
			(revision, None) => {
				let entries: Vec<Value> = session.journal().map(entry_json).collect();
				json!({ "revision": revision, "reset": true, "entries": entries })
			}
		}
	}
}

fn entry_json(entry: &JournalEntry) -> Value {
	json!({ "id": entry.id, "origin": entry.origin, "op": entry.op })
}

/// An applied step carries its journal entry while that entry is still undoable.
fn step_json(session: &Session, revision: u64, step: Step) -> Value {
	match step {
		Step::Applied { entry } => {
			let found = session
				.journal()
				.find(|candidate| candidate.id == entry)
				.map(entry_json);
			json!({ "revision": revision, "kind": "applied", "entry": found })
		}
		Step::Undone => json!({ "revision": revision, "kind": "undone" }),
		Step::Redone => json!({ "revision": revision, "kind": "redone" }),
	}
}
