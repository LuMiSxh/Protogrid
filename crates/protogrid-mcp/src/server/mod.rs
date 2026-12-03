// SPDX-License-Identifier: MPL-2.0
//! Adapts [`AgentTools`] to rmcp's server handler.

use std::sync::Arc;

use rmcp::model::{
	CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult,
	PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};
use serde_json::{Map, Value, json};

use crate::tools::{AgentTools, ToolSpec};

const INSTRUCTIONS: &str = "You are editing the blueprint the user has open in Protogrid, live. \
	Call get_blueprint and search_catalog first (it matches facilities, items and recipes), then overview on the sheet you will change: it draws the layout and names what every port links to. For a request to build an item at a rate (say 60 per minute), call plan_production first, then search_catalog, route, check_ops and apply_ops to place it. Use check_ops to try a change and apply_ops to commit it; \
	every step is undoable and the user sees it as it happens. Errors name the rule that was broken. Use analyze to review a sheet for errors and compactness, and route to preview a connection without committing it. A conduit may also start or end on bare ground: apply_ops with draw (a tile path, ports optional), extend (grow an open end) and cut_tiles (split a run).";

#[derive(Clone)]
pub(crate) struct ProtogridMcp {
	tools: AgentTools,
}

impl ProtogridMcp {
	pub(crate) fn new(tools: AgentTools) -> Self {
		Self { tools }
	}
}

fn tool_of(spec: ToolSpec) -> Tool {
	let schema = match spec.input_schema {
		Value::Object(map) => map,
		_ => Map::from_iter([("type".to_owned(), json!("object"))]),
	};
	let annotations = ToolAnnotations::with_title(spec.name).read_only(spec.read_only);
	Tool::new(spec.name, spec.description, Arc::new(schema)).annotate(annotations)
}

fn to_result(outcome: Result<Value, crate::ToolError>) -> CallToolResult {
	let (value, is_error) = match outcome {
		Ok(value) => (value, false),
		Err(err) => (err.to_json(), true),
	};
	let text = serde_json::to_string_pretty(&value).unwrap_or_default();
	let mut result = if is_error {
		CallToolResult::error(vec![])
	} else {
		CallToolResult::structured(value)
	};
	result.content = vec![ContentBlock::text(text)];
	result
}

impl ServerHandler for ProtogridMcp {
	fn get_info(&self) -> ServerConfig {
		ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
			.with_server_info(
				Implementation::new("protogrid", env!("CARGO_PKG_VERSION")).with_title("Protogrid"),
			)
			.with_instructions(INSTRUCTIONS)
	}

	async fn list_tools(
		&self,
		_request: Option<PaginatedRequestParams>,
		_context: RequestContext<RoleServer>,
	) -> Result<ListToolsResult, McpError> {
		Ok(ListToolsResult::with_all_items(
			AgentTools::specs().into_iter().map(tool_of).collect(),
		))
	}

	async fn call_tool(
		&self,
		request: CallToolRequestParams,
		_context: RequestContext<RoleServer>,
	) -> Result<CallToolResponse, McpError> {
		let args = request.arguments.map_or_else(|| json!({}), Value::Object);
		Ok(to_result(self.tools.call(request.name.as_ref(), args)).into())
	}
}

#[cfg(test)]
mod tests;
