// SPDX-License-Identifier: MPL-2.0
//! Solid and fluid buildings the game lists twice are one facility: a recipe picks the variant and
//! conduits follow their ports, against the bundled game catalog.

use protogrid_core::catalog::{BuildingId, Flow, Layer, PortDef, RecipeId, Side};
use protogrid_core::{Error, FacilityId, Op, Origin, PortRef, Rotation, Session, SheetId, Tile};

mod support;

const SHEET: SheetId = SheetId(1);
const FLUID_RECIPE: &str = "cuprium_from_cuprium_ore_and_clean_water";
const SOLID_RECIPE: &str = "ferrium_from_ferrium_ore";
const NORTH_BELT_IN: usize = 0;
const NOP_SOUTH_BELT_OUT: usize = 3;
const SOUTH_BELT_OUT: usize = 4;

fn id(text: &str) -> BuildingId {
	BuildingId(text.to_owned())
}

fn place(session: &mut Session, building: &str, y: i32, recipe: Option<&str>) -> FacilityId {
	let op = Op::Place {
		sheet: SHEET,
		building: id(building),
		at: Tile::new(0, y),
		rotation: Rotation::Deg0,
		recipe: recipe.map(|recipe| RecipeId(recipe.to_owned())),
	};
	session.call(Origin::User, op).expect("place").facilities[0]
}

fn building_of(session: &Session, facility: FacilityId) -> BuildingId {
	let (_, placed) = session.blueprint().facility(facility).expect("facility");
	placed.building.clone()
}

fn set_recipe(session: &mut Session, facility: FacilityId, recipe: &str) -> Result<(), Error> {
	let recipe = Some(RecipeId(recipe.to_owned()));
	session
		.call(Origin::User, Op::SetRecipe { facility, recipe })
		.map(drop)
}

#[test]
fn a_recipe_turns_the_facility_into_the_variant_that_runs_it() {
	let mut session = support::blank(60, 60);
	let furnace = place(&mut session, "refining_unit_solid", 0, None);
	set_recipe(&mut session, furnace, SOLID_RECIPE).expect("solid recipe");
	assert_eq!(building_of(&session, furnace), id("refining_unit_solid"));
	set_recipe(&mut session, furnace, FLUID_RECIPE).expect("fluid recipe");
	assert_eq!(building_of(&session, furnace), id("refining_unit"));
	set_recipe(&mut session, furnace, SOLID_RECIPE).expect("solid again");
	assert_eq!(building_of(&session, furnace), id("refining_unit"));

	let placed = place(&mut session, "refining_unit_solid", 8, Some(FLUID_RECIPE));
	assert_eq!(building_of(&session, placed), id("refining_unit"));
}

#[test]
fn switching_variant_moves_conduits_to_the_same_port_and_refuses_what_does_not_fit() {
	let mut session = support::blank(60, 60);
	let upper = place(&mut session, "refining_unit_solid", 0, None);
	let lower = place(&mut session, "refining_unit_solid", 8, None);
	let from = PortRef {
		facility: upper,
		port: NOP_SOUTH_BELT_OUT,
	};
	let to = PortRef {
		facility: lower,
		port: NORTH_BELT_IN,
	};
	let connection = session
		.blueprint()
		.connection(session.catalog(), from, to)
		.expect("route");
	session.call(Origin::User, Op::from(connection)).expect("connect");

	set_recipe(&mut session, upper, FLUID_RECIPE).expect("fluid recipe");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let conduit = sheet.conduits.values().next().expect("conduit");
	assert_eq!(
		(
			conduit.from.map(|port| port.port),
			conduit.to.map(|port| port.port)
		),
		(Some(SOUTH_BELT_OUT), Some(NORTH_BELT_IN))
	);

	let to_nop = Op::SetVariant {
		facility: upper,
		building: id("refining_unit_solid"),
	};
	assert_eq!(
		session
			.call(Origin::User, to_nop)
			.expect_err("no pipes")
			.to_string(),
		r#"BuildingId("refining_unit_solid") has no pipe ports for recipe RecipeId("cuprium_from_cuprium_ore_and_clean_water") of facility FacilityId(2)"#
	);
	let to_other = Op::SetVariant {
		facility: lower,
		building: id("separating_unit"),
	};
	assert_eq!(
		session
			.call(Origin::User, to_other)
			.expect_err("other facility")
			.to_string(),
		r#"BuildingId("separating_unit") is not a variant of the facility FacilityId(3)"#
	);

	let by_hand = Op::SetVariant {
		facility: lower,
		building: id("refining_unit"),
	};
	session.call(Origin::User, by_hand).expect("pick by hand");
	assert_eq!(building_of(&session, lower), id("refining_unit"));
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let conduit = sheet.conduits.values().next().expect("conduit");
	assert_eq!(conduit.to.map(|port| port.port), Some(NORTH_BELT_IN));
}

#[test]
fn the_fluid_tank_has_a_west_pipe_input_and_an_east_pipe_output() {
	let catalog = support::catalog();
	let pipe = |side, flow| PortDef {
		side,
		offset: 1,
		flow,
		layer: Layer::Pipe,
	};
	for tank in ["fluid_tank", "fluid_tank"] {
		let ports = &catalog.building(&id(tank)).expect("tank").ports;
		assert_eq!(
			ports,
			&[pipe(Side::West, Flow::Input), pipe(Side::East, Flow::Output)]
		);
	}
}
