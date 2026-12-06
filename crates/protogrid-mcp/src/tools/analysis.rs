// SPDX-License-Identifier: MPL-2.0
//! Reviewing a sheet without changing it: `validate`, `analyze` and `route`.

use protogrid_core::catalog::Layer;
use protogrid_core::{Error, Op, PortRef, SheetId, Tile, analysis};
use serde::Deserialize;
use serde_json::{Value, json};

use super::AgentTools;
use super::error::ToolError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SheetArgs {
	sheet: SheetId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RouteArgs {
	sheet: SheetId,
	from: PortRef,
	to: PortRef,
	layer: Option<Layer>,
	#[serde(default)]
	waypoints: Vec<Tile>,
	max_length: Option<u32>,
}

impl AgentTools {
	pub(super) fn analyze(&self, args: SheetArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let sheet = session
			.blueprint()
			.sheet(args.sheet)
			.ok_or(Error::UnknownSheet(args.sheet))?;
		serde_json::to_value(analysis::analyze(sheet, session.catalog()))
			.map_err(|err| Error::from(err).into())
	}

	pub(super) fn route(&self, args: RouteArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		if blueprint.sheet(args.sheet).is_none() {
			return Err(Error::UnknownSheet(args.sheet).into());
		}
		let on_sheet = |port: PortRef| {
			blueprint
				.facility(port.facility)
				.is_some_and(|(sheet, _)| sheet == args.sheet)
		};
		if !(on_sheet(args.from) && on_sheet(args.to)) {
			return Err(ToolError::new(
				"InvalidArguments",
				format!("both ports must be on sheet {}", args.sheet.0),
			));
		}
		let connection = blueprint.connection_via(
			session.catalog(),
			args.from,
			args.to,
			&args.waypoints,
			args.max_length,
		)?;
		if let Some(layer) = args.layer.filter(|&layer| layer != connection.layer) {
			return Err(ToolError::new(
				"InvalidArguments",
				format!("the ports run on {:?}, not {layer:?}", connection.layer),
			));
		}
		let bridges: Vec<Tile> = connection
			.bridges
			.iter()
			.filter_map(|op| match op {
				Op::Place { at, .. } => Some(*at),
				_ => None,
			})
			.collect();
		Ok(json!({
			"layer": connection.layer,
			"from": connection.from,
			"to": connection.to,
			"path": connection.path,
			"bridges": bridges,
		}))
	}

	pub(super) fn validate(&self) -> Value {
		let session = self.shared.lock();
		let issues: Vec<Value> = match session.blueprint().validate(session.catalog()) {
			Ok(()) => Vec::new(),
			Err(err) => vec![ToolError::from(err).to_issue()],
		};
		json!({ "issues": issues })
	}
}
