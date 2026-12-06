// SPDX-License-Identifier: MPL-2.0
//! The settings file: where it lives, reading and writing it, and turning its text into a keymap.

mod view;
pub(crate) use view::{Window, view};

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::keymap::Keymap;

/// `<config dir>/protogrid`, where the settings file and the autosave live, when the platform has a config dir.
pub fn dir() -> Option<PathBuf> {
	dirs::config_dir().map(|dir| dir.join("protogrid"))
}

/// The keymap the settings text asks for, and what could not be applied (each a status-bar line).
/// Malformed text yields the defaults and one notice.
pub fn keymap_from(text: &str) -> (Keymap, Vec<String>) {
	let settings: toml::Table = match text.parse() {
		Ok(settings) => settings,
		Err(error) => {
			let reason = error.message();
			return (
				Keymap::default(),
				vec![format!("settings: not valid TOML: {reason}")],
			);
		}
	};
	let Some(value) = settings.get("keymap") else {
		return (Keymap::default(), Vec::new());
	};
	let Some(overrides) = value.as_table() else {
		return (
			Keymap::default(),
			vec!["settings: `keymap` must be a table".to_owned()],
		);
	};
	let (keymap, problems) = Keymap::with_overrides(overrides);
	(keymap, problems.iter().map(ToString::to_string).collect())
}

/// Reads `settings.toml` in `config_dir`; no config dir is the defaults. A missing file is the
/// defaults; any other failure is the defaults plus a notice.
pub fn load(config_dir: Option<&Path>) -> (Keymap, Vec<String>) {
	let Some(path) = config_dir.map(|dir| dir.join("settings.toml")) else {
		return (Keymap::default(), Vec::new());
	};
	match fs::read_to_string(&path) {
		Ok(text) => keymap_from(&text),
		Err(error) if error.kind() == io::ErrorKind::NotFound => (Keymap::default(), Vec::new()),
		Err(error) => (
			Keymap::default(),
			vec![format!("settings: cannot read {}: {error}", path.display())],
		),
	}
}

/// Writes `<config dir>/settings.toml` atomically, keeping every other top-level key and replacing
/// `[keymap]` with `keymap.overrides()`. No config dir writes nothing.
pub fn save_keymap(config_dir: Option<&Path>, keymap: &Keymap) -> io::Result<()> {
	let Some(dir) = config_dir else {
		return Ok(());
	};
	fs::create_dir_all(dir)?;
	let path = dir.join("settings.toml");
	let mut settings = match fs::read_to_string(&path) {
		Ok(text) => text.parse::<toml::Table>().map_err(|error| {
			io::Error::new(
				io::ErrorKind::InvalidData,
				format!("settings: not valid TOML: {}", error.message()),
			)
		})?,
		Err(error) if error.kind() == io::ErrorKind::NotFound => toml::Table::new(),
		Err(error) => return Err(error),
	};
	settings.insert("keymap".to_owned(), toml::Value::Table(keymap.overrides()));
	let text = toml::to_string_pretty(&settings)
		.map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
	let temp = path.with_file_name("settings.toml.tmp");
	fs::write(&temp, text)?;
	if let Err(error) = fs::rename(&temp, &path) {
		// The rename error is returned; a temp file that cannot be removed is only reported.
		if let Err(cleanup) = fs::remove_file(&temp)
			&& cleanup.kind() != io::ErrorKind::NotFound
		{
			eprintln!(
				"protogrid: settings temp file {} not removed: {cleanup}",
				temp.display()
			);
		}
		return Err(error);
	}
	Ok(())
}

#[cfg(test)]
mod tests;
