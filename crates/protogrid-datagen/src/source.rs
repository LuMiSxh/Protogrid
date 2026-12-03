// SPDX-License-Identifier: MPL-2.0
//! Pinned AKEData tables: download once into a gitignored cache, verify against the committed lock.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::convert::TableTexts;
use crate::table::Table;

const MANIFEST_URL: &str = "https://data.akedata.wiki/manifest.json";
const SITE: &str = "https://data.akedata.wiki/";
/// The i18n table alone is about 15 MB.
const MAX_DOWNLOAD_BYTES: u64 = 64 << 20;

/// Committed record of the pinned version and the SHA-256 of each table fetched for it.
#[derive(Debug, Serialize, Deserialize)]
pub struct Lock {
	/// Full AKEData version id, e.g. `1.7.2@12286495-6`. Never `latest`.
	pub version: String,
	pub tables: BTreeMap<String, String>,
}

impl Lock {
	pub fn read(path: &Path) -> Result<Self> {
		let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
		serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
	}

	pub fn write(&self, path: &Path) -> Result<()> {
		let text = serde_json::to_string_pretty(self)?;
		fs::write(path, text + "\n").with_context(|| format!("writing {}", path.display()))
	}
}

/// Returns every table's text for the locked version, downloading what the cache lacks and
/// recording new hashes in `lock`. A cached or downloaded table whose hash differs from the lock is
/// an error, never silently accepted.
pub fn load_tables(lock: &mut Lock, cache_root: &Path) -> Result<TableTexts> {
	if lock.version == "latest" {
		bail!("pin a full version id, not `latest`");
	}
	let dir = cache_root.join(&lock.version).join("TableCfg");
	fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

	let missing: Vec<Table> = Table::ALL
		.into_iter()
		.filter(|table| !file_of(&dir, *table).exists())
		.collect();
	if !missing.is_empty() {
		let table_cfg = table_cfg_path(&lock.version)?;
		for table in missing {
			let bytes = download(&table_cfg, table)?;
			let path = file_of(&dir, table);
			fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
		}
	}

	let mut texts = TableTexts::new();
	for table in Table::ALL {
		let path = file_of(&dir, table);
		let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
		let hash = sha256_hex(&bytes);
		match lock.tables.get(table.name()) {
			Some(locked) if *locked != hash => {
				bail!(
					"{} hash {hash} differs from locked {locked}; delete {} to refetch",
					table.name(),
					path.display()
				)
			}
			Some(_) => {}
			None => {
				lock.tables.insert(table.name().to_owned(), hash);
			}
		}
		let text = String::from_utf8(bytes).with_context(|| format!("{} is not UTF-8", table.name()))?;
		texts.insert(table, text);
	}
	Ok(texts)
}

fn file_of(dir: &Path, table: Table) -> PathBuf {
	dir.join(format!("{}.json", table.name()))
}

fn sha256_hex(bytes: &[u8]) -> String {
	Sha256::digest(bytes)
		.iter()
		.map(|byte| format!("{byte:02x}"))
		.collect()
}

#[derive(Deserialize)]
struct Manifest {
	versions: Vec<ManifestVersion>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestVersion {
	id: String,
	table_cfg_path: String,
}

/// Looks the pinned version up in the live manifest to find where its tables are served.
fn table_cfg_path(version: &str) -> Result<String> {
	let body = fetch(MANIFEST_URL)?;
	let manifest: Manifest = serde_json::from_slice(&body).context("parsing AKEData manifest")?;
	manifest
		.versions
		.into_iter()
		.find(|candidate| candidate.id == version)
		.map(|candidate| candidate.table_cfg_path)
		.with_context(|| format!("version {version} is not in the AKEData manifest"))
}

fn download(table_cfg: &str, table: Table) -> Result<Vec<u8>> {
	fetch(&format!(
		"{SITE}{}/{}.json",
		table_cfg.trim_end_matches('/'),
		table.name()
	))
}

fn fetch(url: &str) -> Result<Vec<u8>> {
	let response = ureq::get(url).call().with_context(|| format!("GET {url}"))?;
	response
		.into_body()
		.with_config()
		.limit(MAX_DOWNLOAD_BYTES)
		.read_to_vec()
		.with_context(|| format!("reading {url}"))
}
