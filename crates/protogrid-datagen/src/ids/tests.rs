// SPDX-License-Identifier: MPL-2.0

use super::*;
use protogrid_core::catalog::{Aliases, BuildingId, Category, ItemDef, ItemKind, Rarity, Size};

#[test]
fn slug_lowercases_collapses_and_trims() {
	assert_eq!(slug("Cuprium Ore"), "cuprium_ore");
	assert_eq!(slug("  Hetonite -- (Gas)  "), "hetonite_gas");
}

#[test]
fn slug_spells_out_numerals_so_tiers_stay_apart() {
	assert_eq!(slug("Aero-Salvager Ⅱ"), "aero_salvager_ii");
	assert_eq!(slug("Xiranite Nexus XC-Ⅰ"), "xiranite_nexus_xc_i");
	assert_eq!(slug("Seš'qa Style Fillet"), "ses_qa_style_fillet");
}

fn item(id: &str, name: &str) -> (ItemId, ItemDef) {
	let def = ItemDef {
		id: ItemId(id.to_owned()),
		name: name.to_owned(),
		kind: ItemKind::Solid,
		rarity: Rarity::Common,
		icon: None,
		color: None,
		extracted: false,
		placeable: false,
	};
	(def.id.clone(), def)
}

#[test]
fn two_items_with_one_name_fail_naming_both() {
	let catalog = Catalog {
		items: [item("a_1", "Twin Ore"), item("a_2", "Twin  Ore")].into(),
		..Catalog::default()
	};
	let error = aliases(&catalog).expect_err("the clash fails");
	assert_eq!(
		error.to_string(),
		"items: a_1, a_2 all slug to `twin_ore`; settle it in ids::OVERRIDES"
	);
}

#[test]
fn a_nop_copy_is_dropped_only_when_it_matches_its_base() {
	let defs = [
		("a_1", 5),
		("a_nop_1", 5),
		("b_1", 1),
		("b_nop_1", 2),
		("c_nop_1", 3),
	];
	let copies = power_only_copies(defs.iter().map(|(id, def)| (*id, def)), |copy, base| copy == base);
	assert_eq!(copies, BTreeMap::from([("a_nop_1".to_owned(), "a_1".to_owned())]));
}

fn table(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
	pairs
		.iter()
		.map(|(old, new)| ((*old).to_owned(), (*new).to_owned()))
		.collect()
}

fn accumulated(
	earlier: &[(&str, &str)],
	renames: &[(&str, &str)],
) -> Result<BTreeMap<String, String>, IdError> {
	accumulate_kind("items", table(earlier), &table(renames))
}

#[test]
fn a_slug_this_run_renames_becomes_an_alias_of_its_replacement() {
	let merged = accumulated(&[("g_1", "old_name")], &[("g_1", "new_name")]).expect("merges");
	assert_eq!(merged, table(&[("g_1", "new_name"), ("old_name", "new_name")]));
}

#[test]
fn aliases_of_a_renamed_slug_follow_it_to_the_current_id() {
	let merged = accumulated(&[("g_1", "second"), ("first", "second")], &[("g_1", "third")]).expect("merges");
	assert_eq!(
		merged,
		table(&[("g_1", "third"), ("first", "third"), ("second", "third")])
	);
}

#[test]
fn an_unchanged_run_keeps_the_table_and_a_dropped_game_id_keeps_its_alias() {
	let earlier = [("g_1", "one"), ("gone_1", "gone")];
	let merged = accumulated(&earlier, &[("g_1", "one")]).expect("merges");
	assert_eq!(merged, table(&earlier));
}

#[test]
fn a_game_id_that_becomes_its_own_slug_is_no_alias() {
	let merged = accumulated(&[("g_1", "old_name")], &[("g_1", "g_1")]).expect("merges");
	assert_eq!(merged, table(&[("old_name", "g_1")]));
}

#[test]
fn an_alias_that_is_a_live_id_fails() {
	let error = accumulated(&[("stale", "gone")], &[("g_2", "stale")]).expect_err("clash");
	assert_eq!(
		error.to_string(),
		"items: `stale` is a live id and also an alias of an earlier one; remove it from the alias table"
	);
}

#[test]
fn aliases_that_lead_in_a_circle_fail() {
	let error = accumulated(&[("a", "b"), ("b", "a")], &[]).expect_err("cycle");
	assert_eq!(error.to_string(), "items: the aliases of `a` lead in a circle");
}

#[test]
fn a_power_only_copy_leaves_the_catalog_and_maps_to_its_base() {
	let building = |id: &str, item: &str, power_draw: u32| BuildingDef {
		id: BuildingId(id.to_owned()),
		name: "Sprinkler".to_owned(),
		category: Category::Production,
		item: Some(ItemId(item.to_owned())),
		size: Size { w: 1, h: 1 },
		ports: Vec::new(),
		power_draw,
		power_supply: 0,
		power_reach: 0,
		outside_only: false,
		logistics: None,
		depot: None,
		storage: None,
		rebuilding: None,
		extraction: None,
		environment: None,
		activation: None,
		passthrough: None,
		cache_slots: None,
		formation_slots: None,
		sim_only: false,
	};
	let mut catalog = Catalog::default();
	for def in [
		building("s_1", "item_s_1", 5),
		building("s_nop_1", "item_s_nop_1", 0),
	] {
		catalog.buildings.insert(def.id.clone(), def);
	}
	let renames = Aliases {
		buildings: table(&[("s_1", "sprinkler"), ("s_nop_1", "sprinkler")]),
		..Aliases::default()
	};
	let renamed = rename(catalog, &renames).catalog;
	let ids: Vec<&str> = renamed.buildings.keys().map(|id| id.0.as_str()).collect();
	assert_eq!(ids, ["sprinkler"]);
	assert_eq!(
		renamed.buildings.values().next().map(|def| def.power_draw),
		Some(5)
	);
}

#[test]
fn items_sharing_a_game_icon_share_the_first_new_id_and_the_keys_keep_the_game_ids() {
	let with_icon = |id: &str, icon: &str| {
		let (key, mut def) = item(id, id);
		def.icon = Some(icon.to_owned());
		(key, def)
	};
	let catalog = Catalog {
		items: [
			with_icon("item_b_1", "icon_x"),
			with_icon("item_a_1", "icon_x"),
			with_icon("item_c_1", "icon_y"),
		]
		.into(),
		..Catalog::default()
	};
	let renames = Aliases {
		items: table(&[
			("item_b_1", "bravo"),
			("item_a_1", "charlie"),
			("item_c_1", "alpha"),
		]),
		..Aliases::default()
	};
	let renamed = rename(catalog, &renames);
	let icons: Vec<(&str, Option<&str>)> = renamed
		.catalog
		.items
		.iter()
		.map(|(id, def)| (id.0.as_str(), def.icon.as_deref()))
		.collect();
	assert_eq!(
		icons,
		[
			("alpha", Some("alpha")),
			("bravo", Some("bravo")),
			("charlie", Some("bravo"))
		]
	);
	assert_eq!(
		renamed.sprite_keys.icons,
		table(&[("alpha", "icon_y"), ("bravo", "icon_x")])
	);
}
