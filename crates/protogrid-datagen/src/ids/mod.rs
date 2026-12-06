// SPDX-License-Identifier: MPL-2.0
//! Slug ids: every catalog id is the snake_case slug of its English name.
//!
//! The game's own ids stay as the keys of the generated old-to-new alias table, which is how saves and
//! share codes written with game ids are imported. A slug that two entries share is an error, never
//! suffixed automatically: the clash is settled by an entry in [`OVERRIDES`].

use std::collections::{BTreeMap, BTreeSet};

use protogrid_core::catalog::{BuildingDef, Catalog, ItemDef, ItemId, RecipeDef};
use serde::Serialize;

#[cfg(test)]
mod tests;

#[derive(Debug, thiserror::Error)]
pub enum IdError {
	#[error("{kind}: {} all slug to `{slug}`; settle it in ids::OVERRIDES", .olds.join(", "))]
	Duplicate {
		kind: &'static str,
		slug: String,
		olds: Vec<String>,
	},
	#[error("{kind}: override for `{old}` matches nothing in the catalog")]
	StaleOverride { kind: &'static str, old: String },
}

/// Old game id to slug id, per kind. Sorted, so the file it is written to diffs cleanly.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Aliases {
	pub buildings: BTreeMap<String, String>,
	pub items: BTreeMap<String, String>,
	pub recipes: BTreeMap<String, String>,
}

/// `(kind, old id, new id)` for slugs that clash. The two Inergen recipes of the purification unit
/// read the same inputs and output; the second needs one fewer Filter Core and a stable Inergen
/// environment. `furnance_nop_1` is the Refining Unit without its two pipe ports.
const OVERRIDES: [(&str, &str, &str); 5] = [
	("buildings", "furnance_nop_1", "refining_unit_solid"),
	(
		"recipes",
		"liquid_purifier_gas_copper_enr_1",
		"hetonite_gas_from_cuprium_gas_and_separator_core_plain",
	),
	(
		"recipes",
		"liquid_purifier_gas_copper_enr_2",
		"hetonite_gas_from_cuprium_gas_and_separator_core_inergen",
	),
	(
		"recipes",
		"liquid_purifier_gas_xiranite_enr_1",
		"heavy_xiragen_from_xiragen_and_separator_core_plain",
	),
	(
		"recipes",
		"liquid_purifier_gas_xiranite_enr_2",
		"heavy_xiragen_from_xiragen_and_separator_core_inergen",
	),
];

/// Lowercase ASCII words joined by `_`. Roman numeral signs and `š` are spelled out, since dropping
/// them would make `Aero-Salvager Ⅰ` and `Ⅱ` one slug; any other non-ASCII character is a separator.
pub fn slug(name: &str) -> String {
	let spelled: String = name
		.chars()
		.map(|c| match c {
			'Ⅰ' => " i ".to_owned(),
			'Ⅱ' => " ii ".to_owned(),
			'Ⅲ' => " iii ".to_owned(),
			'Ⅳ' => " iv ".to_owned(),
			'Ⅴ' => " v ".to_owned(),
			'š' => "s".to_owned(),
			c => c.to_ascii_lowercase().to_string(),
		})
		.collect();
	spelled
		.split(|c: char| !c.is_ascii_alphanumeric())
		.filter(|word| !word.is_empty())
		.collect::<Vec<_>>()
		.join("_")
}

/// The alias table of `catalog`; fails on any two entries of a kind that end up with one id.
/// A power-only copy (see [`power_only_copies`]) maps to its base's id.
pub fn aliases(catalog: &Catalog) -> Result<Aliases, IdError> {
	let hosting: BTreeSet<&str> = catalog
		.recipes
		.values()
		.map(|recipe| recipe.building.0.as_str())
		.collect();
	let building_copies: BTreeMap<String, String> = power_only_copies(
		catalog.buildings.iter().map(|(id, def)| (id.0.as_str(), def)),
		|copy, base| {
			BuildingDef {
				id: base.id.clone(),
				item: base.item.clone(),
				power_draw: base.power_draw,
				..copy.clone()
			} == *base
		},
	)
	.into_iter()
	.filter(|(copy, _)| !hosting.contains(copy.as_str()))
	.collect();
	let item_copies = power_only_copies(
		catalog.items.iter().map(|(id, def)| (id.0.as_str(), def)),
		|copy, base| {
			ItemDef {
				id: base.id.clone(),
				..copy.clone()
			} == *base
		},
	);
	let buildings = claim(
		"buildings",
		catalog
			.buildings
			.iter()
			.map(|(id, def)| (id.0.clone(), slug(&def.name))),
		&building_copies,
	)?;
	let items = claim(
		"items",
		catalog
			.items
			.iter()
			.map(|(id, def)| (id.0.clone(), slug(&def.name))),
		&item_copies,
	)?;
	let recipes = recipe_slugs(catalog, &buildings, &items);
	let recipes = claim("recipes", recipes.into_iter(), &BTreeMap::new())?;
	for (kind, old, _) in OVERRIDES {
		let known = match kind {
			"buildings" => &buildings,
			"items" => &items,
			_ => &recipes,
		};
		if !known.contains_key(old) {
			return Err(IdError::StaleOverride {
				kind,
				old: old.to_owned(),
			});
		}
	}
	Ok(Aliases {
		buildings,
		items,
		recipes,
	})
}

