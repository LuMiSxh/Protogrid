// SPDX-License-Identifier: MPL-2.0
//! The ids older saves and share codes used, and the ids that replaced them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{BuildingId, ItemId, RecipeId};

/// Every id this catalog or an earlier one had that is no longer live, mapped straight to the live id
/// that took its place. `cargo run -p protogrid-datagen` writes it and keeps the entries of earlier
/// runs, so a save of any past version still finds its facilities.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aliases {
	pub buildings: BTreeMap<String, String>,
	pub items: BTreeMap<String, String>,
	pub recipes: BTreeMap<String, String>,
}

/// The table generated with the catalog, embedded at build time.
const BUNDLED_JSON: &str = include_str!("../../../../data/id-aliases.json");

impl Aliases {
	/// The table shipped with protogrid.
	pub fn bundled() -> serde_json::Result<Self> {
		serde_json::from_str(BUNDLED_JSON)
	}

	/// Replaces `id` with its current id when the table has one for it.
	pub fn rename_building(&self, id: &mut BuildingId) {
		rename(&self.buildings, &mut id.0);
	}

	pub fn rename_item(&self, id: &mut ItemId) {
		rename(&self.items, &mut id.0);
	}

	pub fn rename_recipe(&self, id: &mut RecipeId) {
		rename(&self.recipes, &mut id.0);
	}
}

fn rename(table: &BTreeMap<String, String>, id: &mut String) {
	if let Some(current) = table.get(id) {
		id.clone_from(current);
	}
}
