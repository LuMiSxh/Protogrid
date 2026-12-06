// SPDX-License-Identifier: MPL-2.0
//! Shared by the integration tests: the fixture blueprint and the one way to place a facility by hand.
//!
//! `fixtures/blueprint.json` is a Protogrid save, so the app opens it and shows every sheet. Each sheet
//! is named for the test topic that owns it and holds the scene those tests start from; [`session`]
//! hands a test its sheet as a session of its own, always as `SheetId(1)`.
#![allow(dead_code, reason = "each test crate uses a different part of this module")]

use std::sync::{Arc, LazyLock};

use protogrid_core::catalog::{BuildingDef, BuildingId, Catalog, Depot, Side};
use protogrid_core::{Document, FacilityId, Op, Origin, Placement, Rotation, Session, SheetId, Tile};
use serde_json::{Value, json};

/// The sheet of every session [`session`] and [`blank`] return.
pub const SHEET: SheetId = SheetId(1);

/// The 4x4 bus a depot loader or unloader attaches to.
pub const BUS: &str = "log_hongs_bus_source";

static FIXTURE: LazyLock<Value> = LazyLock::new(|| {
	serde_json::from_str(include_str!("../fixtures/blueprint.json")).expect("the fixture is JSON")
});

pub fn catalog() -> Arc<Catalog> {
	static CATALOG: LazyLock<Arc<Catalog>> =
		LazyLock::new(|| Arc::new(Catalog::bundled().expect("bundled catalog")));
	Arc::clone(&CATALOG)
}

/// A session on one empty `w` x `h` sheet named "main".
pub fn blank(w: u16, h: u16) -> Session {
	let mut session = Session::new(catalog());
	let add = Op::AddSheet {
		name: "main".to_owned(),
		w,
		h,
		margin: None,
	};
	session.call(Origin::User, add).expect("add sheet");
	session
}

/// A session holding only the fixture sheet `name`, with the rates and primes of its facilities.
///
/// The fixture's catalog version is replaced by the bundled one, so a catalog update does not
/// invalidate the scenes; the tests that run on them catch what changed in the game data.
pub fn session(name: &str) -> Session {
	let sheets = FIXTURE["blueprint"]["sheets"].as_object().expect("sheets");
	let Some(sheet) = sheets.values().find(|sheet| sheet["name"] == name) else {
		let known: Vec<&str> = sheets
			.values()
			.filter_map(|sheet| sheet["name"].as_str())
			.collect();
		panic!("the fixture has no sheet {name:?}; it has {known:?}");
	};
	let mut document = FIXTURE.clone();
	document["catalog_version"] = json!(catalog().version);
	document["blueprint"]["sheets"] = json!({ "1": sheet });
	let scenario = &mut document["blueprint"]["scenario"];
	for part in ["sources", "primes"] {
		if let Some(entries) = scenario[part].as_object_mut() {
			entries.retain(|facility, _| sheet["facilities"].get(facility).is_some());
		}
	}
	let document: Document = serde_json::from_value(document).expect("the fixture is a Protogrid save");
	Session::open(catalog(), document).expect("the fixture sheet opens")
}

/// The facility whose footprint starts at `at` on the session's sheet.
pub fn at(session: &Session, (x, y): (i32, i32)) -> FacilityId {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let tile = Tile::new(x, y);
	sheet
		.facilities
		.iter()
		.find_map(|(&id, facility)| (facility.at == tile).then_some(id))
		.unwrap_or_else(|| panic!("no facility starts at ({x}, {y})"))
}

/// Every facility of `building` on the session's sheet, in placement order.
pub fn all(session: &Session, building: &str) -> Vec<FacilityId> {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	sheet
		.facilities
		.iter()
		.filter(|(_, facility)| facility.building.0 == building)
		.map(|(&id, _)| id)
		.collect()
}

pub fn place(session: &mut Session, sheet: SheetId, building: &str, at: (i32, i32)) -> FacilityId {
	place_rotated(session, sheet, building, at, Rotation::Deg0)
}

/// Places `building` on `sheet`; a depot loader or unloader brings its own bus in the same batch, so
/// the part keeps its id and the batch is only valid once both are down.
pub fn place_rotated(
	session: &mut Session,
	sheet: SheetId,
	building: &str,
	(x, y): (i32, i32),
	rotation: Rotation,
) -> FacilityId {
	let id = BuildingId(building.to_owned());
	let def = session
		.catalog()
		.building(&id)
		.expect("building is in the catalog");
	let at = Tile::new(x, y);
	let part = Op::Place {
		sheet,
		building: id,
		at,
		rotation,
		recipe: None,
	};
	if !matches!(def.depot, Some(Depot::Loader | Depot::Unloader)) {
		return session.call(Origin::User, part).expect("place").facilities[0];
	}
	for bus_at in bus_spots(def, at, rotation) {
		let bus = Op::Place {
			sheet,
			building: BuildingId(BUS.to_owned()),
			at: bus_at,
			rotation: Rotation::Deg0,
			recipe: None,
		};
		let batch = Op::Batch {
			ops: vec![part.clone(), bus],
		};
		if let Ok(outcome) = session.call(Origin::User, batch) {
			return outcome.facilities[0];
		}
	}
	panic!("no free Depot Bus spot for {building} at {at:?}");
}

/// The first spot tried is behind the part's port, then east and west and the remaining sides.
fn bus_spots(def: &BuildingDef, at: Tile, rotation: Rotation) -> Vec<Tile> {
	let placement = Placement { def, at, rotation };
	let footprint = placement.footprint();
	let port_side = placement.ports().next().map(|port| port.side);
	let mut sides = Vec::new();
	if let Some(behind) = port_side.map(Side::opposite) {
		sides.push(behind);
	}
	for side in [Side::East, Side::West, Side::North, Side::South] {
		if Some(side) != port_side && !sides.contains(&side) {
			sides.push(side);
		}
	}
	sides
		.into_iter()
		.map(|side| match side {
			Side::North => Tile::new(footprint.min.x - 1, footprint.min.y - 4),
			Side::South => Tile::new(footprint.min.x - 1, footprint.min.y + footprint.h),
			Side::East => Tile::new(footprint.min.x + footprint.w, footprint.min.y - 1),
			Side::West => Tile::new(footprint.min.x - 4, footprint.min.y - 1),
		})
		.collect()
}
