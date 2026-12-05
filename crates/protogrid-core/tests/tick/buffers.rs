// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::catalog::ItemId;
use protogrid_core::sim::Status;

#[test]
fn an_output_stack_of_fifty_clogs_a_machine_for_good() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.furnace((10, 6), false);
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let bar = ItemId(BAR.to_owned());

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	let mut filled = None;
	for _ in 0..12_000 {
		sim.step();
		let machine = &sim.state().facilities[&furnace];
		let held = machine.outputs.get(&bar).copied().unwrap_or(0);
		assert!(held <= 50, "an output stack never holds more than 50");
		if held == 50 {
			filled = Some((sim.tick(), machine.status.clone()));
			break;
		}
	}
	let (at, status) = filled.expect("the blocked output fills its stack");
	assert_eq!(
		status,
		Status::Clogged,
		"clogged on the tick the stack fills at {at}"
	);

	sim.run(1000);
	let machine = &sim.state().facilities[&furnace];
	assert_eq!(machine.outputs[&bar], 50, "no fifty-first bar is ever made");
	assert_eq!(machine.produced[&bar], 50);
	assert_eq!(machine.status, Status::Clogged);
}

#[test]
fn each_output_item_keeps_its_own_stack_of_fifty() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let pump = rig.place_at("protogrid_spawner", (2, 7));
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, COPPER_RECIPE);
	rig.place_at("power_pole_2", (10, 10));
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	rig.link((pump, SPAWNER_PIPE_OUT), (furnace, 3));
	let nugget = ItemId(NUGGET.to_owned());
	let sewage = ItemId(SEWAGE.to_owned());

	let mut sim = rig.ticks(&[(source, COPPER_ORE, 30.0), (pump, WATER, 120.0)]);
	let mut full = None;
	for _ in 0..12_000 {
		sim.step();
		let machine = &sim.state().facilities[&furnace];
		let held = |item: &ItemId| machine.outputs.get(item).copied().unwrap_or(0);
		assert!(
			held(&nugget) <= 50 && held(&sewage) <= 50,
			"each output stack holds at most 50"
		);
		if held(&nugget) == 50 && held(&sewage) == 50 {
			full = Some(machine.status.clone());
			break;
		}
	}
	assert_eq!(
		full,
		Some(Status::Clogged),
		"both output stacks fill and the machine clogs"
	);

	sim.run(1000);
	let machine = &sim.state().facilities[&furnace];
	assert_eq!(machine.outputs[&nugget], 50);
	assert_eq!(machine.outputs[&sewage], 50);
	assert_eq!(machine.produced[&nugget], 50);
	assert_eq!(machine.produced[&sewage], 50);
}

#[test]
fn an_input_stack_of_fifty_while_crafts_go_on_is_overfed() {
	let mut rig = Rig::new();
	let (first, second) = (
		rig.place_at("protogrid_spawner", (8, 2)),
		rig.place_at("protogrid_spawner", (15, 2)),
	);
	let furnace = rig.furnace((10, 6), true);
	rig.link((first, UNLOADER_OUT), (furnace, MACHINE_IN));
	rig.link((second, UNLOADER_OUT), (furnace, MACHINE_IN + 1));
	let powder = ItemId(POWDER.to_owned());
	let bar = ItemId(BAR.to_owned());

	let mut sim = rig.ticks(&[(first, POWDER, 30.0), (second, POWDER, 30.0)]);
	let mut saturated = None;
	for _ in 0..12_000 {
		sim.step();
		let machine = &sim.state().facilities[&furnace];
		let held = machine.inputs.get(&powder).copied().unwrap_or(0);
		assert!(held <= 50, "an input stack never holds more than 50");
		if held == 50 {
			saturated = Some(machine.status.clone());
			break;
		}
	}
	assert_eq!(
		saturated,
		Some(Status::Overfed),
		"an input at 50 while crafts go on is overfed"
	);

	let before = sim.state().facilities[&furnace].produced[&bar];
	sim.run(1000);
	let machine = &sim.state().facilities[&furnace];
	assert!(
		machine.produced[&bar] > before,
		"the overfed machine keeps crafting"
	);
	assert_eq!(machine.inputs[&powder], 50);
	assert_eq!(machine.status, Status::Overfed);
}

