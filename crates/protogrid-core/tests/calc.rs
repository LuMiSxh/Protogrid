// SPDX-License-Identifier: MPL-2.0
//! Recipe arithmetic against the bundled game catalog.

use std::collections::BTreeSet;
use std::sync::Arc;

use protogrid_core::calc::{
	CalcError, FacilityRate, InputPolicy, Plan, PlanStep, Rates, RecipeChoices, Target, plan,
	sheet_throughput,
};
use protogrid_core::catalog::{BuildingId, Catalog, ItemId, RecipeId};
use protogrid_core::{FacilityId, Op, Origin, Rotation, Session, SheetId, Tile};

const SHEET: SheetId = SheetId(1);

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

fn recipe(id: &str) -> RecipeId {
	RecipeId(id.to_owned())
}

fn rates(pairs: &[(&str, f64)]) -> Rates {
	pairs.iter().map(|&(id, rate)| (item(id), rate)).collect()
}

fn target(id: &str, per_minute: f64) -> Target {
	Target {
		item: item(id),
		per_minute,
	}
}

fn only(ids: &[&str]) -> InputPolicy {
	InputPolicy::Only(ids.iter().map(|id| item(id)).collect::<BTreeSet<_>>())
}

/// Loops settle to within float noise, so their rates are compared to a tolerance.
fn assert_close(actual: &Rates, expected: &Rates) {
	let keys = |rates: &Rates| rates.keys().cloned().collect::<Vec<_>>();
	assert_eq!(keys(actual), keys(expected));
	for (item, rate) in expected {
		assert!(
			(actual[item] - rate).abs() < 1e-9,
			"{item:?}: {} != {rate}",
			actual[item]
		);
	}
}

/// The recipe, whole machines and runs a minute of every step.
fn step_summary(plan: &Plan) -> Vec<(String, u32, f64)> {
	plan.steps
		.iter()
		.map(|step| {
			(
				step.recipe.0.clone(),
				step.machines_rounded_up,
				step.runs_per_minute,
			)
		})
		.collect()
}

fn assert_steps(plan: &Plan, expected: &[(&str, u32, f64)]) {
	let actual = step_summary(plan);
	assert_eq!(actual.len(), expected.len(), "{actual:?}");
	for ((recipe, machines, runs), &(want_recipe, want_machines, want_runs)) in actual.iter().zip(expected) {
		assert_eq!((recipe.as_str(), *machines), (want_recipe, want_machines));
		assert!((runs - want_runs).abs() < 1e-9, "{recipe}: {runs} != {want_runs}");
	}
}

fn bundled() -> Catalog {
	Catalog::bundled().expect("bundled catalog")
}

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

/// Places a facility at row 0, column `x`, running `recipe`.
fn place(session: &mut Session, building: &str, recipe: &str, x: i32) -> FacilityId {
	let op = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: Tile::new(x, 0),
		rotation: Rotation::Deg0,
		recipe: Some(RecipeId(recipe.to_owned())),
	};
	session.call(Origin::User, op).expect("place").facilities[0]
}

#[test]
fn facilities_report_their_per_minute_flows() {
	let mut session = session();
	// Refining Unit: 1 iron ore becomes 1 iron nugget in 2 s, so 30 runs a minute.
	let furnace = place(&mut session, "furnance_1", "furnance_iron_nugget_1", 0);
	let grinder = place(&mut session, "grinder_1", "grinder_iron_powder_1", 10);
	let throughput = sheet_throughput(
		session.blueprint().sheet(SHEET).expect("sheet"),
		session.catalog(),
	);
	assert_eq!(
		throughput.facilities,
		vec![
			FacilityRate {
				facility: furnace,
				recipe: recipe("furnance_iron_nugget_1"),
				inputs: rates(&[("item_iron_ore", 30.0)]),
				outputs: rates(&[("item_iron_nugget", 30.0)]),
			},
			FacilityRate {
				facility: grinder,
				recipe: recipe("grinder_iron_powder_1"),
				inputs: rates(&[("item_iron_nugget", 30.0)]),
				outputs: rates(&[("item_iron_powder", 30.0)]),
			},
		]
	);
	assert_eq!(
		throughput.net(),
		rates(&[
			("item_iron_ore", -30.0),
			("item_iron_nugget", 0.0),
			("item_iron_powder", 30.0),
		])
	);
}

#[test]
fn a_second_output_shows_as_surplus() {
	let mut session = session();
	// Separating Unit: 1 bottle becomes 1 copper bottle and 1 acid in 2 s.
	place(&mut session, "dismantler_1", "dismantler_copper_acid_1", 0);
	let throughput = sheet_throughput(
		session.blueprint().sheet(SHEET).expect("sheet"),
		session.catalog(),
	);
	assert_eq!(
		throughput.net(),
		rates(&[
			("item_fbottle_copper_acid", -30.0),
			("item_copper_bottle", 30.0),
			("item_liquid_acid", 30.0),
		])
	);
}

