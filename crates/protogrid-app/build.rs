// SPDX-License-Identifier: MPL-2.0
//! Indexes the composed building images, `assets/sprites/composed/<id>.webp`, the upright glyphs,
//! `assets/sprites/glyphs/<id>.webp`, and the facility icons,
//! `assets/sprites/buildings/<id>.webp` and the item icons, `assets/sprites/items/<key>.webp`, as tables
//! of `include_bytes!`, so the app reads no file at
//! run time.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
	let assets =
		PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("set by cargo")).join("../../assets/sprites");
	let mut tables = table(&assets.join("composed"), "COMPOSED", ".webp");
	tables.push_str(&table(&assets.join("glyphs"), "GLYPHS", ".webp"));
	tables.push_str(&table(&assets.join("buildings"), "ICONS", ".webp"));
	tables.push_str(&table(&assets.join("items"), "ITEMS", ".webp"));
	tables.push_str(&table(&assets.join("icons"), "STATUS", ".webp"));
	let out = PathBuf::from(env::var("OUT_DIR").expect("set by cargo")).join("composed.rs");
	fs::write(out, tables).expect("writable out dir");
}

/// `pub(crate) static <name>`: the files of `dir` ending in `ext`, as (stem, bytes) sorted by name.
fn table(dir: &Path, name: &str, ext: &str) -> String {
	let dir = dir
		.canonicalize()
		.expect("sprite folder exists; run `just sprites`");
	println!("cargo::rerun-if-changed={}", dir.display());
	let mut files: Vec<String> = fs::read_dir(&dir)
		.expect("readable sprite folder")
		.map(|entry| {
			entry
				.expect("readable entry")
				.file_name()
				.to_string_lossy()
				.into_owned()
		})
		.filter(|file| file.ends_with(ext))
		.collect();
	files.sort();
	let mut table = format!("pub(crate) static {name}: &[(&str, &[u8])] = &[\n");
	for file in &files {
		let path = dir.join(file);
		println!("cargo::rerun-if-changed={}", path.display());
		let stem = file.trim_end_matches(ext);
		writeln!(
			table,
			"\t({stem:?}, include_bytes!({:?})),",
			path.display().to_string()
		)
		.expect("writing to a string");
	}
	table.push_str("];\n");
	table
}