#[test]
fn two_input_stacks_of_fifty_are_capped_independently() {
	let mut rig = Rig::new();
	let (first, second) = (
		rig.place_at("protogrid_spawner", (8, 2)),
		rig.place_at("protogrid_spawner", (15, 2)),
	);
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, COPPER_RECIPE);
	rig.place_at("power_pole_2", (13, 10));
	let pump = rig.place_at("protogrid_spawner", (2, 7));
	let loader = rig.place_at("loader_1", (9, 12));
	rig.link((furnace, MACHINE_OUT), (loader, LOADER_IN));
	let tank = rig.place_at("liquid_storager_1", (14, 6));
	rig.link((furnace, 7), (tank, 0));
	rig.link((first, UNLOADER_OUT), (furnace, MACHINE_IN));
	rig.link((second, UNLOADER_OUT), (furnace, MACHINE_IN + 1));
	rig.link((pump, SPAWNER_PIPE_OUT), (furnace, 3));
	let ore = ItemId(COPPER_ORE.to_owned());
	let water = ItemId(WATER.to_owned());
	let nugget = ItemId(NUGGET.to_owned());
	let sewage = ItemId(SEWAGE.to_owned());

	let mut sim = rig.ticks(&[
		(first, COPPER_ORE, 30.0),
		(second, COPPER_ORE, 30.0),
		(pump, WATER, 120.0),
	]);
	let mut saturated = None;
	for _ in 0..12_000 {
		sim.step();
		let machine = &sim.state().facilities[&furnace];
		let held = |item: &ItemId| machine.inputs.get(item).copied().unwrap_or(0);
		assert!(
			held(&ore) <= 50 && held(&water) <= 50,
			"each input stack holds at most 50"
		);
		if held(&ore) == 50 && held(&water) == 50 {
			saturated = Some(machine.status.clone());
			break;
		}
	}
	assert_eq!(
		saturated,
		Some(Status::Overfed),
		"both inputs reach their own stack of 50"
	);

	let before = sim.state().facilities[&furnace].produced[&nugget];
	sim.run(1000);
	let machine = &sim.state().facilities[&furnace];
	assert!(
		machine.produced[&nugget] > before,
		"crafts go on with both inputs full"
	);
	assert_eq!(machine.inputs[&ore], 50);
	assert_eq!(machine.inputs[&water], 50);
	assert_eq!(
		machine.outputs.get(&sewage).copied().unwrap_or(0),
		0,
		"the pipe output drains"
	);
}

#[test]
fn a_craft_that_would_overflow_an_output_does_not_start() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let grinder = rig.place_at("grinder_1", (10, 6));
	rig.run(grinder, FLOUR_RECIPE);
	rig.place_at("power_pole_2", (14, 6));
	rig.link((source, UNLOADER_OUT), (grinder, MACHINE_IN));
	let flour = ItemId(FLOUR.to_owned());

	let mut sim = rig.ticks(&[(source, RYE, 30.0)]);
	let mut filled = None;
	for _ in 0..12_000 {
		sim.step();
		let machine = &sim.state().facilities[&grinder];
		let held = machine.outputs.get(&flour).copied().unwrap_or(0);
		assert!(held <= 50, "three at a time never puts more than 50 in the stack");
		if held == 48 {
			filled = Some(machine.status.clone());
			break;
		}
	}
	assert_eq!(
		filled,
		Some(Status::Clogged),
		"48 plus three no longer fits a stack of 50"
	);

	sim.run(1000);
	let machine = &sim.state().facilities[&grinder];
	assert_eq!(machine.outputs[&flour], 48);
	assert_eq!(machine.produced[&flour], 48);
}

#[test]
fn a_byproduct_stops_at_a_stack_of_fifty() {
	let mut rig = Rig::new();
	let reactor = rig.place_at("gas_reactor_1", (20, 20));
	rig.run(reactor, GAS_RECIPE);
	rig.place_at("power_pole_2", (20, 16));
	let port = rig.place("log_pipe_conditioner", (25, 23), Rotation::Deg270);
	rig.filter(port, CLEAN_GAS);
	let tank = rig.place_at("liquid_storager_1", (30, 22));
	rig.link((port, UNIT_OUT), (tank, 0));
	let (first, second) = (
		rig.place_at("protogrid_spawner", (15, 21)),
		rig.place_at("protogrid_spawner", (15, 23)),
	);
	rig.link((first, SPAWNER_PIPE_OUT), (reactor, 0));
	rig.link((second, SPAWNER_PIPE_OUT), (reactor, 1));
	let turbid = ItemId(TURBID_GAS.to_owned());
	let clean = ItemId(CLEAN_GAS.to_owned());

	let mut sim = rig.ticks(&[(first, GAS_A, 120.0), (second, GAS_B, 120.0)]);
	let mut filled = None;
	for _ in 0..12_000 {
		sim.step();
		let machine = &sim.state().facilities[&reactor];
		let held = machine.outputs.get(&turbid).copied().unwrap_or(0);
		assert!(held <= 50, "the byproduct stack holds at most 50");
		if held == 50 {
			filled = Some(machine.status.clone());
			break;
		}
	}
	assert_eq!(
		filled,
		Some(Status::Clogged),
		"the byproduct fills its own stack and clogs"
	);

	sim.run(1000);
	let machine = &sim.state().facilities[&reactor];
	assert_eq!(machine.outputs[&turbid], 50);
	assert_eq!(machine.produced[&turbid], 50);
	assert_eq!(
		machine.outputs.get(&clean).copied().unwrap_or(0),
		0,
		"the product still leaves"
	);
}
