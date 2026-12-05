// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::sim::Status;

/// Applies `blueprint` to the running simulation with `scenario`, as an edit during Simulate does.
fn update(sim: &mut TickSim, blueprint: &protogrid_core::Blueprint, catalog: &Catalog, scenario: Scenario) {
	sim.update(blueprint, catalog, &scenario);
}

#[test]
fn a_source_rate_change_mid_run_keeps_the_tick_and_takes_effect_from_the_next_one() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let sink = rig.place_at("loader_1", (10, 5));
	rig.link((source, UNLOADER_OUT), (sink, LOADER_IN));
	let belt = rig.conduit_to(sink, LOADER_IN);
	rig.configure(source, Some(POWDER));

	let mut sim = rig.ticks(&[(source, POWDER, 15.0)]);
	sim.run(WARM_UP);
	let slow = measured_after(&mut sim, 0, WINDOW);
	assert_rate(&slow, belt, POWDER, 15.0);
	let tick = sim.tick();

	let faster = Scenario {
		sources: BTreeMap::from([(source, 30.0)]),
		..Scenario::default()
	};
	update(&mut sim, rig.session.blueprint(), rig.session.catalog(), faster);
	assert_eq!(sim.tick(), tick, "the rate change keeps the tick");
	let fast = measured_after(&mut sim, 0, WINDOW);
	assert_rate(&fast, belt, POWDER, 30.0);
}

#[test]
fn a_control_port_limit_change_applies_to_the_running_simulation() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let port = rig.place("log_conditioner", (10, 5), Rotation::Deg270);
	rig.limit(port, 18);
	let sink = rig.place_at("loader_1", (10, 8));
	rig.link((source, UNLOADER_OUT), (port, UNIT_IN));
	rig.link((port, UNIT_OUT), (sink, LOADER_IN));
	let after_port = rig.conduit_to(sink, LOADER_IN);
	rig.configure(source, Some(POWDER));

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	sim.run(WARM_UP);
	let gated = measured_after(&mut sim, 0, WINDOW);
	assert_rate(&gated, after_port, POWDER, 18.0);
	let tick = sim.tick();

	rig.limit(port, 30);
	let scenario = rig.scenario(&[(source, POWDER, 30.0)]);
	update(&mut sim, rig.session.blueprint(), rig.session.catalog(), scenario);
	assert_eq!(sim.tick(), tick, "the limit change keeps the tick");
	let open = measured_after(&mut sim, 0, WINDOW);
	assert_rate(&open, after_port, POWDER, 30.0);
}

#[test]
fn a_recipe_change_keeps_the_buffers_it_still_uses_and_restarts_the_craft() {
	let mut rig = Rig::new();
	let source = rig.place("protogrid_spawner", (11, 2), Rotation::Deg90);
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, MOSS_RECIPE);
	rig.place_at("power_pole_2", (14, 6));
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	rig.configure(source, Some(MOSS));
	let moss = ItemId(MOSS.to_owned());
	let carbon = ItemId(CARBON.to_owned());

	let mut sim = rig.ticks(&[(source, MOSS, 30.0)]);
	sim.run(1000);
	let before = sim.state();
	assert_eq!(before.facilities[&furnace].outputs[&carbon], 5);
	assert_eq!(before.facilities[&furnace].produced[&carbon], 5);
	assert_eq!(before.facilities[&furnace].progress, 0.99, "a craft is running");
	let tick = sim.tick();

	rig.run(furnace, MOSS_RECIPE_2);
	let scenario = rig.scenario(&[(source, MOSS, 30.0)]);
	update(&mut sim, rig.session.blueprint(), rig.session.catalog(), scenario);
	assert_eq!(sim.tick(), tick, "the recipe change keeps the tick");
	let after = sim.state();
	let machine = &after.facilities[&furnace];
	assert_eq!(
		machine.outputs.get(&carbon).copied().unwrap_or(0),
		5,
		"the carbon material is still a product, so the stack stays"
	);
	assert_eq!(
		machine.inputs.get(&moss).copied().unwrap_or(0),
		0,
		"the moss the new recipe does not take is dropped"
	);
	assert_eq!(machine.progress, 0.0, "the changed recipe restarts the craft");
	assert_eq!(
		machine.status,
		Status::Running,
		"an emptied buffer gets the grace period before it reads starved"
	);

	sim.run(u64::from(STARVE_AFTER_TICKS));
	let machine = &sim.state().facilities[&furnace];
	assert_eq!(
		machine.status,
		Status::Starved {
			missing: vec![ItemId(MOSS_2.to_owned())]
		},
		"the new recipe is still short after the grace period"
	);

	sim.run(1000);
	let machine = &sim.state().facilities[&furnace];
	assert_eq!(
		machine.produced[&carbon], before.facilities[&furnace].produced[&carbon],
		"nothing is crafted without the new recipe's plant"
	);
	assert_eq!(machine.outputs[&carbon], 5);
}

