// SPDX-License-Identifier: MPL-2.0
//! Environment, cache-slot and activation rules against the bundled game catalog.

use protogrid_core::analysis::Warning;
use protogrid_core::catalog::{BuildingId, Flow, ItemId, RecipeId};
use protogrid_core::{Error, FacilityId, Op, Origin, PortRef, Rotation, Session, Settings, SheetId, Tile};

mod support;

const SHEET: SheetId = SheetId(1);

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
	let mut session = support::blank(60, 60);
	let oven = place(
		&mut session,
		"forge_of_the_sky",
		(10, 10),
		Some("xiranite_from_carbon_and_clean_water"),
	);
	assert!(warnings(&session).contains(&Warning::OutsideEnvironment {
		facility: oven,
		gas: ItemId("inergen".to_owned()),
	}));
}

#[test]
fn a_covering_disperser_and_its_gas_feed_clear_the_warnings() {
	let mut session = support::blank(60, 60);
	place(
		&mut session,
		"forge_of_the_sky",
		(10, 10),
		Some("xiranite_from_carbon_and_clean_water"),
	);
	let disperser = place(&mut session, "gas_dispersing_unit", (15, 7), None);
	let pump = place(&mut session, "gas_extractor", (20, 5), None);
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
	let mut session = support::blank(60, 60);
	let first = place(&mut session, "gas_dispersing_unit", (10, 10), None);
	let second = place(&mut session, "gas_dispersing_unit", (15, 10), None);
	let found = warnings(&session);
	assert!(found.contains(&Warning::EnvironmentOverlap { first, second }));
	assert!(found.contains(&Warning::EnvironmentUnfed { facility: first }));
}

#[test]
fn a_transmuter_without_its_catalyst_is_warned_about() {
	let mut session = support::blank(60, 60);
	let transmuter = place(&mut session, "fluid_gas_transmuting_unit", (10, 10), None);
	assert!(warnings(&session).contains(&Warning::MissingActivation { facility: transmuter }));
}

#[test]
fn an_activation_feed_is_not_an_unused_feed() {
	let mut session = support::blank(60, 60);
	let transmuter = place(
		&mut session,
		"solid_gas_transmuting_unit",
		(10, 10),
		Some("xiragen_from_xiranite"),
	);
	let source = place(&mut session, "spawner", (12, 7), None);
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
	for unit in ["splitter", "item_control_port"] {
		let mut session = support::blank(60, 60);
		let grinder = place(&mut session, "shredding_unit", (10, 10), Some("ferrium_powder"));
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
	let mut session = support::blank(60, 60);
	let oven = place(
		&mut session,
		"forge_of_the_sky",
		(10, 10),
		Some("xiranite_from_carbon_and_clean_water"),
	);
	let disperser = place(&mut session, "gas_dispersing_unit", (15, 7), None);
	session
		.call(
			Origin::User,
			Op::Configure {
				facility: disperser,
				settings: Settings {
					environment: Some(ItemId("inergen".to_owned())),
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
	let mut session = support::blank(60, 60);
	let crucible = place(&mut session, "expanded_crucible", (10, 10), None);
	let set = |recipes: &[&str]| Op::SetRecipes {
		facility: crucible,
		recipes: recipes.iter().map(|id| RecipeId((*id).to_owned())).collect(),
	};
	session
		.call(
			Origin::User,
			set(&[
				"hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible",
				"cuprium_solution_from_cuprium_powder_and_precipitation_acid_in_reactor_crucible",
			]),
		)
		.expect("two recipes fit");
	session
		.call(
			Origin::User,
			set(&[
				"hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible",
				"cuprium_solution_from_cuprium_powder_and_precipitation_acid_in_reactor_crucible",
				"pool_xiranite_1",
			]),
		)
		.expect_err("three recipes exceed the slots");
}

#[test]
fn a_recipe_listed_twice_is_refused() {
	let mut session = support::blank(60, 60);
	let crucible = place(&mut session, "expanded_crucible", (10, 10), None);
	let err = session
		.call(
			Origin::User,
			Op::SetRecipes {
				facility: crucible,
				recipes: vec![
					RecipeId(
						"hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible".to_owned(),
					),
					RecipeId(
						"hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible".to_owned(),
					),
				],
			},
		)
		.expect_err("a duplicate recipe is refused");
	assert!(matches!(err, Error::DuplicateRecipe { .. }), "{err:?}");
}
