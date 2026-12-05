// SPDX-License-Identifier: MPL-2.0
//! A source's item is a facility setting and its rate a session op: undoable, dropped with the facility,
//! rejected when malformed.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::catalog::{BuildingDef, BuildingId, Catalog, Depot, ItemId, Side};
use protogrid_core::codec;
use protogrid_core::sim::{DEFAULT_SUPPLY, Prime, Supplies};
use protogrid_core::{
	Document, Error, FacilityId, Op, Origin, Placement, Rotation, Scenario, Session, Settings, SheetId, Tile,
};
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
			..Settings::default()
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

/// The 4x4 bus a depot part attaches to in these fixtures.
const BUS: &str = "log_hongs_bus_source";

fn place(session: &mut Session, sheet: SheetId, building: &str, at: (i32, i32)) -> FacilityId {
	let id = BuildingId(building.to_owned());
	let def = session
		.catalog()
		.building(&id)
		.expect("building is in the catalog");
	let part = Op::Place {
		sheet,
		building: id,
		at: Tile::new(at.0, at.1),
		rotation: Rotation::Deg0,
		recipe: None,
	};
	if !matches!(def.depot, Some(Depot::Loader | Depot::Unloader)) {
		return session.call(Origin::User, part).expect("place").facilities[0];
	}
	for bus_at in bus_spots(def, Tile::new(at.0, at.1), Rotation::Deg0) {
		let bus = Op::Place {
			sheet,
			building: BuildingId(BUS.to_owned()),
			at: bus_at,
			rotation: Rotation::Deg0,
			recipe: None,
		};
		let batch = Op::Batch {
			ops: vec![part.clone(), bus],
		};
		if let Ok(outcome) = session.call(Origin::User, batch) {
			return outcome.facilities[0];
		}
	}
	panic!("no free Depot Bus spot for {building} at {at:?}");
}

/// The first spot tried is behind the part's port, then east and west and the remaining sides.
fn bus_spots(def: &BuildingDef, at: Tile, rotation: Rotation) -> Vec<Tile> {
	let placement = Placement { def, at, rotation };
	let footprint = placement.footprint();
	let port_side = placement.ports().next().map(|port| port.side);
	let mut sides = Vec::new();
	if let Some(behind) = port_side.map(Side::opposite) {
		sides.push(behind);
	}
	for side in [Side::East, Side::West, Side::North, Side::South] {
		if Some(side) != port_side && !sides.contains(&side) {
			sides.push(side);
		}
	}
	sides
		.into_iter()
		.map(|side| match side {
			Side::North => Tile::new(footprint.min.x - 1, footprint.min.y - 4),
			Side::South => Tile::new(footprint.min.x - 1, footprint.min.y + footprint.h),
			Side::East => Tile::new(footprint.min.x + footprint.w, footprint.min.y - 1),
			Side::West => Tile::new(footprint.min.x - 4, footprint.min.y - 1),
		})
		.collect()
}

/// The bus most recently placed by [`place`] on `sheet`.
fn latest_bus(session: &Session, sheet: SheetId) -> FacilityId {
	session
		.blueprint()
		.sheet(sheet)
		.expect("sheet")
		.facilities
		.iter()
		.rev()
		.find_map(|(&id, facility)| (facility.building.0 == BUS).then_some(id))
		.expect("a bus was placed")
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
				conduits: Vec::new(),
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
	let rig = place(&mut session, SheetId(1), "miner_2", (10, 2));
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
	let clip = session
		.copy(&[source, latest_bus(&session, SheetId(1))])
		.expect("copy");
	let pasted = Op::Paste {
		sheet: SheetId(1),
		dx: 8,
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
	let clip = session
		.copy(&[source, latest_bus(&session, SheetId(1))])
		.expect("copy");
	let paste = Op::Paste {
		sheet: SheetId(1),
		dx: 8,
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
				conduits: Vec::new(),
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
			..Settings::default()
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
	let rig = place(&mut session, SheetId(1), "miner_1", (10, 2));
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
				"facilities": {
					"2": {"building": "unloader_1", "at": {"x": 2, "y": 2}, "rotation": 0},
					"3": {"building": "log_hongs_bus_source", "at": {"x": 5, "y": 1}, "rotation": 0}
				},
				"conduits": {}, "comments": {}
			}},
			"next_id": 3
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
		2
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
					"3": {"building": "unloader_1", "at": {"x": 10, "y": 2}, "rotation": 0},
					"4": {"building": "log_hongs_bus_source", "at": {"x": 5, "y": 1}, "rotation": 0},
					"5": {"building": "log_hongs_bus_source", "at": {"x": 13, "y": 1}, "rotation": 0}
				},
				"conduits": {}, "comments": {}
			}},
			"scenario": {"sources": {"2": {"item_iron_powder": 12.5}, "3": 7.5}},
			"next_id": 5
		}
	}"#
	.replace("VERSION", &catalog.version);
	let document = Document::from_json(&old).expect("an old save parses");
	let session = Session::open(catalog, document).expect("opens");
	assert_eq!(sources(&session), BTreeMap::from([(FacilityId(3), 7.5)]));
}

