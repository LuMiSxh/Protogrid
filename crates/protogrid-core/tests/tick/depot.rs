// SPDX-License-Identifier: MPL-2.0
//! The shared depot pool: external supplies, loaders, unloaders, the PAC stores and per-sheet access.

use super::*;

use protogrid_core::sim::{DEFAULT_SUPPLY, Supplies, TickSim};

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

fn stock(state: &protogrid_core::sim::TickState, id: &str) -> f64 {
	state.depot.stock.get(&item(id)).copied().unwrap_or(0.0)
}

#[test]
fn a_minute_of_external_supply_fills_an_empty_sheet_with_its_extracted_solids() {
	let rig = Rig::new();
	let scenario = Scenario::default();
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(60 * u64::from(TICKS_PER_SECOND));
	let state = sim.state();
	assert!((stock(&state, "item_iron_ore") - DEFAULT_SUPPLY).abs() < 0.01);
	assert!((stock(&state, "item_copper_ore") - DEFAULT_SUPPLY).abs() < 0.01);
	assert_eq!(stock(&state, WATER), 0.0, "a fluid has no default supply");
	assert_eq!(
		stock(&state, "item_gas_inert"),
		0.0,
		"a gas has no default supply"
	);
	assert!((state.depot.supplied[&item("item_iron_ore")] - DEFAULT_SUPPLY).abs() < 0.01);
}

#[test]
fn an_explicit_supply_overrides_a_default_and_a_made_item_can_be_added() {
	let rig = Rig::new();
	let mut supplies = Supplies::default();
	supplies.rates.insert(item("item_iron_ore"), 0.0);
	supplies.rates.insert(item(POWDER), 120.0);
	let scenario = Scenario {
		supplies,
		..Scenario::default()
	};
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(60 * u64::from(TICKS_PER_SECOND));
	let state = sim.state();
	assert_eq!(
		stock(&state, "item_iron_ore"),
		0.0,
		"an explicit zero disables the default"
	);
	assert!((stock(&state, POWDER) - 120.0).abs() < 0.01);
}

#[test]
fn a_depot_loader_deposits_what_it_takes() {
	let mut rig = Rig::new();
	let source = rig.place("protogrid_spawner", (11, 2), Rotation::Deg90);
	let loader = rig.place_at("loader_1", (10, 6));
	rig.link((source, UNLOADER_OUT), (loader, LOADER_IN));
	rig.configure(source, Some(POWDER));
	let scenario = rig.scenario(&[(source, POWDER, 30.0)]);

	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(3000);
	let state = sim.state();
	let powder = item(POWDER);
	assert!(state.facilities[&loader].stored[&powder] > 0);
	assert!(state.depot.deposited[&powder] > 0);
	assert_eq!(
		state.depot.stock[&powder], state.depot.deposited[&powder] as f64,
		"the loader puts every item into the pool"
	);
}

#[test]
fn a_depot_unloader_withdraws_from_the_pool_and_reads_starved_when_it_is_empty() {
	let mut rig = Rig::new();
	let unloader = rig.place_at("unloader_1", (10, 2));
	let sink = rig.place_at("power_station_1", (12, 7));
	rig.link((unloader, UNLOADER_OUT), (sink, 0));
	rig.configure(unloader, Some(POWDER));
	let mut scenario = Scenario::default();
	scenario.supplies.rates.insert(item(POWDER), 600.0);

	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(1200);
	let state = sim.state();
	let powder = item(POWDER);
	assert!(state.depot.withdrawn[&powder] > 0);
	assert!(state.facilities[&unloader].released[&powder] > 0);

	let mut rig = Rig::new();
	let unloader = rig.place_at("unloader_1", (10, 2));
	rig.configure(unloader, Some(POWDER));
	let mut sim = TickSim::new(
		rig.session.blueprint(),
		rig.session.catalog(),
		&Scenario::default(),
	);
	sim.step();
	assert_eq!(
		sim.state().facilities[&unloader].status,
		Status::Starved {
			missing: vec![item(POWDER)]
		}
	);
}

#[test]
fn a_pac_deposits_its_inputs_and_each_output_withdraws_its_own_item() {
	let mut rig = Rig::new();
	let pac = rig.place_at("sp_hub_1", (0, 5));
	let source = rig.place("protogrid_spawner", (1, 4), Rotation::Deg90);
	rig.configure(source, Some(POWDER));
	// The spawner output touches the PAC's first input, so they need no conduit.
	let powder_sink = rig.place_at("power_station_1", (10, 13));
	let iron_sink = rig.place_at("power_station_1", (10, 10));
	rig.link((pac, 14), (powder_sink, 0));
	rig.link((pac, 15), (iron_sink, 0));
	for (port, id) in [(14, POWDER), (15, IRON)] {
		rig.session
			.call(
				Origin::User,
				Op::SetPortItem {
					facility: pac,
					port,
					item: Some(item(id)),
				},
			)
			.expect("port item");
	}

	let mut scenario = rig.scenario(&[(source, POWDER, 30.0)]);
	scenario.supplies.rates.insert(item(POWDER), 600.0);
	scenario.supplies.rates.insert(item(IRON), 600.0);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(3000);
	let state = sim.state();
	let powder = item(POWDER);
	let iron = item(IRON);
	assert!(state.depot.deposited[&powder] > 0, "the PAC input deposits");
	assert!(state.depot.withdrawn[&powder] > 0);
	assert!(state.depot.withdrawn[&iron] > 0);

	let powder_belt = rig.conduit_to(powder_sink, 0);
	let iron_belt = rig.conduit_to(iron_sink, 0);
	let entered = |conduit, id: &str| {
		state.conduits[&conduit]
			.entered
			.get(&item(id))
			.copied()
			.unwrap_or(0)
	};
	assert!(entered(powder_belt, POWDER) > 0);
	assert_eq!(entered(powder_belt, IRON), 0, "no cross-delivery");
	assert!(entered(iron_belt, IRON) > 0);
	assert_eq!(entered(iron_belt, POWDER), 0, "no cross-delivery");
}

#[test]
fn a_sheet_without_depot_access_neither_deposits_nor_withdraws() {
	let mut rig = Rig::new();
	let source = rig.place("protogrid_spawner", (11, 2), Rotation::Deg90);
	let loader = rig.place_at("loader_1", (10, 6));
	rig.link((source, UNLOADER_OUT), (loader, LOADER_IN));
	rig.configure(source, Some(POWDER));
	let unloader = rig.place_at("unloader_1", (30, 10));
	let sink = rig.place_at("power_station_1", (32, 12));
	rig.link((unloader, UNLOADER_OUT), (sink, 0));
	rig.configure(unloader, Some(POWDER));
	rig.session
		.call(
			Origin::User,
			Op::SetSheetDepot {
				sheet: SHEET,
				enabled: false,
			},
		)
		.expect("turn the depot off");

	let mut scenario = rig.scenario(&[(source, POWDER, 30.0)]);
	scenario.supplies.rates.insert(item(POWDER), 600.0);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(1200);
	let state = sim.state();
	let powder = item(POWDER);
	assert!(
		state.facilities[&loader]
			.stored
			.get(&powder)
			.copied()
			.unwrap_or(0)
			> 0,
		"the loader still takes and discards its items"
	);
	assert!(!state.depot.deposited.contains_key(&powder));
	assert!(!state.depot.withdrawn.contains_key(&powder));
	assert!(!state.facilities[&unloader].released.contains_key(&powder));
}
