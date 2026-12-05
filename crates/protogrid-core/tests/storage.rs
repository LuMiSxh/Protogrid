// SPDX-License-Identifier: MPL-2.0
//! Protocol Stash modes and per-output-port items of the depot stores.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::catalog::{BuildingId, Catalog, ItemId};
use protogrid_core::codec;
use protogrid_core::{
	Document, Error, FacilityId, Op, Origin, Rotation, Session, Settings, SheetId, StorageMode, Tile,
};

const SHEET: SheetId = SheetId(1);
const SOLID: &str = "item_iron_powder";
const OTHER_SOLID: &str = "item_copper_enr";
const LIQUID: &str = "item_liquid_water";

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

fn session() -> Session {
	let mut session = Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")));
	let add = Op::AddSheet {
		name: "main".to_owned(),
		w: 20,
		h: 20,
	};
	session.call(Origin::User, add).expect("add sheet");
	session
}

fn place(session: &mut Session, building: &str, x: i32, y: i32) -> FacilityId {
	let place = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: Tile::new(x, y),
		rotation: Rotation::Deg0,
		recipe: None,
	};
	session.call(Origin::User, place).expect("place").facilities[0]
}

fn settings_of(session: &Session, facility: FacilityId) -> Settings {
	let (_, placed) = session.blueprint().facility(facility).expect("facility");
	placed.settings.clone()
}

#[test]
fn a_remote_stash_keeps_default_settings_out_of_the_json() {
	assert_eq!(
		serde_json::to_value(Settings::default()).expect("json"),
		serde_json::json!({})
	);
}

#[test]
fn a_protocol_stash_takes_local_and_everything_else_stays_remote() {
	let mut session = session();
	let stash = place(&mut session, "storager_1", 12, 0);
	session
		.call(
			Origin::User,
			Op::SetStorageMode {
				facility: stash,
				mode: StorageMode::Local,
			},
		)
		.expect("local");
	assert_eq!(settings_of(&session, stash).storage_mode, StorageMode::Local);
	session.undo().expect("undo");
	assert_eq!(settings_of(&session, stash).storage_mode, StorageMode::Remote);

	let oven = place(&mut session, "furnance_1", 0, 12);
	assert!(matches!(
		session.call(
			Origin::User,
			Op::SetStorageMode {
				facility: oven,
				mode: StorageMode::Local,
			}
		),
		Err(Error::InvalidStorageMode { facility, .. }) if facility == oven
	));
	assert_eq!(settings_of(&session, oven).storage_mode, StorageMode::Remote);
}

#[test]
fn each_output_port_of_a_store_takes_its_own_solid_and_clears() {
	let mut session = session();
	let store = place(&mut session, "sp_hub_1", 0, 0);
	let port_item = |port: usize, id: Option<&str>| Op::SetPortItem {
		facility: store,
		port,
		item: id.map(item),
	};
	session
		.call(Origin::User, port_item(14, Some(SOLID)))
		.expect("port 14");
	session
		.call(Origin::User, port_item(15, Some(OTHER_SOLID)))
		.expect("port 15");
	assert_eq!(
		settings_of(&session, store).port_items,
		BTreeMap::from([(14, item(SOLID)), (15, item(OTHER_SOLID))])
	);

	session.call(Origin::User, port_item(14, None)).expect("clear");
	assert_eq!(
		settings_of(&session, store).port_items,
		BTreeMap::from([(15, item(OTHER_SOLID))])
	);
}

#[test]
fn port_items_are_only_for_depots_on_output_belt_ports_with_solids() {
	let mut session = session();
	let store = place(&mut session, "sp_hub_1", 0, 0);
	let oven = place(&mut session, "furnance_1", 12, 12);
	let set = |facility, port, id: &str| Op::SetPortItem {
		facility,
		port,
		item: Some(item(id)),
	};

	for (facility, port) in [(store, 0), (store, 99), (oven, 0)] {
		assert!(
			matches!(
				session.call(Origin::User, set(facility, port, SOLID)),
				Err(Error::InvalidPortItem { facility: rejected, port: found, .. })
					if rejected == facility && found == port
			),
			"{facility:?} port {port}"
		);
	}
	assert!(matches!(
		session.call(Origin::User, set(store, 14, LIQUID)),
		Err(Error::InvalidPortItem { .. })
	));
	session
		.call(Origin::User, set(store, 14, SOLID))
		.expect("a solid on an output belt port");
}

#[test]
fn storage_and_port_items_survive_save_and_share() {
	let mut session = session();
	let store = place(&mut session, "sp_hub_1", 0, 0);
	let stash = place(&mut session, "storager_1", 12, 0);
	session
		.call(
			Origin::User,
			Op::SetStorageMode {
				facility: stash,
				mode: StorageMode::Local,
			},
		)
		.expect("local");
	session
		.call(
			Origin::User,
			Op::SetPortItem {
				facility: store,
				port: 14,
				item: Some(item(SOLID)),
			},
		)
		.expect("port item");

	let json = session.document().to_json().expect("save");
	let saved: serde_json::Value = serde_json::from_str(&json).expect("json");
	let facilities = &saved["blueprint"]["sheets"]["1"]["facilities"];
	let store_key = store.0.to_string();
	let stash_key = stash.0.to_string();
	assert_eq!(
		facilities[store_key.as_str()]["settings"]["port_items"]["14"],
		SOLID
	);
	assert_eq!(
		facilities[stash_key.as_str()]["settings"]["storage_mode"],
		"local"
	);

	let document = Document::from_json(&json).expect("load");
	let reopened = Session::open(session.shared_catalog(), document.clone()).expect("open");
	assert_eq!(
		settings_of(&reopened, store).port_items,
		BTreeMap::from([(14, item(SOLID))])
	);
	assert_eq!(settings_of(&reopened, stash).storage_mode, StorageMode::Local);

	let code = codec::encode(&document).expect("encode");
	let decoded = codec::decode(&code).expect("decode");
	let sheet = decoded.blueprint.sheet(SHEET).expect("sheet");
	assert_eq!(
		sheet.facilities[&store].settings.port_items,
		BTreeMap::from([(14, item(SOLID))])
	);
	assert_eq!(sheet.facilities[&stash].settings.storage_mode, StorageMode::Local);
}
