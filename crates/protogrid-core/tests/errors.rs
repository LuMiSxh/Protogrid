// SPDX-License-Identifier: MPL-2.0
//! The structured contract the app and MCP present from a core error.

use protogrid_core::{ConduitId, DiagnosticTarget, Error, FacilityId, SheetId, Tile};

#[test]
fn an_overlap_reports_its_targets_and_hint() {
	let error = Error::Overlap {
		first: FacilityId(2),
		second: FacilityId(3),
		tile: Tile::new(4, 7),
	};
	let info = error.info();
	assert_eq!(info.code, "Overlap");
	assert_eq!(
		info.targets,
		[
			DiagnosticTarget::Facility(FacilityId(2)),
			DiagnosticTarget::Facility(FacilityId(3)),
			DiagnosticTarget::Tile(Tile::new(4, 7)),
		]
	);
	assert_eq!(info.hint, Some("Move one of them or route around the tile."));
	assert!(info.details.is_empty());
}

#[test]
fn a_rate_above_the_lane_reports_both_numbers() {
	let error = Error::RateAboveLane {
		facility: FacilityId(2),
		rate: 45.0,
		max: 30,
	};
	let info = error.info();
	assert_eq!(info.code, "RateAboveLane");
	assert_eq!(info.details["rate"], "45");
	assert_eq!(info.details["max"], "30");
	assert_eq!(
		info.hint,
		Some("Check the rate against the source's item and lane limit.")
	);
}

#[test]
fn a_batch_error_keeps_the_inner_code_and_adds_its_index() {
	let error = Error::InBatch {
		index: 2,
		source: Box::new(Error::UnknownConduit(ConduitId(9))),
	};
	let info = error.info();
	assert_eq!(info.code, "UnknownConduit");
	assert_eq!(info.targets, [DiagnosticTarget::Conduit(ConduitId(9))]);
	assert_eq!(info.details["op_index"], "2");
	assert_eq!(info.message, "unknown conduit ConduitId(9)");
}

#[test]
fn an_unknown_sheet_points_at_the_sheet() {
	let info = Error::UnknownSheet(SheetId(7)).info();
	assert_eq!(info.code, "UnknownSheet");
	assert_eq!(info.targets, [DiagnosticTarget::Sheet(SheetId(7))]);
	assert_eq!(
		info.hint,
		Some("Search the catalog and the current blueprint for a current id.")
	);
}
