// SPDX-License-Identifier: MPL-2.0
//! The saved document and its format version.

use serde::{Deserialize, Serialize};

use crate::catalog::Aliases;
use crate::error::{Error, Result};
use crate::model::Blueprint;

/// Bump when the saved shape changes incompatibly. Version 2 renamed every catalog id to the slug of
/// its display name; version 1 documents are still read and renamed on opening.
pub const FORMAT_VERSION: u32 = 2;

/// The oldest format that is still read.
pub(crate) const OLDEST_FORMAT: u32 = 1;

/// The save file: a blueprint tagged with the format and catalog versions it was made with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
	pub version: u32,
	pub catalog_version: String,
	pub blueprint: Blueprint,
}

#[derive(Deserialize)]
struct Header {
	version: u32,
}

impl Document {
	pub(crate) fn new(catalog_version: String, blueprint: Blueprint) -> Self {
		Self {
			version: FORMAT_VERSION,
			catalog_version,
			blueprint,
		}
	}

	pub fn to_json(&self) -> Result<String> {
		Ok(serde_json::to_string_pretty(self)?)
	}

	/// Parses a document, checking the format version before reading the rest.
	pub fn from_json(json: &str) -> Result<Self> {
		let Header { version } = serde_json::from_str(json)?;
		if !(OLDEST_FORMAT..=FORMAT_VERSION).contains(&version) {
			return Err(Error::UnsupportedVersion {
				found: version,
				supported: FORMAT_VERSION,
			});
		}
		Ok(serde_json::from_str(json)?)
	}

	/// Renames every id through the bundled alias table and tags the document with the current format.
	/// The table also holds ids a later game update renamed, so it applies at every version. Every way
	/// into a session passes through here, so saves and share codes migrate alike.
	pub(crate) fn upgrade(&mut self) -> Result<()> {
		self.blueprint.migrate(&Aliases::bundled()?);
		self.version = FORMAT_VERSION;
		Ok(())
	}
}
