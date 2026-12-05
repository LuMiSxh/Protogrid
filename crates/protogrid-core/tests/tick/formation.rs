// SPDX-License-Identifier: MPL-2.0
//! The array areas in the tick simulation: a fed forge converts the share of what crosses it,
//! a stopped one converts nothing, and a belt that dead-ends inside an array holds its items
//! until they convert.

use protogrid_core::catalog::{FormationKind, Layer};
use protogrid_core::sim::ArrayPulse;
use protogrid_core::{Op, TilePath};

use super::*;

const POWDER: &str = "item_xiranite_powder";
const MING: &str = "item_xiranite_ming";
const HUI: &str = "item_xiranite_hui";
const EQUILIBRIUM: &str = "item_xiranite_enr_heng";
const XIRAGEN: &str = "item_gas_xiranite";
/// The catalog's ten-second formation pulse, in ticks.
const PULSE_TICKS: u64 = 10 * TICKS_PER_SECOND as u64;

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

/// The tile a conduit ends on to reach the facility's port.
fn outside(session: &Session, facility: FacilityId, port: usize) -> Tile {
	let (_, placed) = session.blueprint().facility(facility).expect("facility");
	let def = session.catalog().building(&placed.building).expect("building");
	let placement = Placement {
		def,
		at: placed.at,
		rotation: placed.rotation,
	};
	placement.ports().nth(port).expect("port").outside()
}

/// A straight belt west-to-east on `y`, from the powder spawner's port to the loader's.
fn straight(session: &mut Session, spawner: FacilityId, loader: FacilityId, y: i32, to_x: i32) {
	let path = TilePath::new(
		(outside(session, spawner, 0).x..=to_x)
			.map(|x| Tile::new(x, y))
			.collect(),
	)
	.expect("straight row");
	let op = Op::Connect {
		layer: Layer::Belt,
		from: PortRef {
			facility: spawner,
			port: 0,
		},
		to: PortRef {
			facility: loader,
			port: 0,
		},
		path,
	};
	session.call(Origin::User, op).expect("belt");
}

fn pipe(session: &mut Session, spawner: FacilityId, forge: FacilityId) {
	let from = PortRef {
		facility: spawner,
		port: 1,
	};
	let to = PortRef {
		facility: forge,
		port: 0,
	};
	let connection = session
		.blueprint()
		.connection(session.catalog(), from, to)
		.expect("pipe route");
	session.call(Origin::User, Op::from(connection)).expect("pipe");
}

fn set_kind(session: &mut Session, facility: FacilityId, slot: u8, kind: FormationKind) {
	let op = Op::SetFormationKind { facility, slot, kind };
	session.call(Origin::User, op).expect("set kind");
}

fn produced(sim: &TickSim, facility: FacilityId, of: &str) -> u64 {
	sim.state().facilities[&facility]
		.produced
		.get(&item(of))
		.copied()
		.unwrap_or_default()
}

fn consumed(sim: &TickSim, facility: FacilityId, of: &str) -> u64 {
	sim.state().facilities[&facility]
		.consumed
		.get(&item(of))
		.copied()
		.unwrap_or_default()
}

