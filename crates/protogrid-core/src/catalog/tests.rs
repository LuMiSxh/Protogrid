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
fn only_the_relays_are_placed_outside_facilities() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let outside = |id: &str| {
		catalog
			.building(&BuildingId(id.into()))
			.expect("building present")
			.outside_only
	};
	assert_eq!(
		(
			outside("power_pole_2"),
			outside("power_pole_3"),
			outside("power_diffuser_1")
		),
		(true, true, false)
	);
}

#[test]
fn the_automation_cores_are_depot_stores_and_the_stashes_are_protocol_storage() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let building = |id: &str| {
		catalog
			.building(&BuildingId(id.into()))
			.expect("building present")
	};
	assert_eq!(building("sp_hub_1").depot, Some(Depot::Store));
	assert_eq!(building("sp_sub_hub_1").depot, Some(Depot::Store));
	assert_eq!(building("storager_1").storage, Some(Storage::Protocol));
	assert!(catalog.building(&BuildingId("storager_nop_1".into())).is_none());
}

#[test]
fn bundled_catalog_survives_a_json_round_trip() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let json = serde_json::to_string(&catalog).expect("catalog serializes");
	assert_eq!(Catalog::from_json(&json).expect("round trip parses"), catalog);
}

fn stack(item: &str, count: u32) -> ItemStack {
	ItemStack {
		item: ItemId(item.into()),
		count,
	}
}

#[test]
fn bundled_catalog_resolves_a_recipe_by_id() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let recipe = catalog
		.recipe(&RecipeId("pool_copper_enr_2".into()))
		.expect("hetonite mixing recipe");
	assert_eq!(recipe.building, BuildingId("mix_pool_2".into()));
	assert_eq!(
		recipe.inputs,
		[stack("item_liquid_copper_enr", 2), stack("item_iron_powder", 1)]
	);
	assert_eq!(
		recipe.outputs,
		[stack("item_copper_enr", 1), stack("item_liquid_sewage", 1)]
	);
	assert_eq!(recipe.duration_seconds, 2.0);
}

#[test]
fn bundled_catalog_resolves_an_item_by_id() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let item = catalog
		.item(&ItemId("item_liquid_copper".into()))
		.expect("cuprium solution");
	assert_eq!(item.name, "Cuprium Solution");
	assert_eq!(item.kind, ItemKind::Liquid);
	assert_eq!(item.icon.as_deref(), Some("item_liquid_copper"));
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

#[test]
fn an_item_without_a_colour_loads() {
	let catalog = Catalog::from_json(
		r#"{"version":"test","buildings":{},"items":{"item_x":{"id":"item_x","name":"X","kind":"Solid"}},"recipes":{}}"#,
	)
	.expect("a catalog from before item colours");
	assert_eq!(catalog.item(&ItemId("item_x".into())).expect("item").color, None);
}

#[test]
fn malformed_json_is_a_parse_error() {
	assert!(matches!(
		Catalog::from_json("{\"version\":"),
		Err(CatalogError::Parse(_))
	));
}
