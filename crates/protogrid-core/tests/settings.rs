// SPDX-License-Identifier: MPL-2.0
//! Item and pipe control ports: what `Op::Configure` accepts and how the settings undo and copy.

use std::sync::Arc;

use protogrid_core::catalog::{BuildingId, Catalog, FormationKind, ItemId, Layer};
use protogrid_core::sim::Prime;
use protogrid_core::{Document, Error, FacilityId, Op, Origin, Rotation, Session, Settings, SheetId, Tile};

const SHEET: SheetId = SheetId(1);
const SOLID: &str = "item_iron_powder";
const LIQUID: &str = "item_liquid_copper";

fn session_with(building: &str) -> (Session, FacilityId) {
	session_at(building, Tile::new(3, 3), 10)
}

fn session_at(building: &str, at: Tile, side: u16) -> (Session, FacilityId) {
	let mut session = Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")));
	let sheet = Op::AddSheet {
		name: "main".to_owned(),
		w: side,
		h: side,
		margin: None,
	};
	session.call(Origin::User, sheet).expect("add sheet");
	let place = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at,
		rotation: Rotation::Deg0,
		recipe: None,
	};
	let facility = session.call(Origin::User, place).expect("place").facilities[0];
	(session, facility)
}

fn settings(item: Option<&str>, limit: Option<u8>) -> Settings {
	Settings {
		item: item.map(|item| ItemId(item.to_owned())),
		limit,
		environment: None,
		..Settings::default()
	}
}

fn configure(session: &mut Session, facility: FacilityId, settings: Settings) -> Result<(), Error> {
	session
		.call(Origin::User, Op::Configure { facility, settings })
		.map(drop)
}

fn settings_of(session: &Session, facility: FacilityId) -> Settings {
	let (_, placed) = session.blueprint().facility(facility).expect("facility");
	placed.settings.clone()
}

#[test]
fn a_control_port_takes_a_matching_item_and_a_legal_limit_and_undoes() {
	let (mut session, port) = session_with("log_conditioner");

	configure(&mut session, port, settings(Some(SOLID), Some(18))).expect("configures");
	assert_eq!(settings_of(&session, port), settings(Some(SOLID), Some(18)));

	session.undo().expect("undo");
	assert_eq!(settings_of(&session, port), Settings::default());
}

#[test]
fn the_limits_come_in_sixes_up_to_the_lane_maximum() {
	assert_eq!(Layer::Belt.limits().collect::<Vec<_>>(), [6, 12, 18, 24, 30]);
	assert_eq!(
		Layer::Pipe.limits().collect::<Vec<_>>(),
		[6, 12, 18, 24, 30, 36, 42, 48, 54, 60]
	);
}

#[test]
fn rejects_an_illegal_limit_with_the_rule_it_breaks() {
	let (mut session, belt) = session_with("log_conditioner");
	for limit in [0, 7, 36] {
		assert!(matches!(
			configure(&mut session, belt, settings(None, Some(limit))),
			Err(Error::IllegalLimit { limit: l, step: 6, max: 30, .. }) if l == limit
		));
	}
	let (mut session, pipe) = session_with("log_pipe_conditioner");
	configure(&mut session, pipe, settings(None, Some(60))).expect("60 is the pipe maximum");
	assert!(matches!(
		configure(&mut session, pipe, settings(None, Some(66))),
		Err(Error::IllegalLimit { max: 60, .. })
	));
}

#[test]
fn a_disperser_takes_an_environment_but_a_plain_machine_does_not() {
	let (mut session, disperser) = session_with("vaporizer_1");
	let environment = |gas: &str| Settings {
		environment: Some(ItemId(gas.to_owned())),
		..Settings::default()
	};
	configure(&mut session, disperser, environment("item_gas_acid")).expect("acid fits the area");
	assert_eq!(
		settings_of(&session, disperser).environment,
		Some(ItemId("item_gas_acid".to_owned()))
	);
	assert!(matches!(
		configure(&mut session, disperser, environment(LIQUID)),
		Err(Error::NotAGas(_))
	));

	for building in ["furnance_1", "gas_reactor_1"] {
		let (mut session, facility) = session_with(building);
		assert!(matches!(
			configure(&mut session, facility, environment("item_gas_inert")),
			Err(Error::EnvironmentNotForFacility { .. })
		));
	}
}

#[test]
fn rejects_an_item_that_does_not_travel_on_the_layer() {
	let (mut session, belt) = session_with("log_conditioner");
	assert!(matches!(
		configure(&mut session, belt, settings(Some(LIQUID), None)),
		Err(Error::ItemNotForLayer {
			layer: Layer::Belt,
			..
		})
	));
	let (mut session, pipe) = session_with("log_pipe_conditioner");
	assert!(matches!(
		configure(&mut session, pipe, settings(Some(SOLID), None)),
		Err(Error::ItemNotForLayer {
			layer: Layer::Pipe,
			..
		})
	));
	configure(&mut session, pipe, settings(Some(LIQUID), None)).expect("a liquid rides a pipe");
	assert!(matches!(
		configure(&mut session, pipe, settings(Some("item_nope"), None)),
		Err(Error::UnknownItem(_))
	));
}

#[test]
fn only_control_ports_are_configurable() {
	let (mut session, splitter) = session_with("log_splitter");

	assert!(matches!(
		configure(&mut session, splitter, settings(Some(SOLID), None)),
		Err(Error::NotConfigurable(id)) if id == splitter
	));
	configure(&mut session, splitter, Settings::default()).expect("clearing is always fine");
}