#[test]
fn a_byproduct_counts_at_its_expected_rate() {
	let mut session = session();
	// Gas Reactor: 2 s per run, and half the runs also make 2 turbid gas, so 1 a run on average.
	let reactor = place(
		&mut session,
		"gas_reactor_1",
		"gas_reactor_gas_copper_bright_clear_1",
		0,
	);
	let throughput = sheet_throughput(
		session.blueprint().sheet(SHEET).expect("sheet"),
		session.catalog(),
	);
	assert_eq!(
		throughput.facilities,
		vec![FacilityRate {
			facility: reactor,
			recipe: recipe("gas_reactor_gas_copper_bright_clear_1"),
			inputs: rates(&[
				("item_gas_copper_enr_heng", 30.0),
				("item_gas_xiranite_enr_heng", 30.0),
			]),
			outputs: rates(&[
				("item_gas_copper_bright_clear", 60.0),
				("item_gas_copper_bright_turbid", 30.0),
			]),
		}]
	);
}

#[test]
fn a_plan_names_each_step_with_its_building_and_exact_flows() {
	let catalog = bundled();
	let cases = [
		// 135 flour a minute is 45 runs of 3 flour; each run takes 2 s, so 1.5 machines.
		(
			target("item_Ingredient_flour_1", 135.0),
			InputPolicy::AllRaw,
			vec![PlanStep {
				recipe: recipe("grinder_Ingredient_flour_1"),
				inputs: rates(&[("item_plant_sp_1", 45.0)]),
				outputs: rates(&[("item_Ingredient_flour_1", 135.0)]),
				building: BuildingId("grinder_1".to_owned()),
				runs_per_minute: 45.0,
				machines: 1.5,
				machines_rounded_up: 2,
			}],
			rates(&[("item_plant_sp_1", 45.0)]),
		),
		// Iron powder needs iron nugget, which needs iron ore: the consumer runs first.
		(
			target("item_iron_powder", 45.0),
			InputPolicy::AllRaw,
			vec![
				PlanStep {
					recipe: recipe("grinder_iron_powder_1"),
					inputs: rates(&[("item_iron_nugget", 45.0)]),
					outputs: rates(&[("item_iron_powder", 45.0)]),
					building: BuildingId("grinder_1".to_owned()),
					runs_per_minute: 45.0,
					machines: 1.5,
					machines_rounded_up: 2,
				},
				PlanStep {
					recipe: recipe("furnance_iron_nugget_1"),
					inputs: rates(&[("item_iron_ore", 45.0)]),
					outputs: rates(&[("item_iron_nugget", 45.0)]),
					building: BuildingId("furnance_1".to_owned()),
					runs_per_minute: 45.0,
					machines: 1.5,
					machines_rounded_up: 2,
				},
			],
			rates(&[("item_iron_ore", 45.0)]),
		),
		// Iron nugget is supplied, so the plan stops there instead of tracing it back to iron ore.
		(
			target("item_iron_powder", 60.0),
			only(&["item_iron_nugget"]),
			vec![PlanStep {
				recipe: recipe("grinder_iron_powder_1"),
				inputs: rates(&[("item_iron_nugget", 60.0)]),
				outputs: rates(&[("item_iron_powder", 60.0)]),
				building: BuildingId("grinder_1".to_owned()),
				runs_per_minute: 60.0,
				machines: 2.0,
				machines_rounded_up: 2,
			}],
			rates(&[("item_iron_nugget", 60.0)]),
		),
	];
	for (goal, policy, steps, raw_inputs) in cases {
		let result = plan(&catalog, &[goal], &RecipeChoices::new(), &policy).expect("plan");
		assert_eq!(result.steps, steps);
		assert_eq!(result.raw_inputs, raw_inputs);
		assert!(result.byproducts.is_empty());
	}
}

#[test]
fn the_bottle_loop_plans_from_a_supplied_bottle() {
	// Copper bottles come from separating a copper-acid bottle. The bottle is supplied, so the
	// filling recipe that would make it back is never picked and the plan is acyclic.
	let result = plan(
		&Catalog::bundled().expect("bundled catalog"),
		&[target("item_copper_bottle", 60.0)],
		&RecipeChoices::new(),
		&only(&["item_fbottle_copper_acid"]),
	)
	.expect("plan");
	assert_eq!(
		result.steps,
		vec![PlanStep {
			recipe: recipe("dismantler_copper_acid_1"),
			inputs: rates(&[("item_fbottle_copper_acid", 60.0)]),
			outputs: rates(&[("item_copper_bottle", 60.0), ("item_liquid_acid", 60.0)]),
			building: BuildingId("dismantler_1".to_owned()),
			runs_per_minute: 60.0,
			machines: 2.0,
			machines_rounded_up: 2,
		}]
	);
	assert_eq!(result.raw_inputs, rates(&[("item_fbottle_copper_acid", 60.0)]));
	assert_eq!(result.byproducts, rates(&[("item_liquid_acid", 60.0)]));
}

