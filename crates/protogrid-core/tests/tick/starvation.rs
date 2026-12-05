// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::catalog::ItemId;
use protogrid_core::sim::{STARVE_AFTER_TICKS, Status};

#[test]
fn a_machine_supplied_one_tick_apart_never_reads_starved() {
	let mut rig = Rig::new();
	let source = rig.place_at("protogrid_spawner", (10, 2));
	let furnace = rig.furnace((10, 6), true);
	rig.link((source, UNLOADER_OUT), (furnace, MACHINE_IN));
	let bar = ItemId(BAR.to_owned());

	// Just under the recipe's 30 a minute, so the buffer empties for one tick each cycle while the
	// machine keeps crafting.
	let mut sim = rig.ticks(&[(source, POWDER, 29.8)]);
	sim.run(WARM_UP);
	let before = sim.state().facilities[&furnace]
		.produced
		.get(&bar)
		.copied()
		.unwrap_or(0);
	for _ in 0..WINDOW {
		sim.step();
		assert!(
			!matches!(sim.state().facilities[&furnace].status, Status::Starved { .. }),
			"starved at tick {} though the belt refills within a tick",
			sim.tick()
		);
	}
	assert!(
		sim.state().facilities[&furnace]
			.produced
			.get(&bar)
			.copied()
			.unwrap_or(0)
			> before,
		"the machine keeps crafting through the gap"
	);
}

#[test]
fn a_machine_with_no_supply_reads_starved_after_the_grace_period() {
	let mut rig = Rig::new();
	let furnace = rig.place_at("furnance_1", (10, 6));
	rig.run(furnace, RECIPE);
	rig.place_at("power_pole_2", (14, 6));

	let mut sim = rig.ticks(&[]);
	sim.run(u64::from(STARVE_AFTER_TICKS - 1));
	assert_eq!(
		sim.state().facilities[&furnace].status,
		Status::Running,
		"the grace period has not run out yet"
	);
	sim.step();
	assert_eq!(
		sim.state().facilities[&furnace].status,
		Status::Starved {
			missing: vec![ItemId(POWDER.to_owned())]
		}
	);
}
