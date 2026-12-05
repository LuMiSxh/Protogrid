// SPDX-License-Identifier: MPL-2.0
//! How a facility hands several buffered products to its output belts: one per belt in parallel, and
//! what is left over waits for the next free belt.

use super::*;

use protogrid_core::catalog::ItemId;
use protogrid_core::sim::TickState;

const GRASS: &str = "item_plant_grass_1";
/// Two carbon per craft, so one batch fills two belts at once.
const CARBON_BATCH_RECIPE: &str = "furnance_carbon_material_5";
const LIQUID_COPPER_ENR: &str = "item_liquid_copper_enr";
const HETONITE: &str = "item_copper_enr";

fn entered(state: &TickState, conduit: ConduitId, item: &str) -> u64 {
	state.conduits[&conduit]
		.entered
		.get(&ItemId(item.to_owned()))
		.copied()
		.unwrap_or(0)
}

fn counts(state: &TickState, belts: &[ConduitId], item: &str) -> Vec<u64> {
	belts.iter().map(|&belt| entered(state, belt, item)).collect()
}

/// Connects `ports` of `facility` to depot loaders, one after the other, and returns their conduits.
fn drained(rig: &mut Rig, facility: FacilityId, ports: &[usize]) -> Vec<ConduitId> {
	ports
		.iter()
		.enumerate()
		.map(|(index, &port)| {
			let loader = rig.place_at("loader_1", (6 + index as i32 * 4, 12));
			rig.link((facility, port), (loader, LOADER_IN));
			rig.conduit_to(loader, LOADER_IN)
		})
		.collect()
}

#[test]
fn two_products_leave_on_two_belts_in_the_same_tick() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, CARBON_BATCH_RECIPE);
	rig.place_at("power_pole_2", (14, 6));
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let belts = drained(
		&mut rig,
		furnace,
		&[MACHINE_OUT, MACHINE_OUT + 1, MACHINE_OUT + 2],
	);
	let mut sim = rig.ticks(&[(source, GRASS, 30.0)]);
	let mut served: Vec<(u64, usize)> = Vec::new();
	let mut seen = [0, 0, 0];
	for _ in 0..1500 {
		sim.step();
		let now = counts(&sim.state(), &belts, CARBON);
		for (index, count) in now.iter().enumerate() {
			if *count > seen[index] {
				served.push((sim.tick(), index));
			}
		}
		seen = [now[0], now[1], now[2]];
		if served.len() >= 4 {
			break;
		}
	}
	assert!(served.len() >= 4, "the furnace makes at least four carbon");
	assert_eq!(
		served[..2].iter().map(|(_, belt)| *belt).collect::<Vec<_>>(),
		vec![0, 1],
		"the batch takes the first two belts"
	);
	assert_eq!(served[0].0, served[1].0, "both products leave on the same tick");
	let unused = served
		.iter()
		.find(|(_, belt)| *belt == 2)
		.expect("the unused belt takes an item");
	assert!(unused.0 > served[0].0, "it joins a later batch");
	assert_eq!(unused.0, served[2].0, "the next batch starts on the unused belt");
}

#[test]
fn a_product_left_over_waits_for_the_next_free_belt() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let grinder = rig.place_at("grinder_1", (10, 6));
	rig.run(grinder, FLOUR_RECIPE);
	rig.place_at("power_pole_2", (14, 6));
	rig.link((source, UNLOADER_OUT), (grinder, MACHINE_IN));
	let belts = drained(&mut rig, grinder, &[3, 4]);
	let flour = ItemId(FLOUR.to_owned());
	let mut sim = rig.ticks(&[(source, RYE, 15.0)]);
	let mut full = None;
	for _ in 0..1500 {
		sim.step();
		let state = sim.state();
		let counts = counts(&state, &belts, FLOUR);
		if counts.iter().sum::<u64>() == 2 {
			full = Some((sim.tick(), counts, state.facilities[&grinder].outputs[&flour]));
			break;
		}
	}
	let (first, first_counts, held) = full.expect("the grinder makes flour");
	assert_eq!(first_counts, [1, 1], "the first two products take one belt each");
	assert_eq!(held, 1, "the third product waits in the output buffer");
	let third = (0..400).find_map(|_| {
		sim.step();
		let now = counts(&sim.state(), &belts, FLOUR);
		(now.iter().sum::<u64>() == 3).then_some((sim.tick(), now))
	});
	let (next, next_counts) = third.expect("the waiting product leaves");
	assert!(next > first, "it waits for a belt to free");
	assert_eq!(next_counts, [2, 1], "it continues after the belt served last");
}

