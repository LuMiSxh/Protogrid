// SPDX-License-Identifier: MPL-2.0
//! The run seed: every roll of a run comes from it, so one seed plays one run.

use super::*;

/// A reactor whose two outputs drain into tanks, running the recipe that makes two turbid gas
/// instead of its two clean gas in 50 percent of the crafts.
fn reactor_rig() -> (Rig, FacilityId, [(FacilityId, &'static str, f64); 2]) {
	let mut rig = Rig::new();
	let reactor = rig.place_at("gas_reactor_globe", (20, 20));
	rig.run(reactor, GAS_RECIPE);
	rig.place_at("relay_tower", (20, 16));
	let (first, second) = (
		rig.place_at("spawner", (15, 21)),
		rig.place_at("spawner", (15, 23)),
	);
	rig.link((first, SPAWNER_PIPE_OUT), (reactor, 0));
	rig.link((second, SPAWNER_PIPE_OUT), (reactor, 1));
	let (tank_a, tank_b) = (
		rig.place_at("fluid_tank", (30, 18)),
		rig.place_at("fluid_tank", (30, 26)),
	);
	rig.link((reactor, 2), (tank_a, 0));
	rig.link((reactor, 3), (tank_b, 0));
	(rig, reactor, [(first, GAS_A, 120.0), (second, GAS_B, 120.0)])
}

/// The clean and turbid gas a reactor made over `ticks` ticks of a run seeded `seed`, and the crafts it
/// began.
fn gas_after(seed: u64, ticks: u64) -> (u64, u64, u64) {
	let (mut rig, reactor, sources) = reactor_rig();
	let scenario = rig.scenario(&sources);
	let mut sim = TickSim::seeded(rig.session.blueprint(), rig.session.catalog(), &scenario, seed);
	sim.run(ticks);
	let machine = sim.state().facilities.remove(&reactor).expect("reactor");
	(
		machine.produced[&ItemId(CLEAN_GAS.to_owned())],
		machine.produced[&ItemId(TURBID_GAS.to_owned())],
		machine.consumed[&ItemId(GAS_A.to_owned())],
	)
}

#[test]
fn the_same_seed_plays_the_same_run() {
	let (mut rig, _, sources) = reactor_rig();
	let scenario = rig.scenario(&sources);
	let play = |seed| {
		let mut sim = TickSim::seeded(rig.session.blueprint(), rig.session.catalog(), &scenario, seed);
		sim.run(20_000);
		sim.state()
	};
	assert_eq!(play(42), play(42));
	assert_eq!(play(42).seed, 42);
}

#[test]
fn a_new_sim_rolls_from_the_default_seed() {
	let (mut rig, _, sources) = reactor_rig();
	assert_eq!(rig.ticks(&sources).state().seed, DEFAULT_SEED);
}

#[test]
fn a_chance_byproduct_is_rolled_per_craft_and_differs_by_seed() {
	let (_, turbid_42, _) = gas_after(42, 2_000);
	let (_, turbid_7, _) = gas_after(7, 2_000);
	assert_eq!((turbid_42, turbid_7), (12, 8));
}

#[test]
fn a_craft_makes_the_byproduct_instead_of_its_outputs_never_both() {
	let (clean, turbid, started) = gas_after(42, 100_000);
	assert_eq!(started, 992);
	// 991 crafts are done and the last is still running; each made exactly two gas of one kind.
	assert_eq!(clean + turbid, 2 * 991);
	assert_eq!((clean, turbid), (976, 1006));
}
