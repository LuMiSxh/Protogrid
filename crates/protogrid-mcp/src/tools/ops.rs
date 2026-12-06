// SPDX-License-Identifier: MPL-2.0
//! `apply_ops` and `check_ops`: op batches whose ops may name what an earlier op creates.

use std::collections::BTreeMap;

use protogrid_core::{Error, Op, Origin, Outcome, Session};
use serde::Deserialize;
use serde_json::{Value, json};

use super::AgentTools;
use super::error::ToolError;
use crate::shared::{Change, Step};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpsArgs {
	ops: Vec<Value>,
}

impl OpsArgs {
	/// The ops as one batch; an empty batch would only add a no-op undo step.
	fn into_refs(self) -> Result<RefBatch, ToolError> {
		if self.ops.is_empty() {
			return Err(ToolError::new("InvalidArguments", "ops must not be empty"));
		}
		Ok(RefBatch::new(self.ops))
	}
}

/// An op batch whose ops may name what an earlier op creates. A `ref` field is removed before the op
/// reaches core; later ops use that name wherever an id is expected.
struct RefBatch {
	pending: std::vec::IntoIter<Value>,
	refs: BTreeMap<String, u32>,
	last: Option<DeclaredRef>,
	index: usize,
}

struct DeclaredRef {
	name: String,
	kind: RefKind,
}

#[derive(Clone, Copy)]
enum RefKind {
	Facility,
	Conduit,
	Comment,
	Sheet,
}

impl RefKind {
	fn created_by(op: &Op) -> Option<Self> {
		match op {
			Op::Place { .. } | Op::Insert { .. } => Some(Self::Facility),
			Op::Draw { .. } | Op::Connect { .. } | Op::AutoConnect { .. } => Some(Self::Conduit),
			Op::AddComment { .. } => Some(Self::Comment),
			Op::AddSheet { .. } | Op::DuplicateSheet { .. } => Some(Self::Sheet),
			_ => None,
		}
	}

	fn label(self) -> &'static str {
		match self {
			Self::Facility => "facility",
			Self::Conduit => "conduit",
			Self::Comment => "comment",
			Self::Sheet => "sheet",
		}
	}
}

impl RefBatch {
	fn new(ops: Vec<Value>) -> Self {
		Self {
			pending: ops.into_iter(),
			refs: BTreeMap::new(),
			last: None,
			index: 0,
		}
	}

	fn next(&mut self, created: &Outcome) -> Result<Option<Op>, ToolError> {
		if let Some(DeclaredRef { name, kind }) = self.last.take() {
			let id = match kind {
				RefKind::Facility => created.facilities.first().map(|id| id.0),
				RefKind::Conduit => created.conduits.first().map(|id| id.0),
				RefKind::Comment => created.comments.first().map(|id| id.0),
				RefKind::Sheet => created.sheets.first().map(|id| id.0),
			};
			let id = id.ok_or_else(|| {
				invalid_at(
					self.index.saturating_sub(1),
					format!("the op that declared ref `{name}` created no {}", kind.label()),
				)
			})?;
			self.refs.insert(name, id);
		}
		let Some(value) = self.pending.next() else {
			return Ok(None);
		};
		let index = self.index;
		self.index += 1;
		let mut value = value;
		let declared = value
			.as_object_mut()
			.ok_or_else(|| invalid_at(index, "each op must be an object"))?
			.remove("ref");
		let declared = match declared {
			None | Some(Value::Null) => None,
			Some(Value::String(name)) if !name.is_empty() => Some(name),
			Some(_) => return Err(invalid_at(index, "`ref` must be a non-empty string")),
		};
		resolve_refs(&mut value, &self.refs, index)?;
		let op: Op = serde_json::from_value(value).map_err(|err| invalid_at(index, err.to_string()))?;
		if let Some(name) = declared {
			let kind = RefKind::created_by(&op).ok_or_else(|| {
				invalid_at(
					index,
					format!("this op creates nothing a ref can name, so `{name}` has no target"),
				)
			})?;
			if self.refs.contains_key(&name) {
				return Err(invalid_at(index, format!("ref `{name}` is already defined")));
			}
			self.last = Some(DeclaredRef { name, kind });
		}
		Ok(Some(op))
	}
}

fn invalid_at(index: usize, message: impl Into<String>) -> ToolError {
	let mut error = ToolError::new("InvalidArguments", message);
	error.details.insert("op_index".to_owned(), index.to_string());
	error
}

/// Replaces every id field that names a batch ref with the id that ref received. Other strings
/// (building, recipe, item and mode names) are left alone.
fn resolve_refs(value: &mut Value, refs: &BTreeMap<String, u32>, index: usize) -> Result<(), ToolError> {
	let Some(object) = value.as_object_mut() else {
		return Ok(());
	};
	for key in [
		"sheet", "facility", "inlet", "outlet", "conduit", "comment", "first", "second",
	] {
		if let Some(field) = object.get_mut(key) {
			resolve_id(field, refs, index)?;
		}
	}
	for key in ["facilities", "conduits"] {
		if let Some(Value::Array(items)) = object.get_mut(key) {
			for item in items {
				resolve_id(item, refs, index)?;
			}
		}
	}
	for key in ["from", "to"] {
		if let Some(field) = object.get_mut(key) {
			resolve_refs(field, refs, index)?;
		}
	}
	Ok(())
}

fn resolve_id(value: &mut Value, refs: &BTreeMap<String, u32>, index: usize) -> Result<(), ToolError> {
	match value {
		Value::Number(_) => Ok(()),
		Value::String(name) => {
			let id = refs.get(name).ok_or_else(|| {
				invalid_at(
					index,
					format!("unknown ref `{name}`; declare it with `ref` on the op that creates it"),
				)
			})?;
			*value = json!(id);
			Ok(())
		}
		_ => Err(invalid_at(index, "an id must be a number or a batch ref")),
	}
}

impl AgentTools {
	pub(super) fn apply_ops(&self, args: OpsArgs) -> Result<Value, ToolError> {
		let mut batch = args.into_refs()?;
		let mut session = self.shared.lock();
		let outcome = session.call_incremental(Origin::Agent, |created| batch.next(created))?;
		let entry = latest_entry(&session);
		let issues = session
			.blueprint()
			.validate(session.catalog())
			.err()
			.map(|error| ToolError::from(error).to_issue());
		let created = serde_json::to_value(&outcome).map_err(Error::from)?;
		let revision = self
			.shared
			.record(Step::Applied { entry }, Change::Applied(outcome));
		let mut answer = json!({ "created": created, "refs": batch.refs, "revision": revision });
		if let Some(issue) = issues {
			answer["issues"] = json!([issue]);
		}
		Ok(answer)
	}

	pub(super) fn check_ops(&self, args: OpsArgs) -> Result<Value, ToolError> {
		let mut batch = args.into_refs()?;
		self.shared
			.lock()
			.check_incremental(|created| batch.next(created))?;
		Ok(json!({ "ok": true }))
	}
}

/// The id of the newest journal entry, which a successful `Session::call` just pushed.
fn latest_entry(session: &Session) -> u64 {
	session.journal().last().map_or(0, |entry| entry.id)
}
