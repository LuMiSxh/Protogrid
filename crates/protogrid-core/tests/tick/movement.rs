// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::TilePath;
use protogrid_core::catalog::Layer;
use protogrid_core::sim::{Status, TickState};

fn positions(state: &TickState, conduit: ConduitId) -> Vec<f64> {
	state.conduits[&conduit]
		.items
		.iter()
		.map(|carried| carried.position)
		.collect()
}

#[test]
fn an_underground_outlet_touching_a_port_carries_the_lane_through() {
	let mut rig = Rig::new();
	let loader = rig.place_at("udpipe_loader_1", (10, 10));
	let unloader = rig.place_at("udpipe_unloader_1", (20, 10));
	let sink = rig.place_at("dumper_1", (23, 10));
	rig.place_at("power_diffuser_1", (20, 14));
	let source = rig.place_at("protogrid_spawner", (6, 11));
	rig.link((source, 1), (loader, 0));
	rig.session
		.call(
			Origin::User,
			Op::PairUnderground {
				inlet: loader,
				outlet: unloader,
			},
		)
		.expect("pair the underground units");

	let mut sim = rig.ticks(&[(source, "item_gas_inert", 30.0)]);
	sim.run(2000);
	assert!(
		sim.state().facilities[&sink]
			.consumed
			.get(&ItemId("item_gas_inert".to_owned()))
			.is_some_and(|&count| count > 0),
		"the gas crosses the underground and the direct touch at the outlet: sink={:?} loader={:?} unloader={:?} source={:?}",
		sim.state().facilities[&sink],
		sim.state().facilities[&loader],
		sim.state().facilities[&unloader],
		sim.state().facilities[&source]
	);
}

#[test]
fn an_item_moves_half_a_tile_a_second() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let sink = rig.place_at("loader_1", (10, 12));
	rig.link((source, UNLOADER_OUT), (sink, LOADER_IN));
	let belt = rig.conduit_to(sink, LOADER_IN);
	assert!(rig.tiles_of(belt) >= 8);

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	sim.run(1);
	assert_eq!(positions(&sim.state(), belt), [0.0]);
	sim.run(50);
	assert_eq!(positions(&sim.state(), belt), [0.5]);
	sim.run(100);
	assert_eq!(positions(&sim.state(), belt), [1.5, 0.5]);
}

#[test]
fn a_blocked_head_backs_the_queue_up_one_tile_apart() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, RECIPE);
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let belt = rig.conduit_to(furnace, MACHINE_IN);
	let length = rig.tiles_of(belt) as f64;

	let mut sim = rig.ticks(&[(source, POWDER, 30.0)]);
	sim.run(3000);
	let state = sim.state();
	let expected: Vec<f64> = (0..=length as u32)
		.map(|behind| length - f64::from(behind))
		.collect();
	assert_eq!(positions(&state, belt), expected);
	assert_eq!(state.facilities[&source].status, Status::Clogged);
	assert_eq!(state.facilities[&furnace].status, Status::Unpowered);
}

#[test]
fn an_oversupplied_belt_carries_the_lane_cap() {
	let mut rig = Rig::sheet("tick-source-sink");
	let (source, sink) = (rig.at((10, 2)), rig.at((10, 5)));
	let belt = rig.conduit_to(sink, LOADER_IN);
	let rates = rig.measured(&[(source, POWDER, 100.0)]);
	assert_rate(&rates, belt, POWDER, 30.0);
}

#[test]
fn a_pipe_carries_a_hundred_and_twenty_a_minute() {
	let mut rig = Rig::new();
	let pump = rig.place_at("protogrid_spawner", (10, 2));
	let tank = rig.place_at("liquid_storager_1", (16, 2));
	rig.link((pump, SPAWNER_PIPE_OUT), (tank, 0));
	let pipe = rig.conduit_to(tank, 0);
	let rates = rig.measured(&[(pump, "item_liquid_acid", 200.0)]);
	assert_rate(&rates, pipe, "item_liquid_acid", 120.0);
}

#[test]
fn a_belt_from_an_output_reaches_its_loader_and_not_the_bridge_it_touches() {
	let mut rig = Rig::new();
	let spawner = rig.place_at("protogrid_spawner", (0, 0));
	rig.place_at("log_connector", (1, 0));
	let loader = rig.place_at("loader_1", (4, 1));
	rig.session
		.call(
			Origin::User,
			Op::Connect {
				layer: Layer::Belt,
				from: PortRef {
					facility: spawner,
					port: UNLOADER_OUT,
				},
				to: PortRef {
					facility: loader,
					port: LOADER_IN,
				},
				path: TilePath::new(vec![
					Tile::new(1, 0),
					Tile::new(2, 0),
					Tile::new(3, 0),
					Tile::new(4, 0),
					Tile::new(5, 0),
				])
				.expect("path"),
			},
		)
		.expect("belt from the spawner to the loader");

	let mut sim = rig.ticks(&[(spawner, POWDER, 30.0)]);
	sim.run(600);
	assert_eq!(
		sim.state().facilities[&loader]
			.stored
			.get(&ItemId(POWDER.to_owned())),
		Some(&1)
	);
}
