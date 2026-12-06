// SPDX-License-Identifier: MPL-2.0

use super::*;

fn count(def: &BuildingDef, flow: Flow, layer: Layer) -> usize {
	def.ports
		.iter()
		.filter(|port| port.flow == flow && port.layer == layer)
		.count()
}

#[test]
fn bundled_catalog_matches_the_pinned_game_data() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	assert_eq!(catalog.version, "1.7.2@12286495-6");
	assert_eq!(catalog.buildings.len(), 63);
	assert_eq!(catalog.facilities().count(), 60);

	let furnace = catalog
		.building(&BuildingId("furnance_1".into()))
		.expect("refining unit");
	assert_eq!(furnace.name, "Refining Unit");
	assert_eq!(furnace.size, Size { w: 3, h: 3 });
	assert_eq!(furnace.power_draw, 5);
	assert_eq!(count(furnace, Flow::Input, Layer::Belt), 3);
	assert_eq!(count(furnace, Flow::Input, Layer::Pipe), 1);
	assert_eq!(count(furnace, Flow::Output, Layer::Belt), 3);
	assert_eq!(count(furnace, Flow::Output, Layer::Pipe), 1);
	assert_eq!(
		furnace.ports[3],
		PortDef {
			side: Side::West,
			offset: 1,
			flow: Flow::Input,
			layer: Layer::Pipe
		}
	);
}

#[test]
fn the_relays_the_automation_cores_and_the_stashes_have_their_placement_and_storage() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let cases = [
		("power_pole_2", true, None, None),
		("power_pole_3", true, None, None),
		("power_diffuser_1", false, None, None),
		("sp_hub_1", false, Some(Depot::Store), None),
		("sp_sub_hub_1", false, Some(Depot::Store), None),
		("storager_1", false, None, Some(Storage::Protocol)),
	];
	for (id, outside_only, depot, storage) in cases {
		let building = catalog
			.building(&BuildingId(id.into()))
			.expect("building present");
		assert_eq!(
			(building.outside_only, building.depot, building.storage),
			(outside_only, depot, storage),
			"{id}"
		);
	}
	assert_eq!(
		catalog
			.building(&BuildingId("storager_nop_1".into()))
			.map(|building| building.name.as_str()),
		None
	);
}

#[test]
fn an_item_without_a_colour_loads() {
	let catalog = Catalog::from_json(
		r#"{"version":"test","buildings":{},"items":{"item_x":{"id":"item_x","name":"X","kind":"Solid"}},"recipes":{}}"#,
	)
	.expect("a catalog from before item colours");
	assert_eq!(catalog.item(&ItemId("item_x".into())).expect("item").color, None);
}

#[test]
fn filterable_items_keep_filled_containers_and_drop_placing_items() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let items = catalog.filterable_items(Layer::Belt);
	let name_of = |id: &str| {
		items
			.iter()
			.find(|item| item.id.0 == id)
			.map(|item| item.name.as_str())
	};
	assert_eq!(name_of("item_copper_bottle"), Some("Cuprium Bottle"));
	assert_eq!(
		name_of("item_fbottle_copper_water"),
		Some("Cuprium Bottle (Clean Water)")
	);
	assert_eq!(name_of("item_port_loader_1"), None);
	assert_eq!(name_of("item_port_travel_pole_1"), None);
	assert_eq!(name_of("item_port_travel_pole_nop_1"), None);
}
