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
fn a_local_stash_keeps_six_mixed_slots_and_stalls_the_seventh_item() {
	let (mut rig, stash, sources) = stash_rig(StorageMode::Local);
	let scenario = scenario_for(&mut rig, &sources, [POWDER, IRON, BAR]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(3000);
	let state = sim.state();
	assert_eq!(
		filled(&state, stash),
		3,
		"stash {:?}, depot {:?}, sources {:?}",
		state.facilities[&stash].status,
		state.depots[&SHEET],
		sources
			.iter()
			.map(|source| (source, &state.facilities[source].status))
			.collect::<Vec<_>>()
	);
	assert!(held(&state, stash) > 0);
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

	let second = [CARBON, MOSS, RYE];
	let scenario = scenario_for(&mut rig, &sources, second);
	sim.update(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(3000);
	let state = sim.state();
	assert_eq!(filled(&state, stash), 6, "one slot per item");

	let third = [NUGGET, MOSS, RYE];
	let scenario = scenario_for(&mut rig, &sources, third);
	sim.update(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(400);
	let state = sim.state();
	assert_eq!(filled(&state, stash), 6);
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
			slot("dense_carbon_powder", 29),
			slot("ferrium_powder", 29),
			slot("stabilized_carbon", 29),
			None,
			None,
			None
		]
	);
}