#[test]
fn deleting_a_machine_mid_run_keeps_the_tick_and_drops_its_state() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.furnace((10, 6), true);
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let belt = rig.conduit_to(furnace, MACHINE_IN);
	let out = rig.conduit_from(furnace, MACHINE_OUT);
	rig.configure(source, Some(POWDER));

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	sim.run(WARM_UP);
	let tick = sim.tick();
	let eaten = sim.state().facilities[&furnace].consumed[&ItemId(POWDER.to_owned())];

	rig.session
		.call(
			Origin::User,
			Op::Delete {
				facilities: vec![furnace],
				conduits: Vec::new(),
			},
		)
		.expect("delete the furnace");
	let scenario = rig.scenario(&[(source, POWDER, 30.0)]);
	update(&mut sim, rig.session.blueprint(), rig.session.catalog(), scenario);
	assert_eq!(sim.tick(), tick, "the deletion keeps the tick");
	let state = sim.state();
	assert!(!state.facilities.contains_key(&furnace), "its state is gone");
	assert!(!state.conduits.contains_key(&belt), "the belt into it is gone");
	assert!(!state.conduits.contains_key(&out), "its output run is gone");
	assert!(
		state.facilities[&source].produced[&ItemId(POWDER.to_owned())] >= eaten,
		"the surviving source keeps its counters"
	);
	sim.run(100);
	assert_eq!(sim.tick(), tick + 100, "the simulation runs on");
}

#[test]
fn deleting_a_conduit_mid_run_keeps_the_tick_and_the_facilities() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let sink = rig.place_at("loader_1", (10, 5));
	rig.link((source, UNLOADER_OUT), (sink, LOADER_IN));
	let belt = rig.conduit_to(sink, LOADER_IN);
	rig.configure(source, Some(POWDER));
	let powder = ItemId(POWDER.to_owned());

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	sim.run(WARM_UP);
	let tick = sim.tick();
	let before = sim.state();
	let eaten = before.facilities[&sink].stored[&powder];
	assert!(eaten > 0, "the sink took items over the belt");
	assert!(!before.conduits[&belt].items.is_empty(), "the belt holds items");

	rig.session
		.call(Origin::User, Op::Disconnect { conduit: belt })
		.expect("disconnect the belt");
	let scenario = rig.scenario(&[(source, POWDER, 30.0)]);
	update(&mut sim, rig.session.blueprint(), rig.session.catalog(), scenario);
	assert_eq!(sim.tick(), tick, "the disconnection keeps the tick");
	let state = sim.state();
	assert!(!state.conduits.contains_key(&belt), "the belt's state is gone");
	assert_eq!(
		state.facilities[&sink].stored[&powder], eaten,
		"the surviving sink keeps its counters"
	);
	sim.run(100);
	assert_eq!(sim.tick(), tick + 100, "the simulation runs on");
	assert_eq!(
		sim.state().facilities[&sink].stored[&powder],
		eaten,
		"no more items reach the sink"
	);
}

#[test]
fn a_facility_added_mid_run_starts_at_its_own_tick_zero_while_the_run_counts_on() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let sink = rig.place_at("loader_1", (10, 5));
	rig.link((source, UNLOADER_OUT), (sink, LOADER_IN));
	let belt = rig.conduit_to(sink, LOADER_IN);
	rig.configure(source, Some(POWDER));
	let powder = ItemId(POWDER.to_owned());

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	sim.run(WARM_UP);
	let tick = sim.tick();
	let before = sim.state();
	assert!(before.facilities[&sink].stored[&powder] > 0);
	assert!(!before.conduits[&belt].items.is_empty());

	let added = rig.place_at("protogrid_spawner", (30, 2));
	let added_sink = rig.place_at("loader_1", (30, 5));
	rig.link((added, UNLOADER_OUT), (added_sink, LOADER_IN));
	rig.configure(added, Some(POWDER));
	let scenario = rig.scenario(&[(source, POWDER, 30.0), (added, POWDER, 30.0)]);
	update(&mut sim, rig.session.blueprint(), rig.session.catalog(), scenario);
	assert_eq!(sim.tick(), tick, "the addition keeps the tick");
	let state = sim.state();
	assert!(
		state.facilities[&added].produced.is_empty() && state.facilities[&added_sink].stored.is_empty(),
		"the added facilities start at their own tick 0"
	);
	assert_eq!(
		state.conduits[&belt].items, before.conduits[&belt].items,
		"the running belt keeps its items"
	);
	assert_eq!(
		state.facilities[&sink].stored[&powder], before.facilities[&sink].stored[&powder],
		"the running chain keeps its counters"
	);

	sim.run(1500);
	let state = sim.state();
	assert_eq!(state.tick, tick + 1500);
	assert!(
		state.facilities[&added].produced[&powder] > 0,
		"the new chain runs"
	);
}
