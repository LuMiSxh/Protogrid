// SPDX-License-Identifier: MPL-2.0
//! Environment, cache-slot and activation rules against the bundled game catalog.

use std::sync::Arc;

use protogrid_core::analysis::Warning;
use protogrid_core::catalog::{BuildingId, Catalog, Flow, ItemId, RecipeId};
use protogrid_core::{Error, FacilityId, Op, Origin, PortRef, Rotation, Session, Settings, SheetId, Tile};

const SHEET: SheetId = SheetId(1);

fn session() -> Session {
	let mut session = Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")));
	let op = Op::AddSheet {
		name: "main".to_owned(),
		w: 60,
		h: 60,
	};
	session.call(Origin::User, op).expect("add sheet");
	session
}

fn place(session: &mut Session, building: &str, at: (i32, i32), recipe: Option<&str>) -> FacilityId {
	let op = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: Tile::new(at.0, at.1),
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

fn warnings(session: &Session) -> Vec<Warning> {
	protogrid_core::analysis::analyze(
		session.blueprint().sheet(SHEET).expect("sheet"),
		session.catalog(),
	)
	.warnings
}

#[test]
fn a_gated_recipe_outside_an_environment_is_warned_about() {
	let mut session = session();
	let oven = place(
		&mut session,
		"xiranite_oven_1",
		(10, 10),
		Some("xiranite_oven_xiranite_powder_2"),
	);
	assert!(warnings(&session).contains(&Warning::OutsideEnvironment {
		facility: oven,
		gas: ItemId("item_gas_inert".to_owned()),
	}));
}

#[test]
fn a_covering_disperser_and_its_gas_feed_clear_the_warnings() {
	let mut session = session();
	place(
		&mut session,
		"xiranite_oven_1",
		(10, 10),
		Some("xiranite_oven_xiranite_powder_2"),
	);
	let disperser = place(&mut session, "vaporizer_1", (15, 7), None);
	let pump = place(&mut session, "gas_pump_1", (20, 5), None);
	connect(
		&mut session,
		PortRef {
			facility: pump,
			port: 0,
		},
		PortRef {
			facility: disperser,
			port: 0,
		},
	);
	assert!(
		!warnings(&session)
			.iter()
			.any(|warning| matches!(warning, Warning::OutsideEnvironment { .. })),
		"the disperser covers the oven"
	);
	assert!(
		!warnings(&session)
			.iter()
			.any(|warning| matches!(warning, Warning::EnvironmentUnfed { .. })),
		"the disperser has a gas feed"
	);
}

#[test]
fn overlapping_dispersers_and_an_unfed_one_are_warned_about() {
	let mut session = session();
	let first = place(&mut session, "vaporizer_1", (10, 10), None);
	let second = place(&mut session, "vaporizer_1", (15, 10), None);
	let found = warnings(&session);
	assert!(found.contains(&Warning::EnvironmentOverlap { first, second }));
	assert!(found.contains(&Warning::EnvironmentUnfed { facility: first }));
}

#[test]
fn a_transmuter_without_its_catalyst_is_warned_about() {
	let mut session = session();
	let transmuter = place(&mut session, "transmuter_1", (10, 10), None);
	assert!(warnings(&session).contains(&Warning::MissingActivation { facility: transmuter }));
}

#[test]
fn an_activation_feed_is_not_an_unused_feed() {
	let mut session = session();
	let transmuter = place(
		&mut session,
		"transmuter_2",
		(10, 10),
		Some("liquid_transmuter_2_gas_gas_xiranite_1"),
	);
	let source = place(&mut session, "protogrid_spawner", (12, 7), None);
	connect(
		&mut session,
		PortRef {
			facility: source,
			port: 1,
		},
		PortRef {
			facility: transmuter,
			port: 2,
		},
	);
	assert!(
		!warnings(&session).iter().any(
			|warning| matches!(warning, Warning::UnusedFeed { facility, .. } if *facility == transmuter)
		),
		"the gas feeds the activation port"
	);
}

#[test]
fn a_unit_dropped_in_front_of_an_output_wires_it_without_a_conduit() {
	for unit in ["log_splitter", "log_conditioner"] {
		let mut session = session();
		let grinder = place(&mut session, "grinder_1", (10, 10), Some("grinder_iron_powder_1"));
		place(&mut session, unit, (10, 13), None);
		assert!(
			!warnings(&session).contains(&Warning::MissingFlow {
				facility: grinder,
				flow: Flow::Output,
			}),
			"{unit} touches a south output"
		);
	}
}

#[test]
fn a_dispersers_chosen_environment_covers_its_area() {
	let mut session = session();
	let oven = place(
		&mut session,
		"xiranite_oven_1",
		(10, 10),
		Some("xiranite_oven_xiranite_powder_2"),
	);
	let disperser = place(&mut session, "vaporizer_1", (15, 7), None);
	session
		.call(
			Origin::User,
			Op::Configure {
				facility: disperser,
				settings: Settings {
					environment: Some(ItemId("item_gas_inert".to_owned())),
					..Settings::default()
				},
			},
		)
		.expect("the disperser takes the environment");
	assert!(!warnings(&session).iter().any(|warning| matches!(
		warning,
		Warning::OutsideEnvironment { facility, .. } if *facility == oven
	)));
}

#[test]
fn an_expanded_crucible_takes_two_recipes_and_no_more() {
	let mut session = session();
	let crucible = place(&mut session, "mix_pool_2", (10, 10), None);
	let set = |recipes: &[&str]| Op::SetRecipes {
		facility: crucible,
		recipes: recipes.iter().map(|id| RecipeId((*id).to_owned())).collect(),
	};
	session
		.call(Origin::User, set(&["pool_copper_enr_1", "pool_liquid_copper_1"]))
		.expect("two recipes fit");
	session
		.call(
			Origin::User,
			set(&["pool_copper_enr_1", "pool_liquid_copper_1", "pool_xiranite_1"]),
		)
		.expect_err("three recipes exceed the slots");
}

#[test]
fn a_recipe_listed_twice_is_refused() {
	let mut session = session();
	let crucible = place(&mut session, "mix_pool_2", (10, 10), None);
	let err = session
		.call(
			Origin::User,
			Op::SetRecipes {
				facility: crucible,
				recipes: vec![
					RecipeId("pool_copper_enr_1".to_owned()),
					RecipeId("pool_copper_enr_1".to_owned()),
				],
			},
		)
		.expect_err("a duplicate recipe is refused");
	assert!(matches!(err, Error::DuplicateRecipe { .. }), "{err:?}");
}