/// A forge at (10, 20) whose array covers (10..14, 11..15), a belt crossing it west to east on
/// y 13, and a Xiragen feed at six a minute when `fed`.
fn crossing(fed: bool) -> (Rig, FacilityId, Vec<(FacilityId, &'static str, f64)>) {
	let mut rig = Rig::new();
	let forge = rig.place_at("magic_spawner_1", (10, 20));
	let powder = rig.place_at("protogrid_spawner", (5, 13));
	let loader = rig.place_at("loader_1", (18, 14));
	let to_x = outside(&rig.session, loader, 0).x;
	straight(&mut rig.session, powder, loader, 13, to_x);
	let mut sources = vec![(powder, POWDER, 30.0)];
	if fed {
		let gas = rig.place_at("protogrid_spawner", (12, 17));
		pipe(&mut rig.session, gas, forge);
		sources.push((gas, XIRAGEN, 6.0));
	}
	(rig, forge, sources)
}

#[test]
fn a_fed_forge_converts_one_item_in_five_that_crosses_its_array() {
	let (mut rig, forge, sources) = crossing(true);
	let mut sim = rig.ticks(&sources);
	// Two minutes prime the belt and the feed; then every ten seconds each of the five items
	// inside rolls its one-in-five chance, and the seed's twelve pulses of the window sum to
	// exactly the twelve the share averages.
	sim.run(WARM_UP);
	let before = produced(&sim, forge, MING);
	sim.run(WINDOW);
	assert_eq!(produced(&sim, forge, MING) - before, 12);
	assert_eq!(consumed(&sim, forge, POWDER), produced(&sim, forge, MING));
}

#[test]
fn a_converting_area_reports_the_tick_of_its_last_pulse() {
	let (mut rig, _, sources) = crossing(true);
	let mut sim = rig.ticks(&sources);
	sim.run(WARM_UP + WINDOW);
	// The final lattice point left nothing convertible inside for this seed, so the area keeps
	// reporting the pulse that did convert, one period earlier.
	assert_eq!(
		sim.state().pulses,
		vec![ArrayPulse {
			area: Tile::new(10, 11),
			at: WARM_UP + WINDOW - PULSE_TICKS,
		}]
	);
}

#[test]
fn a_stopped_forge_converts_nothing() {
	let (mut rig, forge, sources) = crossing(false);
	let mut sim = rig.ticks(&sources);
	sim.run(WARM_UP + WINDOW);
	assert_eq!(produced(&sim, forge, MING), 0);
	assert!(sim.state().pulses.is_empty());
}

#[test]
fn a_turbid_slot_converts_the_turbid_form() {
	let (mut rig, forge, sources) = crossing(true);
	set_kind(&mut rig.session, forge, 0, FormationKind::Turbid);
	let mut sim = rig.ticks(&sources);
	sim.run(WARM_UP);
	let (hui, ming) = (produced(&sim, forge, HUI), produced(&sim, forge, MING));
	sim.run(WINDOW);
	assert_eq!(produced(&sim, forge, HUI) - hui, 12);
	assert_eq!(produced(&sim, forge, MING), ming);
}

/// Two forges stack on one area: the one below projects north, the one west of the area is turned
/// so its north slot faces east, and its Turbid kind makes the stack an Equilibrium array.
#[test]
fn a_turbid_stack_over_a_luminous_one_makes_an_equilibrium_array() {
	let mut rig = Rig::new();
	let below = rig.place_at("magic_spawner_1", (10, 20));
	let west = rig.place("magic_spawner_1", (1, 11), Rotation::Deg90);
	set_kind(&mut rig.session, west, 0, FormationKind::Turbid);
	let powder = rig.place_at("protogrid_spawner", (6, 16));
	let loader = rig.place("loader_1", (11, 5), Rotation::Deg180);
	// East along y 16, then north through the area at x 12, ending on the loader's port tile.
	let mut path = (outside(&rig.session, powder, 0).x..=12)
		.map(|x| Tile::new(x, 16))
		.collect::<Vec<_>>();
	path.extend((6..=15i32).rev().map(|y| Tile::new(12, y)));
	let op = Op::Connect {
		layer: Layer::Belt,
		from: PortRef {
			facility: powder,
			port: 0,
		},
		to: PortRef {
			facility: loader,
			port: 0,
		},
		path: TilePath::new(path).expect("belt"),
	};
	rig.session.call(Origin::User, op).expect("belt");
	let gas_below = rig.place_at("protogrid_spawner", (16, 18));
	pipe(&mut rig.session, gas_below, below);
	let gas_west = rig.place_at("protogrid_spawner", (8, 13));
	pipe(&mut rig.session, gas_west, west);
	let sources = vec![
		(powder, POWDER, 30.0),
		(gas_below, XIRAGEN, 6.0),
		(gas_west, XIRAGEN, 6.0),
	];

	let mut sim = rig.ticks(&sources);
	sim.run(WARM_UP);
	let before = produced(&sim, below, EQUILIBRIUM);
	sim.run(WINDOW);
	// Each of the five inside rolls its two-in-five chance; the seed's twelve pulses of the
	// window sum to 25, one over the 24 the share averages. Only the first running forge carries
	// the tally.
	assert_eq!(produced(&sim, below, EQUILIBRIUM) - before, 25);
	assert_eq!(produced(&sim, below, MING), 0);
}

#[test]
fn a_belt_that_dead_ends_inside_an_array_holds_its_items_until_they_convert() {
	let mut rig = Rig::new();
	let forge = rig.place_at("magic_spawner_1", (10, 20));
	let powder = rig.place_at("protogrid_spawner", (5, 13));
	let gas = rig.place_at("protogrid_spawner", (12, 17));
	pipe(&mut rig.session, gas, forge);
	// The belt ends on (14, 13), inside the area, so its items pile up there.
	let path = TilePath::new(
		(outside(&rig.session, powder, 0).x..=14)
			.map(|x| Tile::new(x, 13))
			.collect(),
	)
	.expect("dead-end row");
	let op = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: Some(PortRef {
			facility: powder,
			port: 0,
		}),
		to: None,
		path,
	};
	rig.session.call(Origin::User, op).expect("dead-end belt");
	let sources = vec![(powder, POWDER, 30.0), (gas, XIRAGEN, 6.0)];

	let mut sim = rig.ticks(&sources);
	sim.run(WARM_UP + WINDOW);
	let conduit = rig.conduit_from(powder, 0);
	let carried = &sim.state().conduits[&conduit].items;
	// Nine items stand on the nine tiles; the six inside the area converted, the three west of
	// it never entered and stay as they came.
	for carried in carried {
		let converted = carried.position >= 4.0;
		let expect = if converted { MING } else { POWDER };
		assert_eq!(carried.item, item(expect), "at {}", carried.position);
	}
	assert_eq!(consumed(&sim, forge, POWDER), 6);
	assert_eq!(produced(&sim, forge, MING), 6);
}

