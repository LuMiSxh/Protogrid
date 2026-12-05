// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::catalog::ItemId;
use protogrid_core::sim::{Prime, Status};

#[test]
fn a_primed_machine_starts_from_the_item_it_holds() {
	let mut rig = Rig::new();
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, RECIPE);
	rig.place_at("power_pole_2", (14, 6));
	let sink = rig.place_at("loader_1", (9, 11));
	rig.link((furnace, MACHINE_OUT), (sink, LOADER_IN));

	let mut scenario = Scenario::default();
	scenario.primes.insert(
		furnace,
		Prime {
			item: ItemId(POWDER.to_owned()),
			count: 25,
		},
	);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(400);
	assert!(
		sim.state().facilities[&furnace]
			.produced
			.get(&ItemId(BAR.to_owned()))
			.is_some_and(|&count| count > 0),
		"the primed powder became bars"
	);
	assert_eq!(
		sim.state().facilities[&furnace].status,
		Status::Running,
		"the primed machine keeps running"
	);
}

#[test]
fn a_machine_crafts_for_the_recipe_duration_and_hands_out_its_product() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.furnace((10, 6), true);
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	let powder = ItemId(POWDER.to_owned());
	let bar = ItemId(BAR.to_owned());
	let mut started = None;
	let mut finished = None;
	for _ in 0..1500 {
		sim.step();
		let machine = &sim.state().facilities[&furnace];
		started = started.or(machine.consumed.contains_key(&powder).then(|| sim.tick()));
		finished = finished.or(machine.produced.contains_key(&bar).then(|| sim.tick()));
	}
	let (started, finished) = (started.expect("started"), finished.expect("finished"));
	assert_eq!(finished - started, 100);
}

#[test]
fn a_straight_chain_carries_the_recipe_rate() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.furnace((10, 6), true);
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let belt = rig.conduit_to(furnace, MACHINE_IN);
	let out = rig.conduit_from(furnace, MACHINE_OUT);
	let rates = rig.measured(&[(source, POWDER, 30.0)]);
	assert_rate(&rates, belt, POWDER, 30.0);
	assert_rate(&rates, out, BAR, 30.0);
}

#[test]
fn a_starved_machine_runs_at_half_speed() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.furnace((10, 6), true);
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let belt = rig.conduit_to(furnace, MACHINE_IN);
	let out = rig.conduit_from(furnace, MACHINE_OUT);
	let rates = rig.measured(&[(source, POWDER, 15.0)]);
	assert_rate(&rates, belt, POWDER, 15.0);
	assert_rate(&rates, out, BAR, 15.0);

	let mut sim = rig.ticks(&[(source, POWDER, 15.0)]);
	sim.run(WARM_UP);
	let starved = (0..400).any(|_| {
		sim.step();
		matches!(sim.state().facilities[&furnace].status, Status::Starved { .. })
	});
	assert!(starved, "the undersupplied machine is starved at some tick");
}

#[test]
fn a_machine_short_of_one_input_is_starved_for_only_that_item() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, COPPER_RECIPE);
	rig.place_at("power_pole_2", (14, 6));
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let ore = ItemId(COPPER_ORE.to_owned());
	let water = ItemId(WATER.to_owned());

	let mut sim = rig.ticks(&[(source, COPPER_ORE, 30.0)]);
	sim.run(u64::from(STARVE_AFTER_TICKS));
	assert_eq!(
		sim.state().facilities[&furnace].status,
		Status::Starved {
			missing: vec![ore.clone(), water.clone()]
		}
	);

	sim.run(12_000);
	let machine = &sim.state().facilities[&furnace];
	assert_eq!(machine.inputs[&ore], 50, "the ore it can use fills one stack");
	assert_eq!(machine.status, Status::Starved { missing: vec![water] });
	assert!(
		machine.produced.is_empty(),
		"nothing is crafted without the water"
	);
}
