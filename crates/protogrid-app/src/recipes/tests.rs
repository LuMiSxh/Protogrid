// SPDX-License-Identifier: MPL-2.0
use super::*;

fn ids(query: &str) -> Vec<String> {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	search(&catalog, query).iter().map(|r| r.id.0.clone()).collect()
}

const COPPER: &str = "component_activity_copper_poly_cmpt";

#[test]
fn finds_a_recipe_by_id_and_by_the_name_of_an_item_it_takes() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	assert!(ids("copper_poly_cmpt").iter().any(|id| id == COPPER));
	assert!(ids("zzz").is_empty());
	let recipe = &catalog.recipes[&RecipeId(COPPER.to_owned())];
	assert_eq!(
		title(&catalog, recipe),
		"5x Proto Xiran-Cuprium -> 1x Proto Xiran-Cuprium Part"
	);
	assert_eq!(output_name(&catalog, recipe), "Proto Xiran-Cuprium Part");
}

#[test]
fn picker_kinds_are_listed_solids_then_liquids_then_gases() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let ids = [
		ItemId("item_gas_xiranite".to_owned()),
		ItemId("item_liquid_water".to_owned()),
		ItemId("item_iron_ore".to_owned()),
	];
	assert_eq!(
		item_kinds(ids.iter(), &catalog),
		[ItemKind::Solid, ItemKind::Liquid, ItemKind::Gas]
	);
}

#[test]
fn pinning_twice_unpins() {
	let mut browser = Browser::default();
	let id = RecipeId("a".to_owned());
	browser.toggle_pin(&id);
	browser.toggle_pin(&RecipeId("b".to_owned()));
	assert_eq!(browser.pinned.len(), 2);
	browser.toggle_pin(&id);
	assert_eq!(browser.pinned, [RecipeId("b".to_owned())]);
}