#[test]
fn pumped_water_is_a_base_material_not_something_to_make() {
	// Water is also made by dismantling bottles, which need water to fill them. A pump supplies it.
	let result = plan(
		&bundled(),
		&[target("item_liquid_water", 60.0)],
		&RecipeChoices::new(),
		&InputPolicy::AllRaw,
	)
	.expect("plan");
	assert!(result.steps.is_empty());
	assert_eq!(result.raw_inputs, rates(&[("item_liquid_water", 60.0)]));
}

#[test]
fn a_seed_loop_plans_its_steps_and_draws_only_what_it_cannot_return() {
	let catalog = bundled();
	// A planting unit turns 1 moss seed into 1 moss and a seed-picking unit turns that moss into 2
	// seeds. For 60 moss a minute the planter runs 120 times and the picker 60: 120 seeds back.
	// Grass plants 2 grass from 1 seed and 1 water; the picker returns 1 seed per grass.
	type SeedCase = (
		&'static str,
		&'static [(&'static str, u32, f64)],
		Rates,
		BTreeSet<ItemId>,
	);
	let cases: [SeedCase; 2] = [
		(
			"item_plant_moss_1",
			&[
				("seedcollector_plant_moss_1_1", 2, 60.0),
				("planter_plant_moss_1_1", 4, 120.0),
			],
			Rates::new(),
			BTreeSet::from([item("item_plant_moss_seed_1")]),
		),
		(
			"item_plant_grass_1",
			&[
				("seedcollector_plant_grass_1_1", 2, 60.0),
				("planter_plant_grass_1_1", 2, 60.0),
			],
			rates(&[("item_liquid_water", 60.0)]),
			BTreeSet::from([item("item_plant_grass_1")]),
		),
	];
	for (product, steps, raw_inputs, seeded) in cases {
		let result = plan(
			&catalog,
			&[target(product, 60.0)],
			&RecipeChoices::new(),
			&InputPolicy::AllRaw,
		)
		.expect("plan");
		assert_steps(&result, steps);
		assert_close(&result.raw_inputs, &raw_inputs);
		assert!(result.byproducts.is_empty());
		assert_eq!(result.seeded, seeded);
	}
}

#[test]
fn a_bottled_liquid_takes_a_new_bottle_and_the_pumped_liquid() {
	// Copper bottles are shaped from 2 nuggets each; acid is pumped. Nothing returns a bottle here.
	let result = plan(
		&bundled(),
		&[target("item_fbottle_copper_acid", 60.0)],
		&RecipeChoices::new(),
		&InputPolicy::AllRaw,
	)
	.expect("plan");
	assert_steps(
		&result,
		&[
			("filling_bottled_copper_acid", 2, 60.0),
			("shaper_copper_bottle_1", 2, 60.0),
			("furnance_copper_nugget_1", 4, 120.0),
		],
	);
	assert_eq!(
		result.raw_inputs,
		rates(&[
			("item_copper_ore", 120.0),
			("item_liquid_acid", 60.0),
			("item_liquid_water", 120.0),
		])
	);
	assert_eq!(result.byproducts, rates(&[("item_liquid_sewage", 120.0)]));
}

#[test]
fn a_deep_chain_runs_from_base_materials_through_a_seed_loop() {
	// Battery Mk VI needs originium powder, xiranite gas and moss powder from a moss seed loop.
	let result = plan(
		&bundled(),
		&[target("item_proc_battery_6", 60.0)],
		&RecipeChoices::new(),
		&InputPolicy::AllRaw,
	)
	.expect("plan");
	assert_eq!(
		step_summary(&result)
			.iter()
			.map(|(recipe, machines, _)| (recipe.as_str(), *machines))
			.collect::<Vec<_>>(),
		[
			("tools_proc_battery_6_1", 10),
			// A forge turns five per craft now, so the same 300 Equiranite a minute takes a tenth
			// of the machines the one-a-craft game recipe needed.
			("formation_magic_heng_item_xiranite_enr_heng_1", 10),
			("thickener_originium_enr_powder_1", 40),
			("grinder_originium_powder_1", 80),
			("grinder_plant_moss_powder_3_1", 14),
			("liquid_transmuter_2_solid_xiranite_powder_1", 10),
			("seedcollector_plant_moss_3_1", 14),
			("planter_plant_moss_3_1", 27),
		]
	);
	assert_close(
		&result.raw_inputs,
		// Ten forges sip six Xiragen a minute each, on top of the 300 the transmuter takes.
		&rates(&[("item_gas_xiranite", 360.0), ("item_originium_ore", 2400.0)]),
	);
	assert_eq!(result.seeded, BTreeSet::from([item("item_plant_moss_seed_3")]));
}