#[test]
fn a_single_product_alternates_its_belts() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, RECIPE);
	rig.place_at("power_pole_2", (14, 6));
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let belts = drained(&mut rig, furnace, &[MACHINE_OUT, MACHINE_OUT + 1]);
	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	let mut served: Vec<usize> = Vec::new();
	let mut seen = [0, 0];
	for _ in 0..1500 {
		sim.step();
		let now = counts(&sim.state(), &belts, BAR);
		for (index, count) in now.iter().enumerate() {
			if *count > seen[index] {
				served.push(index);
			}
		}
		seen = [now[0], now[1]];
	}
	assert_eq!(served[..6], [0, 1, 0, 1, 0, 1]);
}

#[test]
fn belt_and_pipe_outputs_round_robin_independently() {
	let mut rig = Rig::new();
	let pool = rig.place_at("mix_pool_1", (20, 20));
	rig.run(pool, "pool_copper_enr_1");
	rig.place_at("power_pole_2", (17, 20));
	let iron = rig.place_at("protogrid_spawner", (18, 15));
	rig.link((iron, UNLOADER_OUT), (pool, 0));
	let liquid = rig.place_at("protogrid_spawner", (14, 23));
	rig.link((liquid, SPAWNER_PIPE_OUT), (pool, 2));
	let (belt_a, belt_b) = (
		rig.place_at("loader_1", (17, 29)),
		rig.place_at("loader_1", (25, 29)),
	);
	rig.link((pool, 4), (belt_a, LOADER_IN));
	rig.link((pool, 5), (belt_b, LOADER_IN));
	let (tank_a, tank_b) = (
		rig.place_at("liquid_storager_1", (28, 17)),
		rig.place_at("liquid_storager_1", (28, 25)),
	);
	rig.link((pool, 6), (tank_a, 0));
	rig.link((pool, 7), (tank_b, 0));
	let belts = [
		rig.conduit_to(belt_a, LOADER_IN),
		rig.conduit_to(belt_b, LOADER_IN),
	];
	let pipes = [rig.conduit_to(tank_a, 0), rig.conduit_to(tank_b, 0)];
	let mut sim = rig.ticks(&[(iron, IRON, 30.0), (liquid, LIQUID_COPPER_ENR, 60.0)]);
	let done = (0..6000).find_map(|_| {
		sim.step();
		let state = sim.state();
		let sewage = counts(&state, &pipes, SEWAGE);
		(sewage.iter().sum::<u64>() == 10).then(|| (counts(&state, &belts, HETONITE), sewage))
	});
	assert_eq!(
		done.expect("the crucible makes hetonite and sewage"),
		(vec![5, 5], vec![5, 5]),
		"each layer alternates its own two outputs"
	);
}

#[test]
fn a_pipe_output_does_not_skip_a_belt_turn() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let pump = rig.place_at("protogrid_spawner", (2, 7));
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, COPPER_RECIPE);
	rig.place_at("power_pole_2", (10, 10));
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	rig.link((pump, SPAWNER_PIPE_OUT), (furnace, 3));
	let (first, second) = (
		rig.place_at("loader_1", (2, 14)),
		rig.place_at("loader_1", (14, 14)),
	);
	rig.link((furnace, MACHINE_OUT), (first, LOADER_IN));
	rig.link((furnace, MACHINE_OUT + 1), (second, LOADER_IN));
	let belts = [
		rig.conduit_to(first, LOADER_IN),
		rig.conduit_to(second, LOADER_IN),
	];
	let tank = rig.place_at("liquid_storager_1", (18, 6));
	rig.link((furnace, 7), (tank, 0));
	let pipe = rig.conduit_to(tank, 0);
	let mut sim = rig.ticks(&[(source, COPPER_ORE, 30.0), (pump, WATER, 120.0)]);
	let done = (0..6000).find_map(|_| {
		sim.step();
		(entered(&sim.state(), pipe, SEWAGE) == 10).then(|| counts(&sim.state(), &belts, NUGGET))
	});
	assert_eq!(
		done.expect("the furnace makes nuggets and sewage"),
		[5, 5],
		"the pipe output leaves the belt rotation alone"
	);
}
