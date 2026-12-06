// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::catalog::{BuildingId, ItemDef, ItemKind, Rarity};
use protogrid_core::sim::Supplies;
use protogrid_core::{Op, Origin, Rotation, Session, Settings, SheetId, Tile};

use super::*;

use super::outlets::{OutletPort, outlets, port_hits};
use super::rates::{SupplyRow, default_rate, rate_rows};

fn item(id: &str, name: &str, kind: ItemKind, extracted: bool) -> ItemDef {
	ItemDef {
		id: ItemId(id.to_owned()),
		name: name.to_owned(),
		kind,
		rarity: Rarity::Common,
		icon: None,
		color: None,
		extracted,
		placeable: false,
	}
}

/// A catalog with two extracted solids, an extracted liquid and a made solid.
fn catalog() -> Catalog {
	let defs = [
		item("item_iron", "Ferrium Ore", ItemKind::Solid, true),
		item("item_copper", "Copper Ore", ItemKind::Solid, true),
		item("item_water", "Water", ItemKind::Liquid, true),
		item("item_resin", "Resin", ItemKind::Solid, false),
	];
	Catalog {
		version: "test".to_owned(),
		buildings: BTreeMap::new(),
		items: defs.into_iter().map(|def| (def.id.clone(), def)).collect(),
		recipes: BTreeMap::new(),
		formation: None,
	}
}

fn supplies(rates: &[(&str, f64)]) -> Supplies {
	Supplies {
		defaults: true,
		rates: rates
			.iter()
			.map(|(id, rate)| (ItemId((*id).to_owned()), *rate))
			.collect(),
	}
}

fn row(id: &str, rate: f64, custom: bool) -> SupplyRow {
	SupplyRow {
		item: ItemId(id.to_owned()),
		rate,
		custom,
	}
}

#[test]
fn default_rows_are_the_extracted_solids() {
	let catalog = catalog();
	assert_eq!(
		rate_rows(&catalog, &Supplies::default()),
		vec![row("item_copper", 1000.0, false), row("item_iron", 1000.0, false),]
	);
}

#[test]
fn an_explicit_rate_overrides_a_default_and_reads_custom() {
	let catalog = catalog();
	let rows = rate_rows(&catalog, &supplies(&[("item_iron", 750.0)]));
	assert_eq!(
		rows,
		vec![row("item_copper", 1000.0, false), row("item_iron", 750.0, true),]
	);
}

#[test]
fn a_zero_rate_stays_listed_as_a_custom_off() {
	let catalog = catalog();
	let rows = rate_rows(&catalog, &supplies(&[("item_copper", 0.0)]));
	assert_eq!(
		rows,
		vec![row("item_copper", 0.0, true), row("item_iron", 1000.0, false),]
	);
}

#[test]
fn an_explicit_rate_adds_an_item_that_has_no_default() {
	let catalog = catalog();
	let rows = rate_rows(&catalog, &supplies(&[("item_resin", 50.0)]));
	assert_eq!(
		rows,
		vec![
			row("item_copper", 1000.0, false),
			row("item_iron", 1000.0, false),
			row("item_resin", 50.0, true),
		]
	);
}

#[test]
fn a_new_item_starts_at_the_default_only_for_an_extracted_solid() {
	let catalog = catalog();
	assert_eq!(default_rate(&catalog, &ItemId("item_iron".to_owned())), 1000.0);
	assert_eq!(default_rate(&catalog, &ItemId("item_water".to_owned())), 0.0);
	assert_eq!(default_rate(&catalog, &ItemId("item_resin".to_owned())), 0.0);
}

fn place(session: &mut Session, sheet: SheetId, building: &str, at: Tile) -> FacilityId {
	session
		.call(
			Origin::User,
			Op::Place {
				sheet,
				building: BuildingId(building.to_owned()),
				at,
				rotation: Rotation::Deg0,
				recipe: None,
			},
		)
		.expect("the facility places")
		.facilities[0]
}

#[test]
fn depot_outlets_list_belt_outputs_per_sheet_with_port_items_falling_back_to_the_item() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let mut session = Session::new(Arc::new(catalog.clone()));
	let first = session
		.call(
			Origin::User,
			Op::AddSheet {
				name: "First".to_owned(),
				w: 64,
				h: 64,
				margin: None,
			},
		)
		.expect("the first sheet is added")
		.sheets[0];
	let pac = place(&mut session, first, "sp_sub_hub_1", Tile::new(4, 4));
	session
		.call(
			Origin::User,
			Op::Configure {
				facility: pac,
				settings: Settings {
					item: Some(ItemId("item_copper_ore".to_owned())),
					..Settings::default()
				},
			},
		)
		.expect("the PAC takes a fallback item");
	session
		.call(
			Origin::User,
			Op::SetPortItem {
				facility: pac,
				port: 14,
				item: Some(ItemId("item_iron_ore".to_owned())),
			},
		)
		.expect("the first output takes its own item");
	let second = session
		.call(
			Origin::User,
			Op::AddSheet {
				name: "Second".to_owned(),
				w: 64,
				h: 64,
				margin: None,
			},
		)
		.expect("the second sheet is added")
		.sheets[0];
	let sub = place(&mut session, second, "sp_sub_hub_1", Tile::new(4, 4));

	let groups = outlets(session.blueprint(), &catalog);
	assert_eq!(groups.len(), 2);
	assert_eq!(groups[0].sheet, first);
	assert_eq!(groups[0].name, "First");
	assert_eq!(groups[0].outlets.len(), 1);
	assert_eq!(groups[0].outlets[0].facility, pac);
	let ports = &groups[0].outlets[0].ports;
	assert_eq!(ports.len(), 6);
	assert_eq!(
		ports[0],
		OutletPort {
			port: 14,
			item: Some(ItemId("item_iron_ore".to_owned())),
		}
	);
	assert_eq!(
		ports[1],
		OutletPort {
			port: 15,
			item: Some(ItemId("item_copper_ore".to_owned())),
		}
	);
	assert_eq!(groups[1].sheet, second);
	assert_eq!(groups[1].outlets[0].facility, sub);
}

#[test]
fn item_hits_leave_out_items_the_sprite_set_cannot_draw() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let sprites = Sprites::silent(&catalog);
	let ids = |hits: Vec<&ItemDef>| -> Vec<String> { hits.iter().map(|def| def.id.0.clone()).collect() };
	assert_eq!(
		ids(add_hits(&catalog, &sprites, &[], "fertilize")),
		Vec::<String>::new()
	);
	assert_eq!(
		ids(port_hits(&catalog, &sprites, "fertilize")),
		Vec::<String>::new()
	);
}
