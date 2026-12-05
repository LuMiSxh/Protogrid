// SPDX-License-Identifier: MPL-2.0
use protogrid_core::Settings;
use protogrid_core::catalog::RecipeId;

use super::*;

fn facility(building: &str, recipe: Option<&str>, item: Option<&str>) -> Facility {
	Facility {
		building: protogrid_core::catalog::BuildingId(building.to_owned()),
		at: Tile::new(0, 0),
		rotation: Rotation::Deg0,
		recipe: recipe.map(|id| RecipeId(id.to_owned())),
		extra_recipes: Vec::new(),
		settings: Settings {
			item: item.map(|id| ItemId(id.to_owned())),
			limit: None,
			environment: None,
			..Settings::default()
		},
	}
}

#[test]
fn the_badge_shows_the_first_output_of_the_recipe_or_the_item_of_a_control_port() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let badge = |facility: Facility| badge_item(&facility, &catalog).map(|item| item.0.clone());
	assert_eq!(
		badge(facility(
			"component_mc_1",
			Some("component_activity_copper_poly_cmpt"),
			None
		))
		.as_deref(),
		Some("item_activity_copper_poly_cmpt")
	);
	assert_eq!(
		badge(facility("dismantler_1", Some("dismantler_copper_acid_1"), None)).as_deref(),
		Some("item_copper_bottle")
	);
	assert_eq!(
		badge(facility("log_conditioner", None, Some("item_iron_powder"))).as_deref(),
		Some("item_iron_powder")
	);
	assert_eq!(badge(facility("log_conditioner", None, None)), None);
}

#[test]
fn the_badge_ring_takes_the_rarity_of_its_item() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let rarity = |item: Option<&str>| badge_rarity(&facility("log_conditioner", None, item), &catalog);
	assert_eq!(rarity(Some("item_iron_ore")), Rarity::Common);
	assert_eq!(rarity(Some("item_iron_enr")), Rarity::Rare);
	assert_eq!(rarity(None), Rarity::Common);
}

#[test]
fn a_conduit_unit_takes_the_layer_of_its_control_port_or_ports_and_other_facilities_none() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let unit_layer = |building: &str| {
		place(FacilityId(0), &facility(building, None, None), &catalog)
			.expect("bundled building resolves")
			.unit_layer
	};
	assert_eq!(unit_layer("log_pipe_conditioner"), Some(Layer::Pipe));
	assert_eq!(unit_layer("log_splitter"), Some(Layer::Belt));
	assert_eq!(unit_layer("furnance_1"), None);
}
