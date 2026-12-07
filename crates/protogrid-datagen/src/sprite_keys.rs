// SPDX-License-Identifier: MPL-2.0
//! Which of the game's files each protogrid sprite comes from. The catalog names sprites by protogrid
//! id; this table, written beside it as `data/sprite-keys.json` and read only by `sprites`, keeps the
//! game's own ids so they stay out of the catalog and the app.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use protogrid_core::catalog::BuildingId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpriteKeys {
	/// Building id to the game's id for it, which names its art files.
	pub buildings: BTreeMap<String, String>,
	/// Item icon name (an `ItemDef::icon`, the sprite's file stem) to the game's icon key.
	pub icons: BTreeMap<String, String>,
}

impl SpriteKeys {
	pub fn read(path: &Path) -> Result<Self> {
		let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
		serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
	}

	pub fn building(&self, id: &BuildingId) -> Option<&str> {
		self.buildings.get(&id.0).map(String::as_str)
	}

	pub fn icon(&self, name: &str) -> Option<&str> {
		self.icons.get(name).map(String::as_str)
	}
}
