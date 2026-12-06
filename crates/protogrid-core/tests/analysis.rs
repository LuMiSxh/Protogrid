// SPDX-License-Identifier: MPL-2.0
//! Warnings, net throughput and layout metrics of a sheet, against the bundled game catalog.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::analysis::{Analysis, Bounds, Layout, Warning, analyze};
use protogrid_core::catalog::{BuildingId, Catalog, Flow, ItemId, Layer, RecipeId};
use protogrid_core::{
	ConduitId, FacilityId, Op, Origin, PortRef, Rotation, Session, SheetId, Tile, TilePath,
};
use protogrid_core::{Settings, Sheet};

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
fn layout_counts_the_tiles_of_two_facilities_three_bridges_and_one_belt() {
	let mut session = session();
	let upper = place(&mut session, "furnance_1", 5, 7, None);
	let lower = place(&mut session, "furnance_1", 5, 15, None);
	place(&mut session, "log_connector", 9, 12, None);
	place(&mut session, "log_connector", 9, 13, None);
	place(&mut session, "log_connector", 9, 14, None);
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
			facilities: 5,
			bridges: 3,
			belt_tiles: 5,
			pipe_tiles: 0,
			bounds: Some(Bounds {
				min: Tile::new(5, 7),
				width: 5,
				height: 11,
			}),
			area: 55,
			occupied_tiles: 26,
			empty_tiles: 29,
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

fn power_the_sheet(session: &mut Session) {
	place(session, "power_station_1", 40, 40, None);
	place(session, "power_diffuser_1", 24, 24, None);
}

fn set_gas(session: &mut Session, provider: FacilityId, gas: &str) {
	let settings = Settings {
		environment: Some(ItemId(gas.to_owned())),
		..Settings::default()
	};
	let op = Op::Configure {
		facility: provider,
		settings,
	};
	session.call(Origin::User, op).expect("configure");
}

fn outside_environment(session: &Session) -> Vec<FacilityId> {
	review(session)
		.warnings
		.into_iter()
		.filter_map(|warning| match warning {
			Warning::OutsideEnvironment { facility, .. } => Some(facility),
			_ => None,
		})
		.collect()
}

#[test]
fn a_lone_gas_provider_is_unfed_and_overlaps_nothing() {
	let mut session = session();
	let vaporizer = place(&mut session, "vaporizer_1", 30, 30, None);
	assert_eq!(
		review(&session).warnings,
		[Warning::EnvironmentUnfed { facility: vaporizer }]
	);
}

#[test]
fn a_recipe_needing_gas_is_covered_only_inside_the_chosen_gas_area() {
	let mut session = session();
	power_the_sheet(&mut session);
	let vaporizer = place(&mut session, "vaporizer_1", 30, 30, None);
	let inside = place(
		&mut session,
		"liquid_purifier_1",
		33,
		30,
		Some("liquid_purifier_gas_copper_enr_2"),
	);
	let outside = place(
		&mut session,
		"liquid_purifier_1",
		45,
		30,
		Some("liquid_purifier_gas_copper_enr_2"),
	);
	assert_eq!(
		outside_environment(&session),
		[outside],
		"a gas area covers only what lies inside it"
	);

	set_gas(&mut session, vaporizer, "item_gas_acid");
	assert_eq!(
		outside_environment(&session),
		[inside, outside],
		"the provider's chosen gas must be the recipe's gas"
	);
}

#[test]
fn a_recipe_facility_with_ports_on_one_side_only_misses_that_flow() {
	let mut session = session();
	power_the_sheet(&mut session);
	let forge = place(
		&mut session,
		"magic_spawner_1",
		10,
		10,
		Some("formation_magic_heng_item_copper_enr_heng_1"),
	);
	let missing: Vec<_> = review(&session)
		.warnings
		.into_iter()
		.filter(|warning| matches!(warning, Warning::MissingFlow { .. }))
		.collect();
	assert_eq!(
		missing,
		[Warning::MissingFlow {
			facility: forge,
			flow: Flow::Input
		}]
	);
}

#[test]
fn a_feed_is_unused_only_when_a_recipe_takes_nothing_it_carries() {
	let mut session = session();
	let upper = place(&mut session, "furnance_1", 0, 0, None);
	let bare = place(&mut session, "furnance_1", 0, 8, None);
	let upper_two = place(&mut session, "furnance_1", 10, 0, None);
	let taking = place(
		&mut session,
		"furnance_1",
		10,
		8,
		Some("furnance_activity_xiranite_nugget_1"),
	);
	for (from, to) in [(upper, bare), (upper_two, taking)] {
		connect(
			&mut session,
			PortRef {
				facility: from,
				port: SOUTH_BELT_OUT,
			},
			PortRef {
				facility: to,
				port: NORTH_BELT_IN,
			},
		);
	}
	let unused: Vec<_> = review(&session)
		.warnings
		.into_iter()
		.filter(|warning| matches!(warning, Warning::UnusedFeed { .. }))
		.collect();
	assert_eq!(unused, []);
}

#[test]
fn a_pipe_into_a_furnace_touching_a_purifier_is_a_direct_contact() {
	let mut session = session();
	let furnace = place(&mut session, "furnance_1", 0, 0, None);
	let purifier = place(&mut session, "liquid_purifier_1", 3, 5, None);
	// Validation keeps such a contact out of a session, so move the purifier in the saved sheet.
	let mut saved = serde_json::to_value(session.blueprint().sheet(SHEET).expect("sheet")).expect("save");
	saved["facilities"][purifier.0.to_string()]["at"] = serde_json::to_value(Tile::new(3, 0)).expect("tile");
	let sheet: Sheet = serde_json::from_value(saved).expect("load");

	let direct: Vec<_> = analyze(&sheet, session.catalog())
		.warnings
		.into_iter()
		.filter(|warning| matches!(warning, Warning::DirectContact { .. }))
		.collect();
	assert_eq!(
		direct,
		[Warning::DirectContact {
			first: PortRef {
				facility: furnace,
				port: EAST_PIPE_OUT
			},
			second: PortRef {
				facility: purifier,
				port: 1
			},
		}]
	);
}

#[test]
fn a_forge_without_a_feed_is_flagged_beside_a_fed_one() {
	let mut session = session();
	let fed = place(&mut session, "magic_spawner_1", 10, 10, None);
	let gas = place(&mut session, "protogrid_spawner", 8, 13, None);
	connect(
		&mut session,
		PortRef {
			facility: gas,
			port: 1,
		},
		PortRef {
			facility: fed,
			port: 0,
		},
	);
	let bare = place(&mut session, "magic_spawner_1", 30, 10, None);
	assert_eq!(
		review(&session).warnings,
		[Warning::MissingActivation { facility: bare }]
	);
}

fn draw_free(session: &mut Session, layer: Layer, tiles: Vec<Tile>) -> ConduitId {
	let op = Op::Draw {
		sheet: SHEET,
		layer,
		from: None,
		to: None,
		path: TilePath::new(tiles).expect("path"),
	};
	session.call(Origin::User, op).expect("draw").conduits[0]
}

#[test]
fn only_belts_and_buildings_outside_the_aic_area_are_flagged() {
	let mut session = Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")));
	let op = Op::AddSheet {
		name: "main".to_owned(),
		w: 20,
		h: 20,
		margin: Some(5),
	};
	session.call(Origin::User, op).expect("add sheet");
	draw_free(&mut session, Layer::Pipe, vec![Tile::new(4, 8), Tile::new(5, 8)]);
	let belt = draw_free(
		&mut session,
		Layer::Belt,
		vec![Tile::new(4, 10), Tile::new(5, 10), Tile::new(6, 10)],
	);
	draw_free(
		&mut session,
		Layer::Belt,
		vec![Tile::new(8, 12), Tile::new(9, 12)],
	);
	place(&mut session, "log_pipe_splitter", 17, 17, None);
	place(&mut session, "udpipe_loader_1", 0, 17, None);
	place(&mut session, "protogrid_spawner", 17, 0, None);
	let furnace = place(&mut session, "furnance_1", 0, 0, None);
	let outside: Vec<Warning> = review(&session)
		.warnings
		.into_iter()
		.filter(|warning| {
			matches!(
				warning,
				Warning::ConduitOutsideAic { .. } | Warning::FacilityOutsideAic { .. }
			)
		})
		.collect();
	assert_eq!(
		outside,
		[
			Warning::FacilityOutsideAic { facility: furnace },
			Warning::ConduitOutsideAic { conduit: belt },
		]
	);
}

fn aic_sheet() -> Session {
	let mut session = Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")));
	let op = Op::AddSheet {
		name: "main".to_owned(),
		w: 20,
		h: 20,
		margin: Some(5),
	};
	session.call(Origin::User, op).expect("add sheet");
	session
}

fn outside_aic(session: &Session) -> Vec<Warning> {
	review(session)
		.warnings
		.into_iter()
		.filter(|warning| {
			matches!(
				warning,
				Warning::ConduitOutsideAic { .. } | Warning::FacilityOutsideAic { .. }
			)
		})
		.collect()
}

#[test]
fn a_pump_outside_the_aic_area_is_flagged_though_its_ports_are_all_pipes() {
	let mut session = aic_sheet();
	let pump = place(&mut session, "pump_1", 17, 10, None);
	assert_eq!(
		outside_aic(&session),
		[Warning::FacilityOutsideAic { facility: pump }]
	);
}

#[test]
fn a_belt_splitter_outside_the_aic_area_is_flagged_though_it_is_a_conduit_unit() {
	let mut session = aic_sheet();
	let splitter = place(&mut session, "log_splitter", 17, 10, None);
	assert_eq!(
		outside_aic(&session),
		[Warning::FacilityOutsideAic { facility: splitter }]
	);
}
