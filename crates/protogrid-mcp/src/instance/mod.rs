// SPDX-License-Identifier: MPL-2.0
//! Discovery file that tells a stdio shim or a client where the running app serves MCP.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Written next to the user's data with mode 0600, so only the same user can read the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceFile {
	pub url: String,
	pub token: String,
	pub version: String,
}

impl InstanceFile {
	/// `<data_dir>/protogrid/instance.json`.
	pub fn default_path() -> Result<PathBuf> {
		Ok(dirs::data_dir()
			.ok_or(Error::NoDataDir)?
			.join("protogrid")
			.join("instance.json"))
	}

	/// Writes the file atomically (temp file + rename) with mode 0600.
	pub fn write_at(&self, path: &Path) -> Result<()> {
		let dir = path.parent().unwrap_or_else(|| Path::new("."));
		std::fs::create_dir_all(dir)?;
		let tmp = dir.join(format!(".instance.{}.tmp", std::process::id()));
		let mut file = private_file(&tmp)?;
		file.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
		file.sync_all()?;
		drop(file);
		std::fs::rename(&tmp, path).inspect_err(|_| {
			// The rename error is the one to report; a leftover temp file is overwritten next time.
			let _ = std::fs::remove_file(&tmp);
		})?;
		Ok(())
	}

	pub fn read_at(path: &Path) -> Result<Self> {
		Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
	}

	/// Removes the file at `path` if it still describes this instance.
	pub fn remove_at(&self, path: &Path) {
		if Self::read_at(path).is_ok_and(|on_disk| on_disk == *self) {
			match std::fs::remove_file(path) {
				Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
					eprintln!("protogrid-mcp: could not remove {}: {err}", path.display());
				}
				// Already gone is the goal.
				_ => {}
			}
		}
	}
}

#[cfg(unix)]
fn private_file(path: &Path) -> Result<std::fs::File> {
	use std::os::unix::fs::OpenOptionsExt;
	Ok(std::fs::OpenOptions::new()
		.write(true)
		.create(true)
		.truncate(true)
		.mode(0o600)
		.open(path)?)
}

#[cfg(not(unix))]
fn private_file(path: &Path) -> Result<std::fs::File> {
	Ok(std::fs::File::create(path)?)
}

#[cfg(test)]
mod tests;
