// SPDX-License-Identifier: MPL-2.0
//! Saving and opening the blueprint as JSON, the autosave that brings it back on launch, and what
//! the window shows about the file the blueprint lives in.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use protogrid_core::catalog::Catalog;
use protogrid_core::codec::CodecError;
use protogrid_core::{Document, Session, SheetId};

#[derive(Debug, thiserror::Error)]
pub enum Error {
	#[error("cannot read or write it: {0}")]
	Io(#[from] io::Error),
	#[error(transparent)]
	Core(#[from] protogrid_core::Error),
	#[error(transparent)]
	Code(#[from] CodecError),
	#[error("the blueprint has no sheet")]
	NoSheet,
}

/// Writes `document` to `path`, replacing what was there. The text goes to a sibling file first, so
/// a crash mid-write cannot leave a truncated save behind.
pub fn save(path: &Path, document: &Document) -> Result<(), Error> {
	let json = document.to_json()?;
	if let Some(dir) = path.parent() {
		fs::create_dir_all(dir)?;
	}
	let mut temp = path.as_os_str().to_owned();
	temp.push(".tmp");
	fs::write(&temp, json)?;
	fs::rename(&temp, path)?;
	Ok(())
}

/// Reads the document at `path` into a session on `catalog`, and the sheet to show: its first.
pub fn load(path: &Path, catalog: Arc<Catalog>) -> Result<(Session, SheetId), Error> {
	let json = fs::read_to_string(path)?;
	open(Document::from_json(&json)?, catalog)
}

/// Opens `document` as a session on `catalog`, and the sheet to show: its first.
pub fn open(document: Document, catalog: Arc<Catalog>) -> Result<(Session, SheetId), Error> {
	let session = Session::open(catalog, document)?;
	let sheet = session
		.blueprint()
		.sheets()
		.keys()
		.next()
		.copied()
		.ok_or(Error::NoSheet)?;
	Ok((session, sheet))
}

/// The autosave file in `config_dir`, next to the settings file.
pub fn autosave_path(config_dir: &Path) -> PathBuf {
	config_dir.join("autosave.json")
}

/// Writes the autosave at `path`. A failure is logged and otherwise ignored, so a write that fails
/// cannot stop editing.
pub fn autosave(path: &Path, document: &Document) {
	if let Err(error) = save(path, document) {
		eprintln!("protogrid: autosave not written: {error}");
	}
}

/// The autosaved session, or `None` when there is no autosave or it does not read back. A broken
/// autosave is logged; the caller then starts blank.
pub fn restore(path: &Path, catalog: Arc<Catalog>) -> Option<(Session, SheetId)> {
	match load(path, catalog) {
		Ok(opened) => Some(opened),
		Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => None,
		Err(error) => {
			eprintln!("protogrid: autosave {} ignored: {error}", path.display());
			None
		}
	}
}

/// The file behind the blueprint, and whether the session has moved on from what was last saved to
/// it. An untitled blueprint is compared with the blank state it started from.
#[derive(Debug, Clone, PartialEq)]
pub struct Filing {
	path: Option<PathBuf>,
	saved: Document,
	dirty: bool,
}

impl Filing {
	/// An untitled blueprint whose clean state is `blank`.
	pub fn untitled(blank: Document) -> Self {
		Self {
			path: None,
			saved: blank,
			dirty: false,
		}
	}

	pub fn path(&self) -> Option<&Path> {
		self.path.as_deref()
	}

	pub fn is_dirty(&self) -> bool {
		self.dirty
	}

	/// Re-checks the dirty flag against the session's current document.
	pub fn observe(&mut self, current: &Document) {
		self.dirty = self.saved != *current;
	}

	/// The session now matches `document`, which is what `path` holds (`None` when untitled).
	pub fn settle(&mut self, path: Option<PathBuf>, document: Document) {
		self.path = path;
		self.saved = document;
		self.dirty = false;
	}

	/// The file name, or `Untitled`, with a `*` while the blueprint differs from what was saved.
	pub fn title(&self) -> String {
		let name = self.path.as_deref().and_then(Path::file_name).map_or_else(
			|| "Untitled".to_owned(),
			|name| name.to_string_lossy().into_owned(),
		);
		if self.dirty { format!("{name}*") } else { name }
	}
}

#[cfg(test)]
mod tests;
