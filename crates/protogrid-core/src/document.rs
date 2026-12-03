// SPDX-License-Identifier: MPL-2.0
//! The saved document and its format version.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Blueprint;

/// Bump when the saved shape changes incompatibly.
pub const FORMAT_VERSION: u32 = 1;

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
		if version != FORMAT_VERSION {
			return Err(Error::UnsupportedVersion {
				found: version,
				supported: FORMAT_VERSION,
			});
		}
		Ok(serde_json::from_str(json)?)
	}
}
