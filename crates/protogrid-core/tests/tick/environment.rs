// SPDX-License-Identifier: MPL-2.0

use super::*;

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

#[test]
fn a_recipe_waits_for_its_gas_environment() {
	let mut rig = Rig::new();
	let forge = rig.place_at("forge_of_the_sky", (20, 20));
	rig.place_at("relay_tower", (25, 20));
	rig.run(forge, "xiranite_from_carbon_and_clean_water");
	let mut sim = rig.ticks(&[]);
	sim.run(10);
	assert_eq!(
		sim.state().facilities[&forge].status,
		Status::Environment { gas: item("inergen") }
	);

	let pump = rig.place_at("gas_extractor", (25, 28));
	let disperser = rig.place_at("gas_dispersing_unit", (25, 24));
	rig.link((pump, 0), (disperser, 0));
	let scenario = rig.scenario(&[(pump, "inergen", 20.0)]);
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
	let forge = rig.place_at("forge_of_the_sky", (20, 20));
	rig.place_at("relay_tower", (25, 20));
	rig.run(forge, "xiranite_from_carbon_and_clean_water");
	let pump = rig.place_at("gas_extractor", (25, 28));
	let disperser = rig.place_at("gas_dispersing_unit", (25, 24));
	rig.link((pump, 0), (disperser, 0));
	let mut sim = rig.ticks(&[(pump, "inergen", 20.0)]);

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
			missing: vec![item("carbon"), item("clean_water")]
		}
	);
}

#[test]
fn a_pipe_filter_at_the_minimum_does_not_warn_facilities_inside_the_globe() {
	let mut rig = Rig::new();
	let forge = rig.place_at("forge_of_the_sky", (15, 25));
	rig.place_at("relay_tower", (20, 30));
	rig.run(forge, "xiranite_from_carbon_and_clean_water");
	let spawner = rig.place_at("spawner", (21, 20));
	let filter = rig.place_at("pipe_control_port", (21, 21));
	let _disperser = rig.place("gas_dispersing_unit", (20, 22), Rotation::Deg90);
	let settings = Settings {
		item: Some(item("inergen")),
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
	let mut sim = rig.ticks(&[(spawner, "inergen", 20.0)]);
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
	let disperser = rig.place_at("gas_dispersing_unit", (20, 20));
	let reactor = rig.place_at("gas_reactor_globe", (23, 18));
	rig.place_at("electric_pylon", (21, 16));
	rig.run(reactor, "pyrrolite_gas_from_hetonite_gas_and_xiragen");
	let acid = item("acridgen");
	let mut sim = rig.ticks(&[]);
	sim.run(1200);
	assert_eq!(
		sim.state().facilities[&reactor].status,
		Status::Environment { gas: acid.clone() }
	);

	let spawner = rig.place_at("spawner", (16, 21));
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
	let mut sim = rig.ticks(&[(spawner, "acridgen", 20.0)]);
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
	let crucible = rig.place_at("expanded_crucible", (10, 10));
	rig.place_at("relay_tower", (16, 10));
	let recipes = vec![
		RecipeId("hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible".to_owned()),
		RecipeId(
			"cuprium_solution_from_cuprium_powder_and_precipitation_acid_in_reactor_crucible".to_owned(),
		),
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
		"hetonite_solution",
		"ferrium_powder",
		"cuprium_powder",
		"precipitation_acid",
	] {
		assert!(missing.contains(&item(id)), "missing {id}: {missing:?}");
	}
}

#[test]
fn a_crucible_passes_an_unused_solid_through() {
	let mut rig = Rig::new();
	let source = rig.place_at("spawner", (5, 5));
	let crucible = rig.place_at("reactor_crucible", (10, 5));
	rig.place_at("relay_tower", (15, 5));
	rig.run(
		crucible,
		"hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible",
	);
	let sink = rig.place_at("depot_loader", (9, 12));
	rig.link((source, 0), (crucible, 0));
	rig.link((crucible, 4), (sink, 0));

	let powder = "carbon_powder";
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
	let transmuter = rig.place_at("fluid_gas_transmuting_unit", (10, 10));
	rig.place_at("relay_tower", (15, 10));
	rig.run(transmuter, "aquagen");
	let mut sim = rig.ticks(&[]);
	sim.run(1);
	assert_eq!(
		sim.state().facilities[&transmuter].status,
		Status::Activation {
			item: item("liquid_xiranite")
		}
	);

	let spawner = rig.place_at("spawner", (9, 5));
	rig.link((spawner, 1), (transmuter, 2));
	let scenario = rig.scenario(&[(spawner, "liquid_xiranite", 20.0)]);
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
