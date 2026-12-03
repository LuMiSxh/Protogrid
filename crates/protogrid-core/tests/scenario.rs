// SPDX-License-Identifier: MPL-2.0
//! A source's item is a facility setting and its rate a session op: undoable, dropped with the facility,
//! rejected when malformed.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::catalog::{BuildingId, Catalog, ItemId};
use protogrid_core::codec;
use protogrid_core::sim::Prime;
use protogrid_core::{Document, Error, FacilityId, Op, Origin, Scenario, Session, Settings, SheetId, Tile};
use serde_json::json;

const IRON: &str = "item_iron_powder";
const CARBON: &str = "item_carbon_enr_powder";

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

fn rate(facility: FacilityId, rate: Option<f64>) -> Op {
	Op::SetSourceRate { facility, rate }
}

fn set_item(facility: FacilityId, id: &str) -> Op {
	Op::Configure {
		facility,
		settings: Settings {
			item: Some(item(id)),
			limit: None,
			environment: None,
		},
	}
}

fn session_with_source() -> (Session, FacilityId) {
	let mut session = Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")));
	let sheet = Op::AddSheet {
		name: "main".to_owned(),
		w: 20,
		h: 20,
	};
	session.call(Origin::User, sheet).expect("add sheet");
	let source = place(&mut session, SheetId(1), "unloader_1", (2, 2));
	(session, source)
}

fn sources(session: &Session) -> BTreeMap<FacilityId, f64> {
	session.blueprint().scenario().sources.clone()
}

fn place(session: &mut Session, sheet: SheetId, building: &str, at: (i32, i32)) -> FacilityId {
	let op = Op::Place {
		sheet,
		building: BuildingId(building.to_owned()),
		at: Tile::new(at.0, at.1),
		rotation: Default::default(),
		recipe: None,
	};
	session.call(Origin::User, op).expect("place").facilities[0]
}

fn item_of(session: &Session, facility: FacilityId) -> Option<ItemId> {
	let (_, placed) = session.blueprint().facility(facility).expect("facility");
	placed.settings.item.clone()
}

#[test]
fn a_rate_is_set_replaced_and_removed_and_undo_restores_the_previous_one_exactly() {
	let (mut session, source) = session_with_source();
	session.call(Origin::User, rate(source, Some(12.5))).expect("set");
	session
		.call(Origin::Agent, rate(source, Some(30.0)))
		.expect("replace");
	assert_eq!(sources(&session), BTreeMap::from([(source, 30.0)]));

	session.undo().expect("undo replace");
	assert_eq!(sources(&session), BTreeMap::from([(source, 12.5)]));
	session.redo().expect("redo replace");
	assert_eq!(sources(&session), BTreeMap::from([(source, 30.0)]));

	session
		.call(Origin::User, rate(source, Some(0.0)))
		.expect("zero removes");
	assert_eq!(sources(&session), BTreeMap::new());
	session.undo().expect("undo");
	session
		.call(Origin::User, rate(source, None))
		.expect("none removes");
	assert_eq!(sources(&session), BTreeMap::new());
}

#[test]
fn deleting_a_facility_drops_its_rate_and_undo_brings_it_back() {
	let (mut session, source) = session_with_source();
	session.call(Origin::User, rate(source, Some(20.0))).expect("set");
	session
		.call(
			Origin::User,
			Op::Delete {
				facilities: vec![source],
			},
		)
		.expect("delete");
	assert_eq!(*session.blueprint().scenario(), Scenario::default());
	session.undo().expect("undo delete");
	assert_eq!(sources(&session), BTreeMap::from([(source, 20.0)]));
}

#[test]
fn a_rate_needs_a_facility_and_a_sane_number() {
	let (mut session, source) = session_with_source();
	let unknown = session.call(Origin::User, rate(FacilityId(99), Some(5.0)));
	assert!(matches!(unknown, Err(Error::UnknownFacility(FacilityId(99)))));
	for bad in [-1.0, f64::NAN, f64::INFINITY] {
		let result = session.call(Origin::User, rate(source, Some(bad)));
		assert!(matches!(result, Err(Error::InvalidRate { .. })), "{bad}");
	}
	assert_eq!(sources(&session), BTreeMap::new());
}

#[test]
fn a_source_with_a_rate_in_the_game_data_takes_none_from_the_scenario() {
	let (mut session, _) = session_with_source();
	let rig = place(&mut session, SheetId(1), "miner_2", (8, 2));
	let result = session.call(Origin::User, rate(rig, Some(5.0)));
	assert!(matches!(result, Err(Error::RateFromData(rejected)) if rejected == rig));
	let pump = place(&mut session, SheetId(1), "pump_1", (8, 8));
	session
		.call(Origin::User, rate(pump, Some(5.0)))
		.expect("the data has no rate for a pump");
}

#[test]
fn the_scenario_is_saved_with_the_document_and_an_old_save_opens_without_one() {
	let (mut session, source) = session_with_source();
	assert!(!session.document().to_json().expect("json").contains("scenario"));
	session.call(Origin::User, rate(source, Some(12.5))).expect("set");
	let json = session.document().to_json().expect("json");
	let reopened = Document::from_json(&json).expect("parse");
	let opened = Session::open(session.shared_catalog(), reopened).expect("open");
	assert_eq!(sources(&opened), BTreeMap::from([(source, 12.5)]));
}

