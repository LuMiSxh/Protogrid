// SPDX-License-Identifier: MPL-2.0
//! The error every tool answers with.

use std::collections::BTreeMap;

use protogrid_core::calc::CalcError;
use protogrid_core::{DiagnosticTarget, Error, ErrorInfo};
use serde_json::{Value, json};

/// A tool failure the agent can act on: a stable code, a message, an optional next action, the
/// blueprint targets, and small machine-readable details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError {
	pub kind: String,
	pub message: String,
	pub hint: Option<String>,
	pub targets: Vec<DiagnosticTarget>,
	pub details: BTreeMap<String, String>,
}

impl ToolError {
	pub(super) fn new(kind: &str, message: impl Into<String>) -> Self {
		Self {
			kind: kind.to_owned(),
			message: message.into(),
			hint: None,
			targets: Vec::new(),
			details: BTreeMap::new(),
		}
	}

	fn from_info(info: ErrorInfo) -> Self {
		Self {
			kind: info.code.to_owned(),
			message: info.message,
			hint: info.hint.map(str::to_owned),
			targets: info.targets,
			details: info
				.details
				.into_iter()
				.map(|(key, value)| (key.to_owned(), value))
				.collect(),
		}
	}

	pub fn to_json(&self) -> Value {
		json!({ "error": self.to_issue() })
	}

	pub(super) fn to_issue(&self) -> Value {
		let mut issue = serde_json::Map::new();
		issue.insert("kind".to_owned(), json!(self.kind));
		issue.insert("message".to_owned(), json!(self.message));
		if let Some(hint) = &self.hint {
			issue.insert("hint".to_owned(), json!(hint));
		}
		if !self.targets.is_empty() {
			issue.insert("targets".to_owned(), json!(&self.targets));
		}
		if !self.details.is_empty() {
			issue.insert("details".to_owned(), json!(&self.details));
		}
		Value::Object(issue)
	}
}

impl From<Error> for ToolError {
	fn from(err: Error) -> Self {
		Self::from_info(err.info())
	}
}

impl From<CalcError> for ToolError {
	fn from(err: CalcError) -> Self {
		let (kind, message, hint) = match err {
			CalcError::UnknownItem(item) => (
				"UnknownItem",
				format!("`{}` is not in the catalog", item.0),
				"Search the catalog for the current item.",
			),
			CalcError::InvalidRate(item) => (
				"InvalidRate",
				format!(
					"the target rate of `{}` must be a positive, finite number",
					item.0
				),
				"Use a positive finite rate.",
			),
			CalcError::InvalidChoice { item, recipe } => (
				"InvalidChoice",
				format!("recipe `{}` does not make `{}`", recipe.0, item.0),
				"Choose a recipe that makes the target item.",
			),
			CalcError::Unsupplied(items) => (
				"Unsupplied",
				format!(
					"the inputs lack {}",
					joined(items.iter().map(|item| item.0.as_str()))
				),
				"Add the missing input or a recipe that makes it.",
			),
			CalcError::Cycle(recipes) => (
				"Cycle",
				format!(
					"recipes {} feed each other without making a surplus",
					joined(recipes.iter().map(|recipe| recipe.0.as_str()))
				),
				"Break the loop with a seed or a raw input.",
			),
			CalcError::NoEnvironmentProvider { gas } => (
				"NoEnvironmentProvider",
				format!("no building can disperse an environment of `{}`", gas.0),
				"Add a Gas Dispersing Unit.",
			),
		};
		ToolError {
			kind: kind.to_owned(),
			message,
			hint: Some(hint.to_owned()),
			targets: Vec::new(),
			details: BTreeMap::new(),
		}
	}
}

fn joined<'a>(ids: impl Iterator<Item = &'a str>) -> String {
	ids.collect::<Vec<_>>().join(", ")
}
