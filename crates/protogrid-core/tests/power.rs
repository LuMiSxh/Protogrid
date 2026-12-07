// SPDX-License-Identifier: MPL-2.0
//! Power budget of a sheet, against the bundled game catalog.

use protogrid_core::catalog::BuildingId;
use protogrid_core::{FacilityId, Op, Origin, PowerReport, Rotation, Session, SheetId, Tile, power_report};

mod support;

const SHEET: SheetId = SheetId(1);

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
	assert_eq!(report(&support::blank(60, 60)), PowerReport::default());
}

#[test]
fn sums_the_draw_of_every_consumer() {
	let mut session = support::blank(60, 60);
	for x in [0, 4, 8] {
		place(&mut session, "refining_unit", x, 0);
	}
	place(&mut session, "thermal_bank", 0, 10);
	let report = report(&session);
	assert_eq!(report.draw, 15);

	for x in 0..30 {
		place(&mut session, "refining_unit", 4 * (x % 10), 20 + 4 * (x / 10));
	}
	let report = self::report(&session);
	assert_eq!(report.draw, 165);
}

#[test]
fn relay_tower_powers_buildings_whose_footprint_touches_its_seven_by_seven_area() {
	let mut session = support::blank(60, 60);
	place(&mut session, "relay_tower", 10, 10);
	// The relay tower covers x and y 8..15.
	let inside = place(&mut session, "refining_unit", 13, 13);
	let beside = place(&mut session, "refining_unit", 15, 8);
	let above = place(&mut session, "refining_unit", 10, 5);
	let diagonal = place(&mut session, "refining_unit", 5, 5);
	let report = report(&session);
	assert_eq!(report.powered, [inside].into());
	assert_eq!(report.unpowered, [beside, above, diagonal].into());
	assert_eq!(report.draw, 20);
}

#[test]
fn pylon_covers_a_twelve_by_twelve_area() {
	let mut session = support::blank(60, 60);
	place(&mut session, "electric_pylon", 20, 20);
	// The pylon covers x and y 15..27.
	let inside = place(&mut session, "refining_unit", 26, 26);
	let outside = place(&mut session, "refining_unit", 27, 15);
	let report = report(&session);
	assert_eq!(report.powered, [inside].into());
	assert_eq!(report.unpowered, [outside].into());
}
