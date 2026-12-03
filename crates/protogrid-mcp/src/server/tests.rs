// SPDX-License-Identifier: MPL-2.0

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
			"get_journal"
		]
	);
}

#[test]
fn a_tool_error_becomes_an_error_result_carrying_its_kind() {
	let err = ToolError {
		kind: "Overlap".to_owned(),
		message: "no".to_owned(),
	};
	let result = to_result(Err(err));
	assert_eq!(result.is_error, Some(true));
	let text = serde_json::to_value(&result.content).expect("content");
	assert_eq!(
		text[0]["text"],
		"{\n  \"error\": {\n    \"kind\": \"Overlap\",\n    \"message\": \"no\"\n  }\n}"
	);
}
