// SPDX-License-Identifier: MPL-2.0
use super::*;

fn catalog() -> Catalog {
	Catalog::bundled().expect("bundled catalog parses")
}

fn ids(query: &str) -> Vec<String> {
	let catalog = catalog();
	search(&catalog, query)
		.iter()
		.map(|def| def.id.0.clone())
		.collect()
}

fn category(id: &str) -> Category {
	let catalog = catalog();
	let def = catalog
		.building(&BuildingId(id.to_owned()))
		.expect("building present");
	Category::of(def)
}

fn category_ids(category: Category) -> Vec<String> {
	let catalog = catalog();
	grouped(&catalog, "")
		.remove(&category)
		.expect("category present")
		.into_iter()
		.map(|def| def.id.0.clone())
		.collect()
}

#[test]
fn matches_names_and_ids_case_insensitively() {
	assert_eq!(ids("REFINING"), ["furnance_nop_1"]);
	assert_eq!(ids("furnance_1"), ["furnance_nop_1"]);
	assert_eq!(ids("pylon xir"), ["power_diffuser_2"]);
	assert_eq!(ids("log_pipe_conn"), ["log_pipe_connector"]);
}

#[test]
fn an_empty_query_lists_every_building_and_a_miss_none() {
	assert_eq!(ids("").len(), 58);
	assert_eq!(ids("zzz"), Vec::<String>::new());
}

#[test]
fn the_order_lists_every_canonical_facility_exactly_once() {
	let catalog = catalog();
	let mut listed = ORDER.to_vec();
	listed.sort_unstable();
	let mut unique = listed.clone();
	unique.dedup();
	assert_eq!(listed, unique, "the palette order repeats a facility");

	let mut canonical: Vec<&str> = catalog.facilities().map(|def| def.id.0.as_str()).collect();
	canonical.sort_unstable();
	assert_eq!(listed, canonical);
}

#[test]
fn depot_parts_and_the_rebuilt_supply_port_take_their_categories() {
	assert_eq!(category("log_hongs_bus"), Category::Infrastructure);
	assert_eq!(category("log_hongs_bus_source"), Category::Infrastructure);
	assert_eq!(category("loader_1"), Category::Logistics);
	assert_eq!(category("unloader_1"), Category::Logistics);
	assert_eq!(category("wonder_supply_port_1"), Category::Storage);
}

#[test]
fn the_categories_show_in_display_order() {
	let catalog = catalog();
	let order: Vec<Category> = grouped(&catalog, "").into_keys().collect();
	assert_eq!(
		order,
		[
			Category::Extraction,
			Category::Logistics,
			Category::Storage,
			Category::Production,
			Category::Power,
			Category::Infrastructure,
			Category::Simulation,
		]
	);
}

#[test]
fn the_power_group_keeps_the_pylons_out_and_lists_the_diffusers_before_the_station() {
	assert_eq!(
		category_ids(Category::Power),
		["power_diffuser_1", "power_diffuser_2", "power_station_1"]
	);
	assert!(!ids("power_pole").iter().any(|id| id.starts_with("power_pole_")));
}
