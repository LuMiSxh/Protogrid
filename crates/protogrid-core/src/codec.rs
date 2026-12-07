// SPDX-License-Identifier: MPL-2.0
//! Protogrid share codes: `protogrid.` followed by base64url (no padding) of raw DEFLATE of a JSON
//! payload with the whole saved [`Document`] and the versions that wrote it.
//!
//! A code carries everything a `.json` save carries: every sheet, every facility including the
//! Protogrid-only Spawner, belt and pipe runs, underground lanes, comments, control-port settings,
//! source rates and primed starts. Only Protogrid reads it; the format version and the Protogrid
//! release in the payload let an older build refuse a newer code instead of misreading it.

use std::io::{self, Read, Write};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use serde::{Deserialize, Serialize};

use crate::document::{Document, FORMAT_VERSION, OLDEST_FORMAT};

const PREFIX: &str = "protogrid.";
/// A code gameheads wrote, which Protogrid no longer reads.
const GAMEHEADS_PREFIX: &str = "efp5.";
/// The share payload shape; bump when an older Protogrid could no longer read a new code. Version 2
/// carries display-name ids; version 1 codes are still read.
pub const SHARE_VERSION: u32 = 2;

/// The oldest share payload that is still read.
const OLDEST_SHARE: u32 = 1;
/// The Protogrid release that writes and reads this build's codes.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Why a share code could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
	#[error("share code does not start with \"protogrid.\"")]
	Prefix,
	#[error("this is a gameheads efp5 code; Protogrid share codes start with \"protogrid.\"")]
	Gameheads,
	#[error("share code is not base64url: {0}")]
	Base64(#[from] base64::DecodeError),
	#[error("share code does not inflate: {0}")]
	Deflate(#[from] io::Error),
	#[error("share code JSON is invalid: {0}")]
	Json(#[from] serde_json::Error),
	#[error(
		"share code format {found} cannot be read by Protogrid {current}; it was made by Protogrid {app}"
	)]
	UnsupportedFormat {
		found: u32,
		current: &'static str,
		app: String,
	},
	#[error("share code holds document format {found}, but Protogrid {current} reads {supported}")]
	UnsupportedDocument {
		found: u32,
		current: &'static str,
		supported: u32,
	},
}

#[derive(Serialize)]
struct ShareOut<'a> {
	format: u32,
	app: &'a str,
	document: &'a Document,
}

#[derive(Deserialize)]
struct ShareIn {
	document: Document,
}

#[derive(Deserialize)]
struct Header {
	format: u32,
	#[serde(default)]
	app: Option<String>,
}

/// Encodes the whole saved `document` as a share code.
pub fn encode(document: &Document) -> Result<String, CodecError> {
	let share = ShareOut {
		format: SHARE_VERSION,
		app: APP_VERSION,
		document,
	};
	let json = serde_json::to_vec(&share)?;
	Ok(format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(deflate(&json)?)))
}

/// Reads a share code as the document it carries. Its catalog version is checked when the document is
/// opened, against the catalog this Protogrid ships.
pub fn decode(code: &str) -> Result<Document, CodecError> {
	let code: String = code
		.chars()
		.filter(|character| !character.is_whitespace())
		.collect();
	let body = match code.strip_prefix(PREFIX) {
		Some(body) => body,
		None if code.starts_with(GAMEHEADS_PREFIX) => return Err(CodecError::Gameheads),
		None => return Err(CodecError::Prefix),
	};
	let json = inflate(&URL_SAFE_NO_PAD.decode(body)?)?;
	let header: Header = serde_json::from_slice(&json)?;
	if !(OLDEST_SHARE..=SHARE_VERSION).contains(&header.format) {
		return Err(CodecError::UnsupportedFormat {
			found: header.format,
			current: APP_VERSION,
			app: header.app.unwrap_or_else(|| "an unknown Protogrid".to_owned()),
		});
	}
	let share: ShareIn = serde_json::from_slice(&json)?;
	if !(OLDEST_FORMAT..=FORMAT_VERSION).contains(&share.document.version) {
		return Err(CodecError::UnsupportedDocument {
			found: share.document.version,
			current: APP_VERSION,
			supported: FORMAT_VERSION,
		});
	}
	Ok(share.document)
}

fn deflate(bytes: &[u8]) -> io::Result<Vec<u8>> {
	let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
	encoder.write_all(bytes)?;
	encoder.finish()
}

fn inflate(bytes: &[u8]) -> io::Result<Vec<u8>> {
	let mut out = Vec::new();
	DeflateDecoder::new(bytes).read_to_end(&mut out)?;
	Ok(out)
}
