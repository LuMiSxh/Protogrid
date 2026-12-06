// SPDX-License-Identifier: MPL-2.0
//! Warnings, net throughput and layout metrics of a sheet, against the bundled game catalog.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::analysis::{Analysis, Bounds, Layout, Warning, analyze};
use protogrid_core::catalog::{BuildingId, Catalog, Flow, ItemId, RecipeId};
use protogrid_core::{FacilityId, Op, Origin, PortRef, Rotation, Session, SheetId, Tile};

const SHEET: SheetId = SheetId(1);
const NORTH_BELT_IN: usize = 0;
const WEST_PIPE_IN: usize = 3;
const SOUTH_BELT_OUT: usize = 4;
const EAST_PIPE_OUT: usize = 7;

fn session() -> Session {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let mut session = Session::new(catalog);
	let op = Op::AddSheet {
		name: "main".to_owned(),
		w: 60,
		h: 60,
		margin: None,
	};
	session.call(Origin::User, op).expect("add sheet");
	session
}

fn place(session: &mut Session, building: &str, x: i32, y: i32, recipe: Option<&str>) -> FacilityId {
	let op = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: Tile::new(x, y),
		rotation: Rotation::Deg0,
		recipe: recipe.map(|id| RecipeId(id.to_owned())),
	};
	session.call(Origin::User, op).expect("place").facilities[0]
}

fn connect(session: &mut Session, from: PortRef, to: PortRef) {
	let connection = session
		.blueprint()
		.connection(session.catalog(), from, to)
		.expect("route");
	session.call(Origin::User, Op::from(connection)).expect("connect");
}

fn review(session: &Session) -> Analysis {
	analyze(
		session.blueprint().sheet(SHEET).expect("sheet"),
		session.catalog(),
	)
}

#[test]
fn a_facility_is_unpowered_until_a_pylon_covers_it() {
	let mut session = session();
	place(&mut session, "power_station_1", 40, 40, None);
	let furnace = place(&mut session, "furnance_1", 0, 0, None);
	assert_eq!(
		review(&session).warnings,
		[
			Warning::Unpowered { facility: furnace },
			Warning::NoRecipe { facility: furnace }
		]
	);

	place(&mut session, "power_diffuser_1", 4, 0, None);
	assert_eq!(
		review(&session).warnings,
		[Warning::NoRecipe { facility: furnace }]
	);
}

#[test]
fn open_ports_and_a_pipe_into_a_solid_recipe_are_flagged() {
	let mut session = session();
	place(&mut session, "power_station_1", 40, 40, None);
	place(&mut session, "power_diffuser_1", 4, 4, None);
	let source = place(&mut session, "furnance_1", 0, 0, None);
	let sink = place(
		&mut session,
		"furnance_1",
		8,
		0,
		Some("furnance_activity_xiranite_nugget_1"),
	);
	connect(
		&mut session,
		PortRef {
			facility: source,
			port: EAST_PIPE_OUT,
		},
		PortRef {
			facility: sink,
			port: WEST_PIPE_IN,
		},
	);
	let conduit = *session
		.blueprint()
		.sheet(SHEET)
		.expect("sheet")
		.conduits
		.keys()
		.next()
		.expect("conduit");

	let mut expected = vec![Warning::NoRecipe { facility: source }];
	expected.push(Warning::MissingFlow {
		facility: sink,
		flow: Flow::Output,
	});
	expected.push(Warning::UnusedFeed {
		conduit,
		facility: sink,
	});
	assert_eq!(review(&session).warnings, expected);
}

#[test]
fn offset_furnaces_may_touch_when_each_keeps_a_usable_output_and_input() {
	let mut session = session();
	place(&mut session, "furnance_1", 18, 22, None);
	place(&mut session, "furnance_1", 19, 25, None);
	assert!(
		!review(&session)
			.warnings
			.iter()
			.any(|warning| matches!(warning, Warning::DirectContact { .. }))
	);
}

#[test]
fn layout_counts_the_tiles_of_two_facilities_and_one_belt() {
	let mut session = session();
	let upper = place(&mut session, "furnance_1", 0, 0, None);
	let lower = place(&mut session, "furnance_1", 0, 8, None);
	connect(
		&mut session,
		PortRef {
			facility: upper,
			port: SOUTH_BELT_OUT,
		},
		PortRef {
			facility: lower,
			port: NORTH_BELT_IN,
		},
	);
	assert_eq!(
		review(&session).layout,
		Layout {
			facilities: 2,
			bridges: 0,
			belt_tiles: 5,
			pipe_tiles: 0,
			bounds: Some(Bounds {
				min: Tile::new(0, 0),
				width: 3,
				height: 11,
			}),
			area: 33,
			occupied_tiles: 23,
			empty_tiles: 10,
		}
	);
}

#[test]
fn net_throughput_is_the_recipe_rate_per_minute() {
	let mut session = session();
	place(
		&mut session,
		"furnance_1",
		0,
		0,
		Some("furnance_activity_xiranite_nugget_1"),
	);
	assert_eq!(
		review(&session).net,
		BTreeMap::from([
			(ItemId("item_xiranite_powder".to_owned()), -30.0),
			(ItemId("item_activity_xiranite_nugget".to_owned()), 30.0),
		])
	);
}

#[test]
fn a_forge_of_luminance_needs_no_recipe() {
	let mut session = session();
	let forge = place(&mut session, "magic_spawner_1", 10, 10, None);
	let gas = place(&mut session, "protogrid_spawner", 8, 13, None);
	connect(
		&mut session,
		PortRef {
			facility: gas,
			port: 1,
		},
		PortRef {
			facility: forge,
			port: 0,
		},
	);
	assert_eq!(
		review(&session).warnings,
		[],
		"the forge runs arrays, so an unset recipe is no warning"
	);
}