#[test]
fn supplies_default_extracted_solids_to_a_thousand_and_fluids_and_gases_to_zero() {
	let catalog = Catalog::bundled().expect("bundled catalog");
	let supplies = Supplies::default();
	assert_eq!(supplies.rate(&catalog, &item("item_iron_ore")), DEFAULT_SUPPLY);
	assert_eq!(
		supplies.rate(&catalog, &item("item_originium_ore")),
		DEFAULT_SUPPLY
	);
	assert_eq!(supplies.rate(&catalog, &item("item_liquid_water")), 0.0);
	assert_eq!(supplies.rate(&catalog, &item("item_gas_inert")), 0.0);
	assert_eq!(
		supplies.rate(&catalog, &item(IRON)),
		0.0,
		"a made item has no default supply"
	);
}

#[test]
fn an_explicit_supply_overrides_the_default_and_zero_disables_it() {
	let (mut session, _) = session_with_source();
	let catalog = session.shared_catalog();
	let supply = |id: &str, rate: Option<f64>| Op::SetSupply { item: item(id), rate };

	session
		.call(Origin::User, supply(CARBON, Some(250.0)))
		.expect("supply a made item");
	assert_eq!(
		session
			.blueprint()
			.scenario()
			.supplies
			.rate(&catalog, &item(CARBON)),
		250.0
	);

	session
		.call(Origin::User, supply("item_iron_ore", Some(0.0)))
		.expect("turn the default off");
	assert_eq!(
		session
			.blueprint()
			.scenario()
			.supplies
			.rate(&catalog, &item("item_iron_ore")),
		0.0
	);

	session
		.call(Origin::User, supply("item_iron_ore", None))
		.expect("remove the override");
	assert_eq!(
		session
			.blueprint()
			.scenario()
			.supplies
			.rate(&catalog, &item("item_iron_ore")),
		DEFAULT_SUPPLY
	);
}

#[test]
fn a_supply_needs_a_catalog_item_and_a_sane_number() {
	let (mut session, _) = session_with_source();
	assert!(matches!(
		session.call(
			Origin::User,
			Op::SetSupply {
				item: item("item_nope"),
				rate: Some(5.0),
			}
		),
		Err(Error::UnknownItem(_))
	));
	for bad in [-1.0, f64::NAN, f64::INFINITY] {
		assert!(matches!(
			session.call(
				Origin::User,
				Op::SetSupply {
					item: item("item_iron_ore"),
					rate: Some(bad),
				}
			),
			Err(Error::InvalidSupply { .. })
		));
	}
	assert_eq!(session.blueprint().scenario().supplies.rates, BTreeMap::new());
}

#[test]
fn supplies_survive_save_and_share() {
	let (mut session, _) = session_with_source();
	for (id, rate) in [("item_iron_ore", 0.0), ("item_liquid_water", 25.0)] {
		session
			.call(
				Origin::User,
				Op::SetSupply {
					item: item(id),
					rate: Some(rate),
				},
			)
			.expect("supply");
	}
	let expected = BTreeMap::from([(item("item_iron_ore"), 0.0), (item("item_liquid_water"), 25.0)]);

	let json = session.document().to_json().expect("save");
	let document = Document::from_json(&json).expect("load");
	let reopened = Session::open(session.shared_catalog(), document.clone()).expect("open");
	assert_eq!(reopened.blueprint().scenario().supplies.rates, expected);

	let code = codec::encode(&document).expect("encode");
	let decoded = codec::decode(&code).expect("decode");
	assert_eq!(decoded.blueprint.scenario().supplies.rates, expected);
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
	assert_eq!(
		buildings,
		["protogrid_spawner", "loader_1", "log_hongs_bus_source"]
	);
	assert_eq!(sheet.conduits.len(), 1);
	assert_eq!(
		decoded.blueprint.scenario().sources,
		BTreeMap::from([(spawner, 12.5)])
	);
}
