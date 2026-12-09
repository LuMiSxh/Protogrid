// SPDX-License-Identifier: MPL-2.0
//! Protocol Stash slots, its local and remote modes, and the remote depot flush.

use super::*;

use protogrid_core::StorageMode;
use protogrid_core::sim::{Status, TickSim};

/// The sheet "tick-stash": a stash at `(10, 10)` fed by three spawners on its north inputs, each by a
/// one-tile belt at y = 9, set to `mode`.
fn stash_rig(mode: StorageMode) -> (Rig, FacilityId, Vec<FacilityId>) {
	let mut rig = Rig::sheet("tick-stash");
	let stash = rig.at((10, 10));
	let sources: Vec<FacilityId> = (10..13).map(|x| rig.at((x, 8))).collect();
	rig.session
		.call(
			Origin::User,
			Op::SetStorageMode {
				facility: stash,
				mode,
			},
		)
		.expect("storage mode");
	(rig, stash, sources)
}

fn scenario_for(rig: &mut Rig, sources: &[FacilityId], items: [&str; 3]) -> Scenario {
	let entries: Vec<(FacilityId, &str, f64)> = sources
		.iter()
		.zip(items)
		.map(|(&facility, item)| (facility, item, 30.0))
		.collect();
	rig.scenario(&entries)
}

fn filled(state: &protogrid_core::sim::TickState, stash: FacilityId) -> usize {
	state.facilities[&stash].storage.iter().flatten().count()
}

fn held(state: &protogrid_core::sim::TickState, stash: FacilityId) -> u32 {
	state.facilities[&stash]
		.storage
		.iter()
		.flatten()
		.map(|slot| slot.count)
		.sum()
}

