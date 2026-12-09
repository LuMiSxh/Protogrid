// SPDX-License-Identifier: MPL-2.0
//! The Rebuilding Supply Port: the materials it accepts and the shared depot its batches spend.

use super::*;

const BRICK: &str = "lucidolite_energy_brick";
const HEAVY: &str = "cupkg_heavy_ic";
const LUMINARITE: &str = "cupkg_luminarite_component";

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

#[test]
fn a_supply_port_deposits_only_rebuild_materials_into_one_shared_pool() {
	let mut rig = Rig::new();
	let port = rig.place_at("rebuilding_supply_port", (10, 10));
	let second = rig.place_at("rebuilding_supply_port", (20, 10));
	let brick = rig.place("spawner", (10, 5), Rotation::Deg90);
	let powder = rig.place("spawner", (11, 5), Rotation::Deg90);
	let heavy = rig.place("spawner", (20, 5), Rotation::Deg90);
	rig.link((brick, 0), (port, 0));
	rig.link((powder, 0), (port, 1));
	rig.link((heavy, 0), (second, 0));

	let scenario = rig.scenario(&[(brick, BRICK, 30.0), (powder, POWDER, 30.0), (heavy, HEAVY, 30.0)]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(4000);
	let state = sim.state();

	assert_eq!(state.rebuilding.len(), 1, "both ports share the sheet's depot");
	let pool = &state.rebuilding[&SHEET];
	assert!(pool.deposited.contains_key(&item(BRICK)));
	assert!(pool.deposited.contains_key(&item(HEAVY)));
	assert!(
		!pool.deposited.contains_key(&item(POWDER)),
		"only rebuild materials enter the depot"
	);
	assert_eq!(
		state.facilities[&port].status,
		Status::Clogged,
		"an item the depot does not take jams its port"
	);
	assert_ne!(state.facilities[&second].status, Status::Clogged);
}

#[test]
fn the_shared_depot_spends_one_batch_every_ten_seconds_all_or_nothing() {
	let mut rig = Rig::new();
	let port = rig.place_at("rebuilding_supply_port", (10, 10));
	let brick = rig.place("spawner", (10, 5), Rotation::Deg90);
	let heavy = rig.place("spawner", (11, 5), Rotation::Deg90);
	let luminarite = rig.place("spawner", (12, 5), Rotation::Deg90);
	rig.link((brick, 0), (port, 0));
	rig.link((heavy, 0), (port, 1));
	rig.link((luminarite, 0), (port, 2));

	let scenario = rig.scenario(&[
		(brick, BRICK, 30.0),
		(heavy, HEAVY, 30.0),
		(luminarite, LUMINARITE, 30.0),
	]);
	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(6000);
	let state = sim.state();

	let pool = &state.rebuilding[&SHEET];
	let spent = |id: &str| pool.spent.get(&item(id)).copied().unwrap_or(0);
	assert!(spent(BRICK) > 0, "a batch that has everything is spent");
	assert_eq!(spent(BRICK), spent(HEAVY) * 2, "ten bricks to five heavy IC");
	assert_eq!(
		spent(HEAVY),
		spent(LUMINARITE),
		"five heavy IC to five luminarite"
	);
	for (id, deposited) in &pool.deposited {
		let stock = pool.stock.get(id).copied().unwrap_or(0);
		let spent = pool.spent.get(id).copied().unwrap_or(0);
		assert_eq!(
			stock + spent,
			*deposited,
			"deposited stock is spent or still held"
		);
	}
}
