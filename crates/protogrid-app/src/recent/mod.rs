// SPDX-License-Identifier: MPL-2.0
//! The blueprint files opened or saved lately, newest first, kept in a file next to the settings.

use std::path::{Path, PathBuf};
use std::{fs, io};

/// How many files are remembered.
pub const CAP: usize = 8;

/// The recent files, newest first, without repeats, at most [`CAP`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recent(Vec<PathBuf>);

impl Recent {
	/// The list a file of one path per line holds; blank lines and repeats are dropped.
	pub fn parse(text: &str) -> Recent {
		let mut recent = Recent::default();
		for line in text.lines().filter(|line| !line.is_empty()).rev() {
			recent.touch(PathBuf::from(line));
		}
		recent
	}

	/// The file text [`Recent::parse`] reads back.
	pub fn text(&self) -> String {
		self.0
			.iter()
			.map(|path| format!("{}\n", path.display()))
			.collect()
	}

	/// Moves `path` to the front, dropping the oldest entry beyond the cap.
	pub fn touch(&mut self, path: PathBuf) {
		self.0.retain(|known| *known != path);
		self.0.insert(0, path);
		self.0.truncate(CAP);
	}

	pub fn paths(&self) -> &[PathBuf] {
		&self.0
	}
}

/// The recent-files file in `config_dir`.
pub fn file(config_dir: &Path) -> PathBuf {
	config_dir.join("recent.txt")
}

/// Reads the list at `path`; a missing file is an empty list, and any other read error is reported
/// and also leaves it empty.
pub fn load(path: Option<&Path>) -> Recent {
	let Some(path) = path else {
		return Recent::default();
	};
	match fs::read_to_string(path) {
		Ok(text) => Recent::parse(&text),
		Err(error) if error.kind() == io::ErrorKind::NotFound => Recent::default(),
		Err(error) => {
			eprintln!("protogrid: recent files {} ignored: {error}", path.display());
			Recent::default()
		}
	}
}

/// Writes `recent` to `path`, creating its directory.
pub fn save(path: &Path, recent: &Recent) -> io::Result<()> {
	if let Some(dir) = path.parent() {
		fs::create_dir_all(dir)?;
	}
	fs::write(path, recent.text())
}

#[cfg(test)]
mod tests;
