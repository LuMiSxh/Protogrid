// SPDX-License-Identifier: MPL-2.0
//! Regenerates `data/catalog.json` from the pinned AKEData tables, or the game icons with `sprites`.
//!
//! Run `cargo run -p protogrid-datagen` from anywhere in the workspace. It reads `data/akedata.lock.json`,
//! fetches any table missing from `.cache/akedata/` (network only then), checks every table against
//! the locked SHA-256 and rewrites `data/catalog.json` and the old-to-slug `data/id-aliases.json`. To move to another game version, put its full
//! id in the lock, empty `tables`, and rerun.
//!
//! `cargo run -p protogrid-datagen -- sprites` rewrites `assets/sprites` for the committed catalog. It is
//! its own command because it needs a catalog first and fetches from another source with its own pin.

mod colour;
mod compose;
mod conduit_tile;
mod convert;
mod ids;
mod palette;
mod raw;
mod source;
mod sprite_plan;
mod sprites;
mod table;

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

fn main() -> Result<()> {
	let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
	let lock_path = root.join("data/akedata.lock.json");
	let catalog_path = root.join("data/catalog.json");

	if std::env::args().nth(1).as_deref() == Some("sprites") {
		return sprites::run(&root);
	}

	let mut lock = source::Lock::read(&lock_path)?;
	let texts = source::load_tables(&mut lock, &root.join(".cache/akedata"))?;
	lock.write(&lock_path)?;

	let mut catalog = convert::convert(&lock.version, &texts)?;
	let mut icons = sprites::Cache::at(&root);
	let filled = colour::fill(&mut catalog, &mut icons)?;
	let aliases = ids::aliases(&catalog)?;
	write_json(&catalog_path, &catalog)?;
	write_json(&root.join("data/id-aliases.json"), &aliases)?;
	println!(
		"{}: {} buildings, {} items, {} recipes, {} coloured ({} icons, {} downloads)",
		catalog.version,
		catalog.buildings.len(),
		catalog.items.len(),
		catalog.recipes.len(),
		filled.coloured,
		filled.icons + filled.missing,
		icons.downloads(),
	);
	Ok(())
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
	let json = serde_json::to_string_pretty(value)? + "\n";
	fs::write(path, json).with_context(|| format!("writing {}", path.display()))
}
