// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;

use protogrid_core::{DiagnosticTarget, FacilityId};

use super::*;
use crate::ToolError;

#[test]
fn every_tool_is_advertised_in_order() {
	let tools: Vec<Tool> = AgentTools::specs().into_iter().map(tool_of).collect();
	let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_ref()).collect();
	assert_eq!(
		names,
		[
			"get_blueprint",
			"overview",
			"set_focus",
			"list_catalog",
			"search_catalog",
			"plan_production",
			"apply_ops",
			"check_ops",
			"validate",
			"analyze",
			"route",
			"undo",
			"redo",
			"tick_reset",
			"tick_run",
			"tick_state",
			"get_connections",
			"get_journal"
		]
	);
}

#[test]
fn a_tool_error_becomes_an_error_result_carrying_its_kind() {
	let err = ToolError {
		kind: "Overlap".to_owned(),
		message: "no".to_owned(),
		hint: Some("Move one of them.".to_owned()),
		targets: vec![DiagnosticTarget::Facility(FacilityId(2))],
		details: BTreeMap::from([("op_index".to_owned(), "1".to_owned())]),
	};
	let result = to_result(Err(err));
	assert_eq!(result.is_error, Some(true));
	let text = serde_json::to_value(&result.content).expect("content");
	let body: Value = serde_json::from_str(text[0]["text"].as_str().expect("text")).expect("json");
	assert_eq!(
		body,
		json!({
			"error": {
				"kind": "Overlap",
				"message": "no",
				"hint": "Move one of them.",
				"targets": [{ "facility": 2 }],
				"details": { "op_index": "1" }
			}
		})
	);
}
