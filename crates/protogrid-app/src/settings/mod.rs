// SPDX-License-Identifier: MPL-2.0
//! The settings file: where it lives, reading it, and turning its text into a keymap.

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

#[cfg(test)]
mod tests;