#[test]
fn a_copy_carries_the_settings() {
	let (mut session, port) = session_with("log_conditioner");
	configure(&mut session, port, settings(Some(SOLID), Some(12))).expect("configures");

	let clip = session.copy(&[port]).expect("copies");
	let outcome = session
		.call(
			Origin::User,
			Op::Paste {
				sheet: SHEET,
				dx: 3,
				dy: 0,
				clip,
			},
		)
		.expect("pastes");

	assert_eq!(
		settings_of(&session, outcome.facilities[0]),
		settings(Some(SOLID), Some(12))
	);
}

fn prime(item: &str, count: u32) -> Op {
	Op::SetPrime {
		facility: FacilityId(2),
		prime: Some(Prime {
			item: ItemId(item.to_owned()),
			count,
		}),
	}
}

#[test]
fn a_prime_holds_one_to_fifty_items() {
	let (mut session, _) = session_with("log_conditioner");
	for count in [0, 51] {
		assert!(matches!(
			session.call(Origin::User, prime(SOLID, count)),
			Err(Error::InvalidPrime { facility: FacilityId(2), count: c, max: 50 }) if c == count
		));
	}
	session
		.call(Origin::User, prime(SOLID, 1))
		.expect("one item is a prime");
	session
		.call(Origin::User, prime(SOLID, 50))
		.expect("a whole stack is a prime");
}

#[test]
fn a_supply_may_be_zero_but_not_negative() {
	let (mut session, _) = session_with("log_conditioner");
	let supply = |rate| Op::SetSupply {
		item: ItemId(SOLID.to_owned()),
		rate: Some(rate),
	};
	session
		.call(Origin::User, supply(0.0))
		.expect("zero turns it off");
	assert!(matches!(
		session.call(Origin::User, supply(-1.0)),
		Err(Error::InvalidSupply { rate, .. }) if rate == -1.0
	));
}

#[test]
fn a_source_rate_is_positive_and_up_to_the_lane() {
	let (mut session, spawner) = session_with("protogrid_spawner");
	configure(&mut session, spawner, settings(Some(SOLID), None)).expect("item");
	let rate = |rate| Op::SetSourceRate {
		facility: spawner,
		rate: Some(rate),
	};
	assert!(matches!(
		session.call(Origin::User, rate(-5.0)),
		Err(Error::InvalidRate { facility, rate }) if facility == spawner && rate == -5.0
	));
	assert!(matches!(
		session.call(Origin::User, rate(31.0)),
		Err(Error::RateAboveLane { facility, rate, max: 30 }) if facility == spawner && rate == 31.0
	));
	session
		.call(Origin::User, rate(30.0))
		.expect("a full lane is a rate");
}

#[test]
fn a_forge_takes_no_more_formation_kinds_than_it_has_slots() {
	let (mut session, forge) = session_at("magic_spawner_1", Tile::new(10, 20), 40);
	let kinds = |kinds: &[FormationKind]| Settings {
		formation: kinds.to_vec(),
		..Settings::default()
	};
	assert!(matches!(
		configure(&mut session, forge, kinds(&[FormationKind::Luminous, FormationKind::Turbid])),
		Err(Error::UnknownFormationSlot { facility, slot: 1 }) if facility == forge
	));
	configure(&mut session, forge, kinds(&[FormationKind::Turbid])).expect("its one slot");
}

/// Validates the saved `session` after `edit` has changed its JSON, as a hand-edited file would be.
fn validate_edited(session: &Session, edit: impl FnOnce(&mut serde_json::Value)) -> Result<(), Error> {
	let mut saved: serde_json::Value =
		serde_json::from_str(&session.document().to_json().expect("save")).expect("json");
	edit(&mut saved);
	let document = Document::from_json(&saved.to_string()).expect("load");
	let reopened =
		Session::open(Arc::new(session.catalog().clone()), document).expect("a hand-edited file still opens");
	reopened.blueprint().validate(reopened.catalog())
}

#[test]
fn a_saved_negative_supply_does_not_open() {
	let (mut session, _) = session_with("log_conditioner");
	let supply = Op::SetSupply {
		item: ItemId(SOLID.to_owned()),
		rate: Some(2.0),
	};
	session.call(Origin::User, supply).expect("supply");
	let verdict = validate_edited(&session, |saved| {
		saved["blueprint"]["scenario"]["supplies"]["rates"][SOLID] = (-1.0).into();
	});
	assert!(matches!(
		verdict,
		Err(Error::InvalidSupply { item, rate }) if item == ItemId(SOLID.to_owned()) && rate == -1.0
	));
}

#[test]
fn a_saved_source_rate_of_zero_does_not_open() {
	let (mut session, spawner) = session_with("protogrid_spawner");
	configure(&mut session, spawner, settings(Some(SOLID), None)).expect("item");
	let rate = Op::SetSourceRate {
		facility: spawner,
		rate: Some(6.0),
	};
	session.call(Origin::User, rate).expect("rate");
	let verdict = validate_edited(&session, |saved| {
		saved["blueprint"]["scenario"]["sources"][spawner.0.to_string()] = 0.0.into();
	});
	assert!(matches!(
		verdict,
		Err(Error::InvalidRate { facility, rate }) if facility == spawner && rate == 0.0
	));
}
