// SPDX-License-Identifier: MPL-2.0
use std::collections::BTreeSet;

use super::*;

#[test]
fn every_item_of_a_recipe_has_an_icon() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let sprites = Sprites::silent(&catalog);
	let missing: BTreeSet<&str> = catalog
		.recipes
		.values()
		.flat_map(|recipe| recipe.inputs.iter().chain(&recipe.outputs))
		.filter(|stack| sprites.item_icon(&stack.item.0).is_none())
		.map(|stack| stack.item.0.as_str())
		.collect();
	assert_eq!(
		missing,
		BTreeSet::new(),
		"items without an icon; run `just sprites`"
	);
}

#[test]
fn only_items_with_a_sprite_report_one() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let sprites = Sprites::silent(&catalog);
	assert!(sprites.has_item_icon("item_iron_ore"));
	assert!(!sprites.has_item_icon("item_fertilize_1"));
}

#[test]
fn every_building_of_the_bundled_catalog_has_a_composed_image() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let missing: Vec<&str> = catalog
		.facilities()
		.flat_map(|facility| catalog.variants(&facility.id))
		.filter(|def| !def.sim_only)
		.map(|def| def.id.0.as_str())
		.filter(|id| !COMPOSED.iter().any(|(name, _)| name == id))
		.collect();
	assert_eq!(
		missing,
		Vec::<&str>::new(),
		"no composed image; run `just sprites`"
	);
}
