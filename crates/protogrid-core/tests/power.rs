// SPDX-License-Identifier: MPL-2.0
//! Power budget of a sheet, against the bundled game catalog.

use std::sync::Arc;

use protogrid_core::catalog::{BuildingId, Catalog};
use protogrid_core::{FacilityId, Op, Origin, PowerReport, Rotation, Session, SheetId, Tile, power_report};

const SHEET: SheetId = SheetId(1);

fn session() -> Session {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let mut session = Session::new(catalog);
	let op = Op::AddSheet {
		name: "main".to_owned(),
		w: 60,
		h: 60,
	};
	session.call(Origin::User, op).expect("add sheet");
	session
}

fn place(session: &mut Session, building: &str, x: i32, y: i32) -> FacilityId {
	let op = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: Tile::new(x, y),
		rotation: Rotation::Deg0,
		recipe: None,
	};
	session.call(Origin::User, op).expect("place").facilities[0]
}

fn report(session: &Session) -> PowerReport {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	power_report(sheet, session.catalog())
}

#[test]
fn empty_sheet_has_an_empty_budget() {
	assert_eq!(report(&session()), PowerReport::default());
}

#[test]
fn sums_the_draw_of_every_consumer() {
	let mut session = session();
	for x in [0, 4, 8] {
		place(&mut session, "furnance_1", x, 0);
	}
	place(&mut session, "power_station_1", 0, 10);
	let report = report(&session);
	assert_eq!(report.draw, 15);

	for x in 0..30 {
		place(&mut session, "furnance_1", 4 * (x % 10), 20 + 4 * (x / 10));
	}
	let report = self::report(&session);
	assert_eq!(report.draw, 165);
}

#[test]
fn relay_tower_powers_buildings_whose_footprint_touches_its_seven_by_seven_area() {
	let mut session = session();
	place(&mut session, "power_pole_2", 10, 10);
	// The relay tower covers x and y 8..15.
	let inside = place(&mut session, "furnance_1", 13, 13);
	let beside = place(&mut session, "furnance_1", 15, 8);
	let above = place(&mut session, "furnance_1", 10, 5);
	let diagonal = place(&mut session, "furnance_1", 5, 5);
	let report = report(&session);
	assert_eq!(report.powered, [inside].into());
	assert_eq!(report.unpowered, [beside, above, diagonal].into());
	assert_eq!(report.draw, 20);
}

#[test]
fn pylon_covers_a_twelve_by_twelve_area() {
	let mut session = session();
	place(&mut session, "power_diffuser_1", 20, 20);
	// The pylon covers x and y 15..27.
	let inside = place(&mut session, "furnance_1", 26, 26);
	let outside = place(&mut session, "furnance_1", 27, 15);
	let report = report(&session);
	assert_eq!(report.powered, [inside].into());
	assert_eq!(report.unpowered, [outside].into());
}