#[test]
fn the_rate_key_is_required_but_may_be_null() {
	let op = |value: serde_json::Value| serde_json::from_value::<Op>(value);
	let omitted = op(json!({"op": "set_source_rate", "facility": 2}));
	assert!(omitted.is_err());
	let cleared = op(json!({"op": "set_source_rate", "facility": 2, "rate": null}));
	assert_eq!(cleared.expect("null clears"), rate(FacilityId(2), None));
}

#[test]
fn only_a_building_that_makes_no_recipe_and_has_an_output_can_be_a_source() {
	let (mut session, source) = session_with_source();
	let furnace = place(&mut session, SheetId(1), "furnance_1", (8, 8));
	let splitter = place(&mut session, SheetId(1), "log_splitter", (14, 2));
	let sink = place(&mut session, SheetId(1), "loader_1", (2, 12));
	for facility in [furnace, splitter, sink] {
		let result = session.call(Origin::User, rate(facility, Some(5.0)));
		assert!(matches!(result, Err(Error::NotASource(rejected)) if rejected == facility));
	}
	session
		.call(Origin::User, rate(source, Some(5.0)))
		.expect("an unloader is a source");
}

#[test]
fn paste_gives_the_copies_the_item_and_rate_of_the_originals() {
	let (mut session, source) = session_with_source();
	session.call(Origin::User, set_item(source, IRON)).expect("item");
	session.call(Origin::User, rate(source, Some(12.5))).expect("set");
	let clip = session.copy(&[source]).expect("copy");
	let pasted = Op::Paste {
		sheet: SheetId(1),
		dx: 6,
		dy: 0,
		clip,
	};
	let copy = session.call(Origin::User, pasted).expect("paste").facilities[0];
	assert_eq!(sources(&session), BTreeMap::from([(source, 12.5), (copy, 12.5)]));
	assert_eq!(item_of(&session, copy), Some(item(IRON)));
	session.undo().expect("undo paste");
	assert_eq!(sources(&session), BTreeMap::from([(source, 12.5)]));
}

#[test]
fn a_prime_is_copied_and_dropped_with_its_machine() {
	let (mut session, source) = session_with_source();
	let prime = Prime {
		item: item(IRON),
		count: 25,
	};
	session
		.call(
			Origin::User,
			Op::SetPrime {
				facility: source,
				prime: Some(prime.clone()),
			},
		)
		.expect("prime");
	let clip = session.copy(&[source]).expect("copy");
	let paste = Op::Paste {
		sheet: SheetId(1),
		dx: 6,
		dy: 0,
		clip,
	};
	let copy = session.call(Origin::User, paste).expect("paste").facilities[0];
	assert_eq!(session.blueprint().scenario().primes.get(&copy), Some(&prime));
	session
		.call(
			Origin::User,
			Op::Delete {
				facilities: vec![copy],
			},
		)
		.expect("delete");
	assert!(!session.blueprint().scenario().primes.contains_key(&copy));
	session.undo().expect("undo");
	assert_eq!(session.blueprint().scenario().primes.get(&copy), Some(&prime));
}

#[test]
fn removing_a_sheet_drops_its_rates_and_undo_restores_them() {
	let (mut session, kept) = session_with_source();
	let add = Op::AddSheet {
		name: "second".to_owned(),
		w: 20,
		h: 20,
	};
	let second = session.call(Origin::User, add).expect("add sheet").sheets[0];
	let doomed = place(&mut session, second, "unloader_1", (3, 3));
	session.call(Origin::User, rate(kept, Some(1.0))).expect("kept");
	session
		.call(Origin::User, rate(doomed, Some(2.0)))
		.expect("doomed");

	session
		.call(Origin::User, Op::RemoveSheet { sheet: second })
		.expect("remove");
	assert_eq!(sources(&session), BTreeMap::from([(kept, 1.0)]));
	session.undo().expect("undo remove");
	assert_eq!(sources(&session), BTreeMap::from([(kept, 1.0), (doomed, 2.0)]));
}

#[test]
fn a_source_item_is_a_setting_that_survives_a_save_and_an_undo() {
	let (mut session, source) = session_with_source();
	session
		.call(Origin::User, set_item(source, CARBON))
		.expect("item");
	session
		.call(Origin::Agent, set_item(source, IRON))
		.expect("replace");
	let json = session.document().to_json().expect("json");
	let reopened = Document::from_json(&json).expect("parse");
	let opened = Session::open(session.shared_catalog(), reopened).expect("open");
	assert_eq!(item_of(&opened, source), Some(item(IRON)));
	session.undo().expect("undo");
	assert_eq!(item_of(&session, source), Some(item(CARBON)));
}

