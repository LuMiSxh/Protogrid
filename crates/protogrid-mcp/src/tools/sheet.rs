// SPDX-License-Identifier: MPL-2.0
//! Reading and framing one sheet: `get_blueprint`, `overview`, `set_focus` and `get_connections`.

use protogrid_core::{Error, FacilityId, Rect, SheetId, Tile};
use serde::Deserialize;
use serde_json::{Value, json};

use super::AgentTools;
use super::error::ToolError;
use crate::overview::Verbosity;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BlueprintArgs {
	#[serde(default)]
	sheet: Option<SheetId>,
	#[serde(default)]
	area: Option<AreaArgs>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FacilityArgs {
	pub(super) facility: FacilityId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OverviewArgs {
	sheet: SheetId,
	#[serde(default)]
	area: Option<AreaArgs>,
	#[serde(default)]
	detail: Verbosity,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FocusArgs {
	sheet: SheetId,
	#[serde(default)]
	area: Option<AreaArgs>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AreaArgs {
	x: i32,
	y: i32,
	w: i32,
	h: i32,
}

impl From<AreaArgs> for Rect {
	fn from(area: AreaArgs) -> Self {
		Self {
			min: Tile::new(area.x, area.y),
			w: area.w,
			h: area.h,
		}
	}
}

/// `area` limited to a `w` by `h` sheet, or an error when it is empty or misses the sheet.
fn sheet_area(area: AreaArgs, w: i32, h: i32) -> Result<Rect, ToolError> {
	let area: Rect = area.into();
	if area.w <= 0 || area.h <= 0 {
		return Err(ToolError::new(
			"InvalidArguments",
			"area must have a positive width and height",
		));
	}
	area.intersection(Rect {
		min: Tile::new(0, 0),
		w,
		h,
	})
	.ok_or_else(|| ToolError::new("InvalidArguments", "area does not intersect the sheet"))
}

impl AgentTools {
	pub(super) fn get_blueprint(&self, args: BlueprintArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let Some(sheet_id) = args.sheet else {
			if args.area.is_some() {
				return Err(ToolError::new(
					"InvalidArguments",
					"area needs the sheet it is measured on",
				));
			}
			return serde_json::to_value(session.document()).map_err(|err| Error::from(err).into());
		};
		let blueprint = session.blueprint();
		let sheet = blueprint.sheet(sheet_id).ok_or(Error::UnknownSheet(sheet_id))?;
		let area = args
			.area
			.map(|area| sheet_area(area, i32::from(sheet.w), i32::from(sheet.h)))
			.transpose()?;
		let mut document = session.document();
		document.blueprint = blueprint.cropped(session.catalog(), sheet_id, area)?;
		serde_json::to_value(document).map_err(|err| Error::from(err).into())
	}

	pub(super) fn overview(&self, args: OverviewArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		let sheet = blueprint
			.sheet(args.sheet)
			.ok_or(Error::UnknownSheet(args.sheet))?;
		let focus = session
			.focus()
			.filter(|&(sheet, _)| sheet == args.sheet)
			.map(|(_, area)| area);
		let view = args
			.area
			.map(|area| sheet_area(area, i32::from(sheet.w), i32::from(sheet.h)))
			.transpose()?;
		Ok(crate::overview::json(
			args.sheet,
			sheet,
			blueprint.scenario(),
			session.catalog(),
			focus,
			view,
			args.detail,
		))
	}

	pub(super) fn set_focus(&self, args: FocusArgs) -> Result<Value, ToolError> {
		let mut session = self.shared.lock();
		match args.area {
			Some(area) => session.set_focus(args.sheet, area.into())?,
			None => session.clear_focus(),
		}
		let focus = session
			.focus()
			.filter(|&(sheet, _)| sheet == args.sheet)
			.map(|(_, area)| area);
		Ok(json!({ "focus": focus.map_or(Value::Null, crate::overview::rect_json) }))
	}

	pub(super) fn get_connections(&self, facility: FacilityId) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		if blueprint.facility(facility).is_none() {
			return Err(Error::UnknownFacility(facility).into());
		}
		let conduits: Vec<Value> = blueprint
			.sheets()
			.values()
			.flat_map(|sheet| sheet.conduits.iter())
			.filter(|(_, conduit)| conduit.ports().any(|port| port.facility == facility))
			.map(|(&id, conduit)| {
				json!({
					"conduit": id,
					"layer": conduit.layer,
					"from": conduit.from,
					"to": conduit.to,
					"path": conduit.path.tiles(),
				})
			})
			.collect();
		let underground: Vec<Value> = blueprint
			.sheets()
			.values()
			.flat_map(|sheet| sheet.undergrounds.iter())
			.filter(|lane| lane.inlet.facility == facility || lane.outlet.facility == facility)
			.map(|lane| json!({ "inlet": lane.inlet, "outlet": lane.outlet }))
			.collect();
		Ok(json!({ "facility": facility, "conduits": conduits, "underground": underground }))
	}
}