#[test]
fn a_local_stash_spreads_three_items_over_six_slots_and_jams_a_new_one() {
	let (mut rig, stash, sources) = stash_rig(StorageMode::Local);
	let scenario = scenario_for(&mut rig, &sources, [POWDER, IRON, BAR]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(3000);
	let state = sim.state();
	assert_eq!(
		filled(&state, stash),
		6,
		"each of the three items takes two slots before any stack tops up"
	);
	let held_of = |state: &protogrid_core::sim::TickState, id: &str| {
		state.facilities[&stash]
			.storage
			.iter()
			.flatten()
			.filter(|slot| slot.item.0 == id)
			.map(|slot| slot.count)
			.sum::<u32>()
	};
	assert_eq!(held_of(&state, POWDER), 29);
	assert_eq!(held_of(&state, IRON), 29);
	assert_eq!(held_of(&state, BAR), 29);
	assert!(
		state.facilities[&stash].consumed.is_empty(),
		"moving items into a stash is not consumption"
	);
	assert!(
		state.facilities[&stash].produced.is_empty(),
		"giving items back from a stash is not production"
	);
	assert!(
		state.depots[&SHEET].deposited.is_empty(),
		"a local stash never flushes"
	);

	// A fourth item finds no empty slot and no stack of its own, so it stays on its belt.
	let fourth = [NUGGET, IRON, BAR];
	let scenario = scenario_for(&mut rig, &sources, fourth);
	sim.update(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(400);
	let state = sim.state();
	assert_eq!(filled(&state, stash), 6);
	assert_eq!(held_of(&state, NUGGET), 0);
	assert_eq!(state.facilities[&stash].status, Status::Clogged);
}

#[test]
fn a_remote_stash_flushes_to_the_pool_at_fifteen_seconds() {
	let (mut rig, stash, sources) = stash_rig(StorageMode::Remote);
	let scenario = scenario_for(&mut rig, &sources, [POWDER, IRON, BAR]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(700);
	assert!(held(&sim.state(), stash) > 0);

	// Stop the sources so nothing new arrives at the flush, then let the runs drain.
	let stopped = Scenario::default();
	sim.update(rig.session.blueprint(), rig.session.catalog(), &stopped);
	sim.run(49);
	let before = held(&sim.state(), stash);
	assert!(before > 0);

	sim.step();
	let state = sim.state();
	assert_eq!(held(&state, stash), 0, "the flush empties every slot");
	assert_eq!(
		state.depots[&SHEET].deposited.values().sum::<u64>(),
		u64::from(before)
	);
	assert!(
		state.facilities[&stash].consumed.is_empty(),
		"a remote flush is not consumption"
	);
}

#[test]
fn a_remote_stash_on_a_depot_off_sheet_holds_instead_of_flushing() {
	let (mut rig, stash, sources) = stash_rig(StorageMode::Remote);
	rig.session
		.call(
			Origin::User,
			Op::SetSheetDepot {
				sheet: SHEET,
				enabled: false,
			},
		)
		.expect("turn the depot off");
	let scenario = scenario_for(&mut rig, &sources, [POWDER, IRON, BAR]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(2000);
	let state = sim.state();
	assert!(held(&state, stash) > 0);
	assert!(state.depots[&SHEET].deposited.is_empty());
}

#[test]
fn items_pass_through_a_stash_while_its_outputs_have_room() {
	let (mut rig, stash, sources) = stash_rig(StorageMode::Remote);
	let left = rig.place_at("thermal_bank", (9, 15));
	let right = rig.place_at("thermal_bank", (11, 15));
	rig.link((stash, 3), (left, 1));
	rig.link((stash, 4), (right, 0));
	rig.link((stash, 5), (right, 1));
	let scenario = scenario_for(&mut rig, &sources, [POWDER, IRON, BAR]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(3000);
	let state = sim.state();
	assert!(state.facilities[&stash].passed > 0, "the stash passed items on");
	assert!(
		state.facilities[&stash].stored.is_empty(),
		"a flowing output keeps the slots empty: {:?}",
		state.facilities[&stash]
	);
	assert!(
		state.facilities[&stash].storage.iter().all(Option::is_none),
		"nothing was buffered"
	);
	assert!(state.facilities[&left].consumed.values().sum::<u64>() > 0);
	assert!(state.facilities[&right].consumed.values().sum::<u64>() > 0);
}

#[test]
fn a_full_stash_passes_a_new_item_through_a_free_output() {
	let (mut rig, stash, sources) = stash_rig(StorageMode::Local);
	let scenario = scenario_for(&mut rig, &sources, [POWDER, IRON, BAR]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(3000);
	assert_eq!(filled(&sim.state(), stash), 6, "the stash starts full");

	let control = rig.place_at("item_control_port", (10, 13));
	rig.filter(control, NUGGET);
	let loader = rig.place_at("depot_loader", (9, 14));

	let scenario = scenario_for(&mut rig, &sources, [NUGGET, IRON, BAR]);
	sim.update(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(1000);
	let state = sim.state();
	assert_ne!(
		state.facilities[&stash].status,
		Status::Clogged,
		"a full stash still passes an item its output takes: stash={:?} control={:?} loader={:?}",
		state.facilities[&stash],
		state.facilities[&control],
		state.facilities[&loader]
	);
	assert!(state.facilities[&stash].passed > 0);
	assert!(
		state.facilities[&stash]
			.storage
			.iter()
			.flatten()
			.all(|slot| slot.item.0 != NUGGET),
		"the passed item never entered a slot"
	);
	assert!(
		state.facilities[&loader].stored.keys().any(|id| id.0 == NUGGET),
		"the output carried it to the sink"
	);
}

#[test]
fn a_stash_reports_every_slot_in_order() {
	let (mut rig, stash, sources) = stash_rig(StorageMode::Local);
	let scenario = scenario_for(&mut rig, &sources, [POWDER, IRON, BAR]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	assert_eq!(
		sim.state().facilities[&stash].storage,
		vec![None; 6],
		"empty before any tick"
	);
	sim.run(3000);
	let slots: Vec<_> = sim.state().facilities[&stash]
		.storage
		.iter()
		.map(|slot| slot.as_ref().map(|slot| (slot.item.0.clone(), slot.count)))
		.collect();
	let slot = |item: &str, count| Some((item.to_owned(), count));
	assert_eq!(
		slots,
		vec![
			slot("dense_carbon_powder", 28),
			slot("ferrium_powder", 28),
			slot("stabilized_carbon", 28),
			slot("dense_carbon_powder", 1),
			slot("ferrium_powder", 1),
			slot("stabilized_carbon", 1)
		]
	);
}
