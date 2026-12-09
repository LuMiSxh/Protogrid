// SPDX-License-Identifier: MPL-2.0
//! The large Phase 4 v3 sheet as a deterministic golden run.

use super::*;

#[test]
fn the_phase_4_v3_sheet_plays_the_same_first_100k_ticks() {
	let rig = Rig::sheet("Phase 4 v3");
	let mut sim = TickSim::new(
		rig.session.blueprint(),
		rig.session.catalog(),
		rig.session.blueprint().scenario(),
	);
	sim.run(100_000);
	let state = sim.state();

	let produced: u64 = state
		.facilities
		.values()
		.flat_map(|facility| facility.produced.values())
		.sum();
	let consumed: u64 = state
		.facilities
		.values()
		.flat_map(|facility| facility.consumed.values())
		.sum();
	assert_eq!((produced, consumed), (6083, 4554));

	let count =
		|matches: fn(&Status) -> bool| state.facilities.values().filter(|f| matches(&f.status)).count();
	assert_eq!(count(|status| matches!(status, Status::Clogged)), 7);
	assert_eq!(count(|status| matches!(status, Status::Idle)), 165);
	assert_eq!(count(|status| matches!(status, Status::Running)), 27);
	assert_eq!(count(|status| matches!(status, Status::Starved { .. })), 31);
}