#[test]
fn a_forge_burns_the_feed_up_to_thirty_a_minute() {
	let mut rig = Rig::new();
	let forge = rig.place_at("magic_spawner_1", (10, 20));
	let gas = rig.place_at("protogrid_spawner", (12, 17));
	pipe(&mut rig.session, gas, forge);

	// The Spawner offers sixty a minute; the forge takes its thirty and leaves the rest to back up.
	let mut sim = rig.ticks(&[(gas, XIRAGEN, 60.0)]);
	sim.run(WARM_UP);
	let before = consumed(&sim, forge, XIRAGEN);
	sim.run(WINDOW);
	let after = consumed(&sim, forge, XIRAGEN);
	let rate = (after - before) as f64 / (WINDOW as f64 / (60.0 * f64::from(TICKS_PER_SECOND)));
	assert!(
		(rate - 30.0).abs() <= 1.0,
		"the forge burned {rate} a minute, not its thirty"
	);
}

#[test]
fn a_forge_takes_a_feed_below_thirty_in_full() {
	let mut rig = Rig::new();
	let forge = rig.place_at("magic_spawner_1", (10, 20));
	let gas = rig.place_at("protogrid_spawner", (12, 17));
	pipe(&mut rig.session, gas, forge);

	let mut sim = rig.ticks(&[(gas, XIRAGEN, 12.0)]);
	sim.run(WARM_UP);
	let before = consumed(&sim, forge, XIRAGEN);
	sim.run(WINDOW);
	let after = consumed(&sim, forge, XIRAGEN);
	let rate = (after - before) as f64 / (WINDOW as f64 / (60.0 * f64::from(TICKS_PER_SECOND)));
	assert!(
		(rate - 12.0).abs() <= 1.0,
		"the forge burned {rate} a minute of twelve"
	);
}

