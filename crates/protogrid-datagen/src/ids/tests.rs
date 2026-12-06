// SPDX-License-Identifier: MPL-2.0

use super::*;
use protogrid_core::catalog::{ItemDef, ItemKind, Rarity};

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
