// SPDX-License-Identifier: MPL-2.0
//! `list_catalog` and `search_catalog`: the facilities, items and recipes an op can name.

use protogrid_core::Session;
use protogrid_core::catalog::{BuildingDef, Catalog, ItemDef, ItemId, RecipeDef};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct QueryArgs {
	pub(super) query: String,
}

/// One entry per facility, the way the palette lists it. A facility with several variants (the
/// refining unit with and without pipe ports) lists them all under `variants`, smallest first, and
/// matches when any variant does.
pub(super) fn catalog_json(session: &Session, keep: impl Fn((&str, &str)) -> bool) -> Value {
	let catalog = session.catalog();
	let buildings: Vec<Value> = catalog
		.facilities()
		.filter_map(|def| {
			let variants = catalog.variants(&def.id);
			variants
				.iter()
				.any(|variant| keep((&variant.id.0, &variant.name)))
				.then(|| facility_json(def, &variants))
		})
		.collect();
	json!({ "version": catalog.version, "buildings": buildings })
}

/// Facilities, items and recipes whose id or name contains the already-lowercased `query`.
pub(super) fn search_json(session: &Session, query: &str) -> Value {
	let catalog = session.catalog();
	let mut found = catalog_json(session, |(id, name)| contains(query, id, name));
	let items: Vec<&ItemDef> = catalog
		.items
		.values()
		.filter(|item| contains(query, &item.id.0, &item.name))
		.collect();
	let recipes: Vec<Value> = catalog
		.recipes
		.values()
		.filter(|recipe| recipe_matches(catalog, recipe, query))
		.map(recipe_json)
		.collect();
	found["items"] = json!(items);
	found["recipes"] = json!(recipes);
	found
}

/// A recipe as the catalog serializes it, plus the one fact an agent reads wrong from the raw
/// shape: a chance byproduct replaces the outputs for that craft instead of adding to them.
fn recipe_json(recipe: &RecipeDef) -> Value {
	let mut entry = json!(recipe);
	if let Some(byproduct) = entry.get_mut("byproduct") {
		byproduct["replaces_outputs"] = json!(true);
	}
	entry
}

fn recipe_matches(catalog: &Catalog, recipe: &RecipeDef, query: &str) -> bool {
	if contains(query, &recipe.id.0, &recipe.building.0) {
		return true;
	}
	let item_matches = |item: &ItemId| {
		catalog
			.item(item)
			.is_some_and(|def| contains(query, &def.id.0, &def.name))
	};
	recipe
		.inputs
		.iter()
		.chain(&recipe.outputs)
		.any(|stack| item_matches(&stack.item))
		|| recipe
			.byproduct
			.as_ref()
			.is_some_and(|extra| item_matches(&extra.item))
		|| recipe.required_environment.as_ref().is_some_and(item_matches)
}

fn contains(query: &str, id: &str, name: &str) -> bool {
	id.to_lowercase().contains(query) || name.to_lowercase().contains(query)
}

fn facility_json(def: &BuildingDef, variants: &[&BuildingDef]) -> Value {
	let mut entry = json!(def);
	if variants.len() > 1 {
		entry["variants"] = json!(variants);
	}
	entry
}
