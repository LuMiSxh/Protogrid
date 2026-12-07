// SPDX-License-Identifier: MPL-2.0
//! Regenerates `data/catalog.json` from the pinned AKEData tables, or the game icons with `sprites`.
//!
//! Run `cargo run -p protogrid-datagen` from anywhere in the workspace. It reads `data/akedata.lock.json`,
//! fetches any table missing from `.cache/akedata/` (network only then), checks every table against
//! the locked SHA-256 and rewrites `data/catalog.json`, `data/id-aliases.json` (every id an earlier run or the game used, to the
//! current one) and `data/sprite-keys.json` (the game ids the sprites are fetched by; never compiled in). To move to another game version, put its full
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
mod sprite_keys;
mod sprite_plan;
mod sprites;
mod table;

use std::fs;
use std::io;
use std::path::Path;

use anyhow::{Context, Result};
use protogrid_core::catalog::Aliases;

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

	let catalog = convert::convert(&lock.version, &texts)?;
	let renames = ids::aliases(&catalog)?;
	let ids::Renamed {
		mut catalog,
		sprite_keys,
	} = ids::rename(catalog, &renames);
	let mut icons = sprites::Cache::at(&root);
	let filled = colour::fill(&mut catalog, &sprite_keys, &mut icons)?;
	let aliases_path = root.join("data/id-aliases.json");
	let aliases = ids::accumulate(read_aliases(&aliases_path)?, &renames)?;
	write_json(&catalog_path, &catalog)?;
	write_json(&aliases_path, &aliases)?;
	write_json(&root.join("data/sprite-keys.json"), &sprite_keys)?;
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

fn read_aliases(path: &Path) -> Result<Aliases> {
	match fs::read_to_string(path) {
		Ok(text) => serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display())),
		Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Aliases::default()),
		Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
	}
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
	let json = serde_json::to_string_pretty(value)? + "\n";
	fs::write(path, json).with_context(|| format!("writing {}", path.display()))
}
