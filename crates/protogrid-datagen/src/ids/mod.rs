// SPDX-License-Identifier: MPL-2.0
//! Slug ids: every catalog id is the snake_case slug of its English name.
//!
//! The game's own ids stay as keys of the generated alias table, which is how saves and share codes
//! written with game ids are imported. A slug that two entries share is an error, never suffixed
//! automatically: the clash is settled by an entry in [`OVERRIDES`]. The table accumulates across runs
//! (see [`accumulate`]), because a game update can rename a slug that an earlier run published.

use std::collections::{BTreeMap, BTreeSet};

use protogrid_core::catalog::{Aliases, BuildingDef, BuildingId, Catalog, ItemDef, ItemId, RecipeDef};

use crate::sprite_keys::SpriteKeys;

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
	#[error(
		"{kind}: `{id}` is a live id and also an alias of an earlier one; remove it from the alias table"
	)]
	LiveAlias { kind: &'static str, id: String },
	#[error("{kind}: the aliases of `{id}` lead in a circle")]
	AliasCycle { kind: &'static str, id: String },
}

/// Game buildings the catalog leaves out, with the game id of the building they are the same as.
/// The unpowered Protocol Stash is the powered one, which `convert` lists alone.
const RETIRED_BUILDINGS: [(&str, &str); 1] = [("storager_nop_1", "storager_1")];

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

/// The power-only copies of `catalog` (see [`power_only_copies`]) that take no id of their own: copy
/// id to base id. A copy that hosts a recipe is a real variant and is not listed.
struct Copies {
	buildings: BTreeMap<String, String>,
	items: BTreeMap<String, String>,
}

impl Copies {
	fn of(catalog: &Catalog) -> Self {
		let hosting: BTreeSet<&str> = catalog
			.recipes
			.values()
			.map(|recipe| recipe.building.0.as_str())
			.collect();
		let buildings = power_only_copies(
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
		let items = power_only_copies(
			catalog.items.iter().map(|(id, def)| (id.0.as_str(), def)),
			|copy, base| {
				ItemDef {
					id: base.id.clone(),
					..copy.clone()
				} == *base
			},
		);
		Self { buildings, items }
	}
}

/// What this run renames each game id to, per kind; fails on any two entries of a kind that end up
/// with one id. A power-only copy and a retired building map to their base's id. An entry whose id
/// does not change is included, so the result tells how to rename the catalog.
pub fn aliases(catalog: &Catalog) -> Result<Aliases, IdError> {
	let copies = Copies::of(catalog);
	let mut buildings = claim(
		"buildings",
		catalog
			.buildings
			.iter()
			.map(|(id, def)| (id.0.clone(), slug(&def.name))),
		&copies.buildings,
	)?;
	for (retired, base) in RETIRED_BUILDINGS {
		if let Some(new) = buildings.get(base).cloned() {
			buildings.insert(retired.to_owned(), new);
		}
	}
	let items = claim(
		"items",
		catalog
			.items
			.iter()
			.map(|(id, def)| (id.0.clone(), slug(&def.name))),
		&copies.items,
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

/// A catalog in protogrid ids, and the game ids its sprites are fetched by.
pub struct Renamed {
	pub catalog: Catalog,
	pub sprite_keys: SpriteKeys,
}

/// `catalog` with every id replaced as `renames` says, and the power-only copies left out. Items that
/// share a game icon share the first of their ids as `ItemDef::icon`.
pub fn rename(mut catalog: Catalog, renames: &Aliases) -> Renamed {
	let copies = Copies::of(&catalog);
	catalog
		.buildings
		.retain(|id, _| !copies.buildings.contains_key(&id.0));
	catalog.items.retain(|id, _| !copies.items.contains_key(&id.0));
	let mut sprite_keys = SpriteKeys::default();
	for id in catalog.buildings.keys() {
		let mut new = id.clone();
		renames.rename_building(&mut new);
		sprite_keys.buildings.insert(new.0, id.0.clone());
	}
	let mut icon_names: BTreeMap<String, String> = BTreeMap::new();
	for def in catalog.items.values() {
		let Some(key) = &def.icon else { continue };
		let mut new = def.id.clone();
		renames.rename_item(&mut new);
		let name = icon_names.entry(key.clone()).or_insert_with(|| new.0.clone());
		if new.0 < *name {
			*name = new.0;
		}
	}
	sprite_keys.icons = icon_names
		.iter()
		.map(|(key, name)| (name.clone(), key.clone()))
		.collect();
	let building = |id: &mut BuildingId| renames.rename_building(id);
	let item = |id: &mut ItemId| renames.rename_item(id);
	catalog.buildings = std::mem::take(&mut catalog.buildings)
		.into_values()
		.map(|mut def| {
			building(&mut def.id);
			def.item.iter_mut().for_each(item);
			if let Some(extraction) = &mut def.extraction {
				extraction.items.iter_mut().for_each(item);
			}
			if let Some(environment) = &mut def.environment {
				environment.gases.iter_mut().for_each(item);
			}
			if let Some(activation) = &mut def.activation {
				activation.items.iter_mut().for_each(item);
			}
			if let Some(source) = def.cache_slots.as_mut().and_then(|slots| slots.source.as_mut()) {
				building(source);
			}
			(def.id.clone(), def)
		})
		.collect();
	catalog.items = std::mem::take(&mut catalog.items)
		.into_values()
		.map(|mut def| {
			item(&mut def.id);
			def.icon = def.icon.and_then(|key| icon_names.get(&key).cloned());
			(def.id.clone(), def)
		})
		.collect();
	catalog.recipes = std::mem::take(&mut catalog.recipes)
		.into_values()
		.map(|mut def| {
			renames.rename_recipe(&mut def.id);
			building(&mut def.building);
			def.inputs
				.iter_mut()
				.chain(&mut def.outputs)
				.for_each(|stack| item(&mut stack.item));
			def.byproduct.iter_mut().for_each(|extra| item(&mut extra.item));
			def.required_environment.iter_mut().for_each(item);
			(def.id.clone(), def)
		})
		.collect();
	if let Some(formation) = &mut catalog.formation {
		for rule in formation.kinds.values_mut() {
			rule.converts = std::mem::take(&mut rule.converts)
				.into_iter()
				.map(|(mut from, mut to)| {
					item(&mut from);
					item(&mut to);
					(from, to)
				})
				.collect();
		}
	}
	Renamed { catalog, sprite_keys }
}

/// The table to publish: `earlier` (the committed file) updated with this run's `renames`. Every key
/// maps straight to a live id, so an id an earlier run made current and this run renamed becomes an
/// alias of its replacement, and the aliases that pointed at it follow. An alias that is itself a
/// live id is an error, since a save could not tell which it meant.
pub fn accumulate(earlier: Aliases, renames: &Aliases) -> Result<Aliases, IdError> {
	Ok(Aliases {
		buildings: accumulate_kind("buildings", earlier.buildings, &renames.buildings)?,
		items: accumulate_kind("items", earlier.items, &renames.items)?,
		recipes: accumulate_kind("recipes", earlier.recipes, &renames.recipes)?,
	})
}

fn accumulate_kind(
	kind: &'static str,
	earlier: BTreeMap<String, String>,
	renames: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, IdError> {
	let mut table = earlier.clone();
	for (game, new) in renames {
		match earlier.get(game) {
			Some(published) if published != new => {
				table.insert(published.clone(), new.clone());
			}
			_ => {}
		}
		table.insert(game.clone(), new.clone());
	}
	table.retain(|old, new| old != new);
	let live: BTreeSet<&String> = renames.values().collect();
	if let Some(id) = table.keys().find(|old| live.contains(old)) {
		return Err(IdError::LiveAlias { kind, id: id.clone() });
	}
	table
		.keys()
		.map(|old| Ok((old.clone(), current(kind, &table, old)?)))
		.collect()
}

/// The end of the chain of aliases that starts at `old`.
fn current(kind: &'static str, table: &BTreeMap<String, String>, old: &str) -> Result<String, IdError> {
	let mut at = old;
	for _ in 0..=table.len() {
		match table.get(at) {
			Some(next) => at = next,
			None => return Ok(at.to_owned()),
		}
	}
	Err(IdError::AliasCycle {
		kind,
		id: old.to_owned(),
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