#[test]
fn an_item_is_rejected_on_a_building_that_is_neither_a_source_nor_a_control_port() {
	let (mut session, source) = session_with_source();
	let furnace = place(&mut session, SheetId(1), "furnance_1", (8, 8));
	let result = session.call(Origin::User, set_item(furnace, IRON));
	assert!(matches!(result, Err(Error::NotConfigurable(rejected)) if rejected == furnace));
	// An unloader has an item but no flow limit.
	let limited = Op::Configure {
		facility: source,
		settings: Settings {
			item: None,
			limit: Some(12),
			environment: None,
		},
	};
	assert!(matches!(
		session.call(Origin::User, limited),
		Err(Error::NotConfigurable(rejected)) if rejected == source
	));
	// A belt source takes no fluid.
	let fluid = session.call(Origin::User, set_item(source, "item_liquid_water"));
	assert!(matches!(fluid, Err(Error::ItemNotForLayer { .. })));
}

#[test]
fn a_mining_rig_or_pump_takes_only_what_its_data_lists() {
	let (mut session, _) = session_with_source();
	let rig = place(&mut session, SheetId(1), "miner_1", (8, 2));
	let pump = place(&mut session, SheetId(1), "pump_1", (8, 8));
	session
		.call(Origin::User, set_item(rig, "item_originium_ore"))
		.expect("miner_1 mines originium ore");
	let iron = session.call(Origin::User, set_item(rig, "item_iron_ore"));
	assert!(matches!(iron, Err(Error::ItemNotExtractable { facility, .. }) if facility == rig));
	session
		.call(Origin::User, set_item(pump, "item_liquid_water"))
		.expect("pump_1 pumps water");
	let acid = session.call(Origin::User, set_item(pump, "item_liquid_acid"));
	assert!(matches!(acid, Err(Error::ItemNotExtractable { .. })));
}

#[test]
fn a_save_from_before_scenarios_opens_with_an_empty_one() {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let old = r#"{
		"version": 1,
		"catalog_version": "VERSION",
		"blueprint": {
			"sheets": {"1": {
				"name": "main", "w": 20, "h": 20,
				"facilities": {"2": {"building": "unloader_1", "at": {"x": 2, "y": 2}, "rotation": 0}},
				"conduits": {}, "comments": {}
			}},
			"next_id": 2
		}
	}"#
	.replace("VERSION", &catalog.version);
	let document = Document::from_json(&old).expect("an old save parses");
	let session = Session::open(catalog, document).expect("opens");
	assert_eq!(*session.blueprint().scenario(), Scenario::default());
	assert_eq!(
		session
			.blueprint()
			.sheet(SheetId(1))
			.expect("sheet")
			.facilities
			.len(),
		1
	);
}

#[test]
fn a_scenario_that_listed_a_rate_per_item_opens_without_that_entry() {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let old = r#"{
		"version": 1,
		"catalog_version": "VERSION",
		"blueprint": {
			"sheets": {"1": {
				"name": "main", "w": 20, "h": 20,
				"facilities": {
					"2": {"building": "unloader_1", "at": {"x": 2, "y": 2}, "rotation": 0},
					"3": {"building": "unloader_1", "at": {"x": 8, "y": 2}, "rotation": 0}
				},
				"conduits": {}, "comments": {}
			}},
			"scenario": {"sources": {"2": {"item_iron_powder": 12.5}, "3": 7.5}},
			"next_id": 3
		}
	}"#
	.replace("VERSION", &catalog.version);
	let document = Document::from_json(&old).expect("an old save parses");
	let session = Session::open(catalog, document).expect("opens");
	assert_eq!(sources(&session), BTreeMap::from([(FacilityId(3), 7.5)]));
}

#[test]
fn a_share_code_keeps_a_spawner_with_its_rate_and_run() {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let mut session = Session::new(Arc::clone(&catalog));
	let sheet = Op::AddSheet {
		name: "main".to_owned(),
		w: 20,
		h: 20,
	};
	session.call(Origin::User, sheet).expect("add sheet");
	let spawner = place(&mut session, SheetId(1), "protogrid_spawner", (2, 2));
	let loader = place(&mut session, SheetId(1), "loader_1", (8, 2));
	session
		.call(Origin::User, set_item(spawner, "item_iron_powder"))
		.expect("item");
	session
		.call(Origin::User, rate(spawner, Some(12.5)))
		.expect("rate");
	let from = protogrid_core::PortRef {
		facility: spawner,
		port: 0,
	};
	let to = protogrid_core::PortRef {
		facility: loader,
		port: 0,
	};
	let connection = session.blueprint().connection(&catalog, from, to).expect("route");
	session.call(Origin::User, Op::from(connection)).expect("connect");

	let code = codec::encode(&session.document()).expect("encodes");
	let decoded = codec::decode(&code).expect("decodes");
	assert_eq!(decoded, session.document());
	let sheet = &decoded.blueprint.sheets()[&SheetId(1)];
	let buildings: Vec<&str> = sheet
		.facilities
		.values()
		.map(|facility| facility.building.0.as_str())
		.collect();
	assert_eq!(buildings, ["protogrid_spawner", "loader_1"]);
	assert_eq!(sheet.conduits.len(), 1);
	assert_eq!(
		decoded.blueprint.scenario().sources,
		BTreeMap::from([(spawner, 12.5)])
	);
}
