// SPDX-License-Identifier: MPL-2.0

use super::*;

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

#[test]
fn a_recipe_waits_for_its_gas_environment() {
	let mut rig = Rig::new();
	let forge = rig.place_at("xiranite_oven_1", (20, 20));
	rig.place_at("power_pole_2", (25, 20));
	rig.run(forge, "xiranite_oven_xiranite_powder_2");
	let mut sim = rig.ticks(&[]);
	sim.run(10);
	assert_eq!(
		sim.state().facilities[&forge].status,
		Status::Environment {
			gas: item("item_gas_inert")
		}
	);

	let pump = rig.place_at("gas_pump_1", (25, 28));
	let disperser = rig.place_at("vaporizer_1", (25, 24));
	rig.link((pump, 0), (disperser, 0));
	let scenario = rig.scenario(&[(pump, "item_gas_inert", 20.0)]);
	sim.update(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(3000);

	assert!(
		!matches!(sim.state().facilities[&forge].status, Status::Environment { .. }),
		"the stable environment reaches the forge"
	);
}

#[test]
fn a_starved_machine_stays_starved_when_its_environment_starts() {
	let mut rig = Rig::new();
	let forge = rig.place_at("xiranite_oven_1", (20, 20));
	rig.place_at("power_pole_2", (25, 20));
	rig.run(forge, "xiranite_oven_xiranite_powder_2");
	let pump = rig.place_at("gas_pump_1", (25, 28));
	let disperser = rig.place_at("vaporizer_1", (25, 24));
	rig.link((pump, 0), (disperser, 0));
	let mut sim = rig.ticks(&[(pump, "item_gas_inert", 20.0)]);

	for _ in 0..3000 {
		sim.step();
		if sim.state().environments.contains_key(&disperser) {
			break;
		}
	}
	assert!(
		sim.state().environments.contains_key(&disperser),
		"the gas starts the environment"
	);

	// The machine reads the environment on the next tick; every recipe input is still missing, so
	// it must be starved rather than run through the debounce a second time.
	sim.step();
	assert_eq!(
		sim.state().facilities[&forge].status,
		Status::Starved {
			missing: vec![item("item_carbon_mtl"), item("item_liquid_water")]
		}
	);
}

#[test]
fn a_pipe_filter_at_the_minimum_does_not_warn_facilities_inside_the_globe() {
	let mut rig = Rig::new();
	let forge = rig.place_at("xiranite_oven_1", (15, 25));
	rig.place_at("power_pole_2", (20, 30));
	rig.run(forge, "xiranite_oven_xiranite_powder_2");
	let spawner = rig.place_at("protogrid_spawner", (21, 20));
	let filter = rig.place_at("log_pipe_conditioner", (21, 21));
	let _disperser = rig.place("vaporizer_1", (20, 22), Rotation::Deg90);
	let settings = Settings {
		item: Some(item("item_gas_inert")),
		limit: Some(6),
		environment: None,
		..Settings::default()
	};
	rig.session
		.call(
			Origin::User,
			Op::Configure {
				facility: filter,
				settings,
			},
		)
		.expect("the filter takes the minimum");
	let mut sim = rig.ticks(&[(spawner, "item_gas_inert", 20.0)]);
	for _ in 0..12000 {
		sim.step();
		if !matches!(sim.state().facilities[&forge].status, Status::Environment { .. }) {
			break;
		}
	}
	assert!(
		!matches!(sim.state().facilities[&forge].status, Status::Environment { .. }),
		"the filtered feed starts the environment"
	);

	// The filter passes one item every ten seconds; the oldest arrival leaving the window must not
	// turn the globe off for a tick and warn the forge inside it.
	for tick in 0..2 * 60 * u64::from(TICKS_PER_SECOND) {
		sim.step();
		let status = &sim.state().facilities[&forge].status;
		assert!(
			!matches!(status, Status::Environment { .. }),
			"the forge saw missing gas {tick} ticks after the feed started"
		);
	}
}

#[test]
fn a_disperser_disperses_the_environment_chosen_on_its_card() {
	let mut rig = Rig::new();
	let disperser = rig.place_at("vaporizer_1", (20, 20));
	let reactor = rig.place_at("gas_reactor_1", (23, 18));
	rig.place_at("power_diffuser_1", (21, 16));
	rig.run(reactor, "gas_reactor_gas_copper_enr2_1");
	let acid = item("item_gas_acid");
	let mut sim = rig.ticks(&[]);
	sim.run(1200);
	assert_eq!(
		sim.state().facilities[&reactor].status,
		Status::Environment { gas: acid.clone() }
	);

	let spawner = rig.place_at("protogrid_spawner", (16, 21));
	rig.link((spawner, 1), (disperser, 0));
	let settings = Settings {
		environment: Some(acid),
		..Settings::default()
	};
	rig.session
		.call(
			Origin::User,
			Op::Configure {
				facility: disperser,
				settings,
			},
		)
		.expect("the disperser takes the environment");
	let mut sim = rig.ticks(&[(spawner, "item_gas_acid", 20.0)]);
	sim.run(3000);
	let tick = &sim.state().facilities[&reactor];
	assert!(
		!matches!(tick.status, Status::Environment { .. }),
		"the chosen environment covers the reactor, so it is only starved for recipe inputs: {:?}",
		tick
	);
}

#[test]
fn an_expanded_crucible_hosts_two_recipes() {
	let mut rig = Rig::new();
	let crucible = rig.place_at("mix_pool_2", (10, 10));
	rig.place_at("power_pole_2", (16, 10));
	let recipes = vec![
		RecipeId("pool_copper_enr_1".to_owned()),
		RecipeId("pool_liquid_copper_1".to_owned()),
	];
	rig.session
		.call(
			Origin::User,
			Op::SetRecipes {
				facility: crucible,
				recipes,
			},
		)
		.expect("two recipes fit the expanded crucible");

	let mut sim = rig.ticks(&[]);
	sim.run(u64::from(STARVE_AFTER_TICKS));
	let Status::Starved { missing } = &sim.state().facilities[&crucible].status else {
		panic!(
			"expected a starved expanded crucible, got {:?}",
			sim.state().facilities[&crucible].status
		);
	};
	for id in [
		"item_liquid_copper_enr",
		"item_iron_powder",
		"item_copper_powder",
		"item_liquid_acid",
	] {
		assert!(missing.contains(&item(id)), "missing {id}: {missing:?}");
	}
}

#[test]
fn a_crucible_passes_an_unused_solid_through() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (5, 5));
	let crucible = rig.place_at("mix_pool_1", (10, 5));
	rig.place_at("power_pole_2", (15, 5));
	rig.run(crucible, "pool_copper_enr_1");
	let sink = rig.place_at("loader_1", (9, 12));
	rig.link((source, 0), (crucible, 0));
	rig.link((crucible, 4), (sink, 0));

	let powder = "item_carbon_powder";
	let mut sim = rig.ticks(&[(source, powder, 30.0)]);
	sim.run(2000);
	assert!(
		sim.state().facilities[&sink]
			.stored
			.get(&item(powder))
			.copied()
			.unwrap_or(0)
			> 0,
		"the crucible forwards a solid it does not react"
	);
}

#[test]
fn a_transmuter_waits_for_its_activation_gas() {
	let mut rig = Rig::new();
	let transmuter = rig.place_at("transmuter_1", (10, 10));
	rig.place_at("power_pole_2", (15, 10));
	rig.run(transmuter, "liquid_transmuter_1_gas_gas_water_1");
	let mut sim = rig.ticks(&[]);
	sim.run(1);
	assert_eq!(
		sim.state().facilities[&transmuter].status,
		Status::Activation {
			item: item("item_liquid_xiranite")
		}
	);

	let spawner = rig.place_at("protogrid_spawner", (9, 5));
	rig.link((spawner, 1), (transmuter, 2));
	let scenario = rig.scenario(&[(spawner, "item_liquid_xiranite", 20.0)]);
	sim.update(rig.session.blueprint(), rig.session.catalog(), &scenario);
	// The transmuter takes its catalyst at the six-a-minute minimum, so the first window fills a little
	// after one game minute once the first item arrives.
	sim.run(4000);

	assert!(
		!matches!(
			sim.state().facilities[&transmuter].status,
			Status::Activation { .. }
		),
		"the catalyst feed activates the transmuter"
	);
}
