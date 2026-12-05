// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::catalog::ItemId;
use protogrid_core::sim::{Status, TickState};
use protogrid_core::{FacilityId, Rotation};

fn entered(state: &TickState, conduit: ConduitId, item: &str) -> u64 {
	state.conduits[&conduit]
		.entered
		.get(&ItemId(item.to_owned()))
		.copied()
		.unwrap_or(0)
}

#[test]
fn a_splitter_serves_its_outputs_in_turn() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (20, 2));
	let splitter = rig.place_at("log_splitter", (21, 5));
	let (east, west) = (rig.furnace((26, 8), true), rig.furnace((14, 8), true));
	rig.link((source, UNLOADER_OUT), (splitter, UNIT_IN));
	rig.link((splitter, SPLITTER_E), (east, MACHINE_IN));
	rig.link((splitter, SPLITTER_W), (west, MACHINE_IN));
	let (to_east, to_west) = (rig.conduit_to(east, MACHINE_IN), rig.conduit_to(west, MACHINE_IN));

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	let mut served = Vec::new();
	let mut seen = (0, 0);
	for _ in 0..1500 {
		sim.step();
		let state = sim.state();
		let now = (entered(&state, to_east, POWDER), entered(&state, to_west, POWDER));
		if now.0 > seen.0 {
			served.push("east");
		}
		if now.1 > seen.1 {
			served.push("west");
		}
		seen = now;
	}
	assert_eq!(
		served[..8],
		["east", "west", "east", "west", "east", "west", "east", "west"]
	);
}

#[test]
fn a_splitter_between_two_machines_shares_evenly() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (20, 2));
	let splitter = rig.place_at("log_splitter", (21, 5));
	let (east, west) = (rig.furnace((26, 8), true), rig.furnace((14, 8), true));
	rig.link((source, UNLOADER_OUT), (splitter, UNIT_IN));
	rig.link((splitter, SPLITTER_E), (east, MACHINE_IN));
	rig.link((splitter, SPLITTER_W), (west, MACHINE_IN));
	let rates = rig.measured(&[(source, POWDER, 30.0)]);
	assert_rate(&rates, rig.conduit_to(east, MACHINE_IN), POWDER, 15.0);
	assert_rate(&rates, rig.conduit_to(west, MACHINE_IN), POWDER, 15.0);
}

#[test]
fn a_clogged_splitter_output_fills_its_stacks_and_passes_its_share_to_the_other() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (20, 2));
	let splitter = rig.place_at("log_splitter", (21, 5));
	let (east, west) = (rig.furnace((26, 8), true), rig.furnace((14, 8), false));
	rig.link((source, UNLOADER_OUT), (splitter, UNIT_IN));
	rig.link((splitter, SPLITTER_E), (east, MACHINE_IN));
	rig.link((splitter, SPLITTER_W), (west, MACHINE_IN));
	let powder = ItemId(POWDER.to_owned());
	let bar = ItemId(BAR.to_owned());
	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	// The west furnace has nowhere to put its bars: its output stack fills, then its input stack
	// behind it, and only then does the splitter see nothing to give it.
	let mut full = None;
	for _ in 0..30_000 {
		sim.step();
		let west = &sim.state().facilities[&west];
		if west.status == Status::Clogged
			&& west.inputs.get(&powder) == Some(&50)
			&& west.outputs.get(&bar) == Some(&50)
		{
			full = Some(sim.tick());
			break;
		}
	}
	assert!(full.is_some(), "the undrained furnace fills both of its stacks");
	// Let the run into it jam too: until its entry is blocked the splitter can still hand it items.
	sim.run(WARM_UP);
	assert_eq!(sim.state().facilities[&west].status, Status::Clogged);

	let rates = measured_after(&mut sim, 0, WINDOW);
	assert_rate(&rates, rig.conduit_to(east, MACHINE_IN), POWDER, 30.0);
	assert_rate(&rates, rig.conduit_to(west, MACHINE_IN), POWDER, 0.0);
}

