// SPDX-License-Identifier: MPL-2.0
//! Version 1 saves and share codes carry the game's own ids. `fixtures/blueprint.json` is such a save
//! and `fixtures/v1-share-code.txt` such a code; opening either renames every id to the display-name slug.

use std::collections::BTreeMap;

use protogrid_core::catalog::{BuildingId, ItemId, RecipeId};
use protogrid_core::{Document, FacilityId, Session, codec};

mod support;
use support::SHEET;

fn building(session: &Session, facility: u32) -> String {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	sheet.facilities[&FacilityId(facility)].building.0.clone()
}

#[test]
fn a_v1_save_opens_with_its_buildings_recipes_items_and_primes_renamed() {
	let session = support::session("codec-rich");
	let facilities = &session.blueprint().sheet(SHEET).expect("sheet").facilities;

	let buildings: Vec<&str> = facilities
		.values()
		.map(|facility| facility.building.0.as_str())
		.collect();
	assert_eq!(
		buildings,
		[
			"spawner",
			"depot_loader",
			"depot_bus_port",
			"forge_of_the_sky",
			"pipe_control_port",
			"gas_dispersing_unit",
		]
	);
	assert_eq!(
		facilities[&FacilityId(6)].recipe,
		Some(RecipeId("xiranite_from_carbon_and_clean_water".to_owned()))
	);
	assert_eq!(
		facilities[&FacilityId(2)].settings.item,
		Some(ItemId("ferrium_powder".to_owned()))
	);
	assert_eq!(
		facilities[&FacilityId(7)].settings.item,
		Some(ItemId("clean_water".to_owned()))
	);
	assert_eq!(
		facilities[&FacilityId(8)].settings.environment,
		Some(ItemId("inergen".to_owned()))
	);
	let prime = &session.blueprint().scenario().primes[&FacilityId(6)];
	assert_eq!((prime.item.0.as_str(), prime.count), ("clean_water", 25));
}

#[test]
fn a_v1_share_code_opens_with_every_kind_of_id_renamed() {
	let code = include_str!("fixtures/v1-share-code.txt");
	let document = codec::decode(code).expect("a v1 code is still read");
	assert_eq!(document.version, 1);
	let session = Session::open(support::catalog(), document).expect("opens");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");

	assert_eq!(building(&session, 2), "expanded_crucible");
	assert_eq!(
		sheet.facilities[&FacilityId(2)].recipe,
		Some(RecipeId(
			"hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible".to_owned()
		))
	);
	assert_eq!(
		sheet.facilities[&FacilityId(2)].extra_recipes,
		[RecipeId(
			"seed_oil_from_oilseed_bloom_and_clean_water_in_reactor_crucible".to_owned()
		)]
	);
	assert_eq!(building(&session, 3), "automation_core");
	assert_eq!(
		sheet.facilities[&FacilityId(3)].settings.port_items,
		BTreeMap::from([(0, ItemId("ferrium_ore".to_owned()))])
	);
	assert_eq!(building(&session, 4), "protocol_stash");
	let scenario = session.blueprint().scenario();
	assert_eq!(scenario.primes[&FacilityId(2)].item.0, "clean_water");
	assert_eq!(
		scenario.supplies.rates,
		BTreeMap::from([(ItemId("ferrium_ore".to_owned()), 750.0)])
	);
}

#[test]
fn a_v1_save_reads_as_a_version_1_document_and_saves_as_version_2() {
	let json = include_str!("fixtures/blueprint.json");
	let document = Document::from_json(json).expect("a v1 save is still read");
	assert_eq!(document.version, 1);
	let session = Session::open(support::catalog(), document).expect("opens");
	assert_eq!(session.document().version, 2);
	assert!(
		session
			.document()
			.blueprint
			.sheets()
			.values()
			.flat_map(|sheet| sheet.facilities.values())
			.all(|facility| support::catalog()
				.building(&BuildingId(facility.building.0.clone()))
				.is_some())
	);
}

/// A version 2 save of the `codec-rich` sheet in which facility 2 still has an id a later game update
/// renamed: the alias table must apply to it although the format is current.
fn v2_document_with_a_renamed_id() -> Document {
	let mut json = serde_json::to_value(support::session("codec-rich").document()).expect("json");
	assert_eq!(json["version"], 2);
	json["blueprint"]["sheets"]["1"]["facilities"]["2"]["building"] = "storager_nop_1".into();
	serde_json::from_value(json).expect("a v2 document")
}

#[test]
fn a_v2_save_with_a_renamed_id_opens_with_the_current_id() {
	let session = Session::open(support::catalog(), v2_document_with_a_renamed_id()).expect("opens");
	assert_eq!(building(&session, 2), "protocol_stash");
}

#[test]
fn a_v2_share_code_with_a_renamed_id_opens_with_the_current_id() {
	let code = codec::encode(&v2_document_with_a_renamed_id()).expect("encodes");
	let document = codec::decode(&code).expect("decodes");
	let session = Session::open(support::catalog(), document).expect("opens");
	assert_eq!(building(&session, 2), "protocol_stash");
}

#[test]
fn supply_rates_of_two_ids_renamed_to_one_item_add_up() {
	let mut json = serde_json::to_value(support::session("codec-rich").document()).expect("json");
	json["blueprint"]["scenario"]["supplies"] = serde_json::json!({
		"rates": {
			"item_port_travel_pole_1": 30.0,
			"item_port_travel_pole_nop_1": 12.5,
			"ferrium_ore": 60.0,
		}
	});
	let document: Document = serde_json::from_value(json).expect("a v2 document");
	let session = Session::open(support::catalog(), document).expect("opens");
	assert_eq!(
		session.blueprint().scenario().supplies.rates,
		BTreeMap::from([
			(ItemId("ferrium_ore".to_owned()), 60.0),
			(ItemId("zipline_pylon".to_owned()), 42.5),
		])
	);
}