#[test]
fn every_item_a_recipe_makes_plans_from_base_materials() {
	// All 244 at once: the seed loops share one plan and the byproducts of one feed another.
	let catalog = bundled();
	let made: BTreeSet<ItemId> = catalog
		.recipes
		.values()
		.flat_map(|recipe| {
			let extra = recipe.byproduct.iter().map(|extra| extra.item.clone());
			recipe.outputs.iter().map(|stack| stack.item.clone()).chain(extra)
		})
		.collect();
	assert_eq!(made.len(), 244);
	let targets: Vec<Target> = made.iter().map(|id| target(&id.0, 60.0)).collect();
	let result = plan(&catalog, &targets, &RecipeChoices::new(), &InputPolicy::AllRaw).expect("plan");
	assert_eq!(result.steps.len(), 237);
	// Every made item is produced by a step, except the ones the plan draws in as base materials.
	let drawn: BTreeSet<ItemId> = result.raw_inputs.keys().cloned().collect();
	let produced: BTreeSet<ItemId> = result
		.steps
		.iter()
		.flat_map(|step| step.outputs.keys().cloned())
		.collect();
	assert_eq!(produced, made.difference(&drawn).cloned().collect());
	assert_eq!(
		result.seeded,
		BTreeSet::from(
			[
				"item_plant_bbflower_seed_1",
				"item_plant_grass_1",
				"item_plant_grass_2",
				"item_plant_moss_seed_1",
				"item_plant_moss_seed_2",
				"item_plant_moss_seed_3",
			]
			.map(item)
		)
	);
}

#[test]
fn a_loop_that_returns_no_more_than_it_takes_cannot_settle() {
	// Forcing copper bottles out of dismantled water bottles, which are filled with those bottles,
	// is a loop with no surplus: it can only run if something outside starts and refills it.
	let choices = RecipeChoices::from([(item("item_copper_bottle"), recipe("dismantler_copper_water_1"))]);
	let result = plan(
		&bundled(),
		&[target("item_copper_bottle", 60.0)],
		&choices,
		&only(&["item_liquid_water", "item_copper_nugget"]),
	);
	assert_eq!(
		result,
		Err(CalcError::Cycle(vec![
			recipe("dismantler_copper_water_1"),
			recipe("filling_bottled_copper_water"),
			recipe("dismantler_copper_water_1"),
		]))
	);
}

#[test]
fn an_only_set_that_cannot_make_the_target_is_a_typed_error() {
	// Nothing is supplied: iron powder needs a nugget, which needs iron ore, which no recipe makes.
	let result = plan(
		&Catalog::bundled().expect("bundled catalog"),
		&[target("item_iron_powder", 60.0)],
		&RecipeChoices::new(),
		&only(&[]),
	);
	assert_eq!(result, Err(CalcError::Unsupplied(vec![item("item_iron_ore")])));
}

#[test]
fn an_expanded_crucible_groups_two_half_machines_into_one_footprint() {
	let catalog = Catalog::bundled().expect("bundled catalog");
	let targets = [
		target("item_Ingredient_oil_1", 15.0),
		target("item_ranch_fodder_1", 15.0),
	];
	let choices = RecipeChoices::from([
		(item("item_Ingredient_oil_1"), recipe("pool_Ingredient_oil_1")),
		(item("item_ranch_fodder_1"), recipe("pool_ranch_fodder_1")),
	]);
	let policy = only(&[
		"item_corp_canolaflower_1",
		"item_liquid_water",
		"item_byproduct_potato_moss_1",
	]);
	let plan = plan(&catalog, &targets, &choices, &policy).expect("plan");
	assert_eq!(plan.hosts.get(&BuildingId("mix_pool_2".to_owned())), Some(&1));
	let totals = plan.totals(&catalog);
	assert_eq!(
		(totals.power_draw, totals.footprint_tiles),
		(100, 30),
		"one expanded crucible, not two reactor crucibles"
	);
}

#[test]
fn a_choice_must_name_a_recipe_that_makes_the_item() {
	let choices = RecipeChoices::from([(item("item_iron_nugget"), recipe("pool_copper_enr_1"))]);
	let result = plan(
		&Catalog::bundled().expect("bundled catalog"),
		&[target("item_iron_nugget", 60.0)],
		&choices,
		&InputPolicy::AllRaw,
	);
	assert_eq!(
		result,
		Err(CalcError::InvalidChoice {
			item: item("item_iron_nugget"),
			recipe: recipe("pool_copper_enr_1"),
		})
	);
}