#[test]
fn a_jam_before_a_filtering_port_stops_that_run() {
	let mut rig = Rig::new();
	let (source, unloaders) = mixed_source(&mut rig, (21, 7), &[POWDER, IRON]);
	let splitter = rig.place_at("log_splitter", (21, 9));
	let port = rig.place("log_conditioner", (26, 9), Rotation::Deg270);
	rig.filter(port, POWDER);
	let (east_sink, west_sink) = (
		rig.place_at("loader_1", (28, 12)),
		rig.place_at("loader_1", (15, 12)),
	);
	rig.link((source, CONVERGER_OUT), (splitter, UNIT_IN));
	rig.link((splitter, SPLITTER_E), (port, UNIT_IN));
	rig.link((port, UNIT_OUT), (east_sink, LOADER_IN));
	rig.link((splitter, SPLITTER_W), (west_sink, LOADER_IN));
	let jammed = rig.conduit_from(splitter, SPLITTER_E);
	let after_port = rig.conduit_to(east_sink, LOADER_IN);
	let west = rig.conduit_to(west_sink, LOADER_IN);
	let rates = rig.measured(&[(unloaders[0], POWDER, 10.0), (unloaders[1], IRON, 6.0)]);
	assert_rate(&rates, jammed, IRON, 0.0);
	assert_rate(&rates, after_port, POWDER, 0.0);
	assert_rate(&rates, west, POWDER, 10.0);
	assert_rate(&rates, west, IRON, 6.0);

	let mut sim = rig.ticks(&[(unloaders[0], POWDER, 10.0), (unloaders[1], IRON, 6.0)]);
	sim.run(WARM_UP);
	assert!(
		!sim.state().conduits[&jammed].items.is_empty(),
		"the jammed run fills up and holds its items"
	);
}

/// A converger at `(x, y)` fed from the north and west by one spawner for each of `items`, the way a
/// source that delivers several items looks. Returns the converger and the spawners in item order.
fn mixed_source(rig: &mut Rig, (x, y): (i32, i32), items: &[&str]) -> (FacilityId, Vec<FacilityId>) {
	let converger = rig.place_at("log_converger", (x, y));
	let feeds = [(x, y - 3), (x - 7, y - 1)];
	let spawners = feeds
		.into_iter()
		.take(items.len())
		.enumerate()
		.map(|(index, at)| {
			let port = if index == 0 { CONVERGER_N } else { CONVERGER_W };
			let spawner = rig.place("protogrid_spawner", at, Rotation::Deg90);
			rig.link((spawner, UNLOADER_OUT), (converger, port));
			spawner
		})
		.collect();
	(converger, spawners)
}

/// A splitter has one hand-out pointer, as the game's does (Luca-confirmed): two items that arrive
/// alternately at equal rates each land on a single output, instead of being shared evenly the way the
/// steady-state solver shares them.
#[test]
fn items_arriving_in_lockstep_lock_to_one_output_each() {
	let mut rig = Rig::new();
	let (source, unloaders) = mixed_source(&mut rig, (21, 7), &[POWDER, IRON]);
	let splitter = rig.place_at("log_splitter", (21, 9));
	let (east_sink, west_sink) = (
		rig.place_at("loader_1", (28, 12)),
		rig.place_at("loader_1", (15, 12)),
	);
	rig.link((source, CONVERGER_OUT), (splitter, UNIT_IN));
	rig.link((splitter, SPLITTER_E), (east_sink, LOADER_IN));
	rig.link((splitter, SPLITTER_W), (west_sink, LOADER_IN));
	let (east, west) = (
		rig.conduit_to(east_sink, LOADER_IN),
		rig.conduit_to(west_sink, LOADER_IN),
	);

	let mut sim = rig.ticks(&[(unloaders[0], POWDER, 10.0), (unloaders[1], IRON, 10.0)]);
	sim.run(6000);
	let state = sim.state();
	assert_eq!(
		(
			entered(&state, east, POWDER),
			entered(&state, east, IRON),
			entered(&state, west, POWDER),
			entered(&state, west, IRON),
		),
		(1, 18, 18, 0)
	);
}