#[test]
fn a_forge_below_six_a_minute_reads_inactive() {
	let mut rig = Rig::new();
	let forge = rig.place_at("magic_spawner_1", (10, 20));
	let gas = rig.place_at("protogrid_spawner", (12, 17));
	pipe(&mut rig.session, gas, forge);

	let mut sim = rig.ticks(&[(gas, XIRAGEN, 4.0)]);
	sim.run(WARM_UP);
	assert!(matches!(
		sim.state().facilities[&forge].status,
		Status::Activation { .. }
	));
}

/// A pipe between two ports over the given tiles.
fn pipe_path(session: &mut Session, from: (FacilityId, usize), to: (FacilityId, usize), tiles: Vec<Tile>) {
	let op = Op::Connect {
		layer: Layer::Pipe,
		from: PortRef {
			facility: from.0,
			port: from.1,
		},
		to: PortRef {
			facility: to.0,
			port: to.1,
		},
		path: TilePath::new(tiles).expect("pipe path"),
	};
	session.call(Origin::User, op).expect("pipe");
}

#[test]
fn a_pipe_conditioner_at_thirty_feeds_a_forge_thirty() {
	for building in ["magic_spawner_1", "magic_spawner_2"] {
		let mut rig = Rig::new();
		let forge = rig.place_at(building, (10, 20));
		let conditioner = rig.place_at("log_pipe_conditioner", (9, 17));
		let gas = rig.place_at("protogrid_spawner", (9, 13));
		let start = outside(&rig.session, gas, 1);
		let input = outside(&rig.session, conditioner, 0);
		pipe_path(
			&mut rig.session,
			(gas, 1),
			(conditioner, 0),
			(start.y..=input.y).map(|y| Tile::new(start.x, y)).collect(),
		);
		let out = outside(&rig.session, conditioner, 1);
		let target = outside(&rig.session, forge, 0);
		pipe_path(
			&mut rig.session,
			(conditioner, 1),
			(forge, 0),
			(out.y..=target.y).map(|y| Tile::new(out.x, y)).collect(),
		);
		let settings = Settings {
			item: Some(item(XIRAGEN)),
			limit: Some(30),
			environment: None,
			..Settings::default()
		};
		rig.session
			.call(
				Origin::User,
				Op::Configure {
					facility: conditioner,
					settings,
				},
			)
			.expect("the conditioner takes a thirty a minute limit");

		let mut sim = rig.ticks(&[(gas, XIRAGEN, 60.0)]);
		sim.run(WARM_UP);
		let before = consumed(&sim, forge, XIRAGEN);
		sim.run(WINDOW);
		let after = consumed(&sim, forge, XIRAGEN);
		let rate = (after - before) as f64 / (WINDOW as f64 / (60.0 * f64::from(TICKS_PER_SECOND)));
		assert!(
			(rate - 30.0).abs() <= 1.0,
			"{building} burned {rate} a minute behind a thirty a minute conditioner"
		);
	}
}

#[test]
fn rebuilding_the_simulation_keeps_the_activation_credit() {
	let mut rig = Rig::new();
	let forge = rig.place_at("magic_spawner_1", (10, 20));
	let gas = rig.place_at("protogrid_spawner", (12, 17));
	pipe(&mut rig.session, gas, forge);
	let scenario = rig.scenario(&[(gas, XIRAGEN, 60.0)]);

	let mut sim = TickSim::new(rig.session.blueprint(), rig.session.catalog(), &scenario);
	sim.run(WARM_UP);
	let before = consumed(&sim, forge, XIRAGEN);
	// The app rebuilds the simulation on every edit; replaying edits must not hand the forge a fresh
	// credit and let it burn the feed faster than its thirty a minute.
	for _ in 0..(WINDOW / 50) {
		sim.update(rig.session.blueprint(), rig.session.catalog(), &scenario);
		sim.run(50);
	}
	let after = consumed(&sim, forge, XIRAGEN);
	let rate = (after - before) as f64 / (WINDOW as f64 / (60.0 * f64::from(TICKS_PER_SECOND)));
	assert!(
		(rate - 30.0).abs() <= 1.0,
		"the forge burned {rate} a minute across the edits"
	);
}