/// The game's `_nop_` copies (`squirter_nop_1` of `squirter_1`) that `same` finds identical to their
/// base, ignoring what it leaves out; copy id to base id. A copy that differs elsewhere, such as
/// the Refining Unit without its pipe ports, is a real variant and is not listed.
fn power_only_copies<'a, D: 'a>(
	defs: impl Iterator<Item = (&'a str, &'a D)>,
	same: impl Fn(&D, &D) -> bool,
) -> BTreeMap<String, String> {
	let defs: BTreeMap<&str, &D> = defs.collect();
	defs.iter()
		.filter(|(id, _)| id.contains("_nop_"))
		.filter_map(|(id, copy)| {
			let base = id.replacen("_nop", "", 1);
			let base_def = defs.get(base.as_str())?;
			same(copy, base_def).then(|| ((*id).to_owned(), base))
		})
		.collect()
}

/// Applies the overrides and checks that no slug is taken twice. An id in `copies` takes no slug
/// of its own and maps to its base's.
fn claim(
	kind: &'static str,
	slugs: impl Iterator<Item = (String, String)>,
	copies: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, IdError> {
	let mut by_slug: BTreeMap<String, Vec<String>> = BTreeMap::new();
	let mut renames = BTreeMap::new();
	for (old, slug) in slugs.filter(|(old, _)| !copies.contains_key(old)) {
		let new = overridden(kind, &old).map_or(slug, str::to_owned);
		by_slug.entry(new.clone()).or_default().push(old.clone());
		renames.insert(old, new);
	}
	match by_slug.into_iter().find(|(_, olds)| olds.len() > 1) {
		Some((slug, olds)) => Err(IdError::Duplicate { kind, slug, olds }),
		None => {
			for (copy, base) in copies {
				let new = renames.get(base).cloned().unwrap_or_default();
				renames.insert(copy.clone(), new);
			}
			Ok(renames)
		}
	}
}

fn overridden(kind: &str, old: &str) -> Option<&'static str> {
	OVERRIDES
		.iter()
		.find(|(k, o, _)| *k == kind && *o == old)
		.map(|(_, _, new)| *new)
}

/// A recipe is named for its first output; the recipes that share it add what they are made from
/// (`copper_plate_from_copper_ore`), then the building that runs them. Each step only applies to
/// the recipes still clashing, so a unique output stays short. Whatever still clashes is in
/// [`OVERRIDES`].
fn recipe_slugs(
	catalog: &Catalog,
	buildings: &BTreeMap<String, String>,
	items: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
	let item = |id: &ItemId| items.get(&id.0).cloned().unwrap_or_else(|| id.0.clone());
	let output = |recipe: &RecipeDef| {
		recipe
			.outputs
			.first()
			.map(|stack| item(&stack.item))
			.unwrap_or_default()
	};
	let from = |recipe: &RecipeDef| {
		let inputs: Vec<String> = recipe.inputs.iter().map(|stack| item(&stack.item)).collect();
		format!("{}_from_{}", output(recipe), inputs.join("_and_"))
	};
	let machine = |recipe: &RecipeDef| {
		let building = buildings.get(&recipe.building.0).unwrap_or(&recipe.building.0);
		format!("{}_in_{building}", from(recipe))
	};
	let recipes: Vec<&RecipeDef> = catalog.recipes.values().collect();
	let mut named = Vec::with_capacity(recipes.len());
	name_distinct(recipes, &[&output, &from, &machine], &mut named);
	named
}

/// Names each recipe by the first key that tells it apart from the others sharing the previous
/// one; recipes no key separates keep the last name, which [`claim`] then reports.
fn name_distinct(
	recipes: Vec<&RecipeDef>,
	keys: &[&dyn Fn(&RecipeDef) -> String],
	named: &mut Vec<(String, String)>,
) {
	let Some((key, finer)) = keys.split_first() else {
		return;
	};
	let mut groups: BTreeMap<String, Vec<&RecipeDef>> = BTreeMap::new();
	for recipe in recipes {
		groups.entry(key(recipe)).or_default().push(recipe);
	}
	for (name, group) in groups {
		if group.len() == 1 || finer.is_empty() {
			named.extend(
				group
					.into_iter()
					.map(|recipe| (recipe.id.0.clone(), name.clone())),
			);
		} else {
			name_distinct(group, finer, named);
		}
	}
}
