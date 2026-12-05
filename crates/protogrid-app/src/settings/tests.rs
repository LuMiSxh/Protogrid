// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::app::State;
use crate::input::{Command, Key, Mods};
use crate::keymap::Chord;

#[test]
fn the_keymap_table_overrides_and_problems_become_notices() {
	let (keymap, notices) = keymap_from("[keymap]\nrotate = \"j\"\nfly = \"f\"\n");
	assert_eq!(notices, ["keymap: unknown action `fly`"]);
	assert_eq!(
		keymap.command(Key::Char('j'), Mods::default()),
		Some(Command::Rotate)
	);
}

#[test]
fn no_keymap_table_means_defaults() {
	assert_eq!(keymap_from("title = 1\n"), (Keymap::default(), vec![]));
	assert_eq!(keymap_from(""), (Keymap::default(), vec![]));
}

#[test]
fn broken_text_keeps_the_defaults_and_says_so() {
	let (keymap, notices) = keymap_from("[keymap\n");
	assert_eq!(keymap, Keymap::default());
	assert_eq!(notices.len(), 1);
	assert!(notices[0].starts_with("settings: not valid TOML: "));
	let (keymap, notices) = keymap_from("keymap = 3\n");
	assert_eq!(keymap, Keymap::default());
	assert_eq!(notices, ["settings: `keymap` must be a table"]);
}

#[test]
fn a_rebind_survives_save_and_load() {
	let dir = tempfile::tempdir().expect("a temp config dir");
	let (mut keymap, notices) = load(Some(dir.path()));
	assert_eq!(notices, Vec::<String>::new());
	keymap.rebind("rotate", Chord::new(Key::Char('j'), Mods::default()));
	save_keymap(Some(dir.path()), &keymap).expect("the settings are written");

	let (loaded, notices) = load(Some(dir.path()));
	assert_eq!(notices, Vec::<String>::new());
	assert_eq!(
		loaded.command(Key::Char('j'), Mods::default()),
		Some(Command::Rotate)
	);
}

#[test]
fn unrelated_toml_keys_survive_and_only_the_keymap_table_is_replaced() {
	let dir = tempfile::tempdir().expect("a temp config dir");
	let path = dir.path().join("settings.toml");
	std::fs::write(
		&path,
		"title = \"factory\"\n[other]\na = 1\n[keymap]\nundo = \"ctrl+z\"\n",
	)
	.expect("the settings are written");

	let mut keymap = Keymap::default();
	keymap.rebind("rotate", Chord::new(Key::Char('j'), Mods::default()));
	save_keymap(Some(dir.path()), &keymap).expect("the settings are written");

	let table: toml::Table = std::fs::read_to_string(&path)
		.expect("the settings are read")
		.parse()
		.expect("valid toml");
	assert_eq!(table["title"].as_str(), Some("factory"));
	assert_eq!(table["other"]["a"].as_integer(), Some(1));
	let keymap = table["keymap"].as_table().expect("a keymap table");
	assert_eq!(keymap.len(), 1);
	assert_eq!(keymap["rotate"].as_str(), Some("j"));
}

#[test]
fn no_config_dir_writes_nothing() {
	save_keymap(None, &Keymap::default()).expect("no config dir is a no-op");
}

#[test]
fn applying_a_captured_chord_rebinds_and_names_the_displaced_action() {
	let primary = if cfg!(target_os = "macos") {
		Mods {
			cmd: true,
			..Mods::default()
		}
	} else {
		Mods {
			ctrl: true,
			..Mods::default()
		}
	};
	let mut state = State::new(None);
	state.open_settings();
	state.begin_capture("rotate");
	state.apply_chord(Key::Char('d'), primary);

	assert_eq!(
		state.editor().keymap().chord_of("rotate"),
		Some(Chord::new(Key::Char('d'), primary))
	);
	let primary = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
	assert_eq!(
		state.settings.notice.as_deref(),
		Some(format!("{primary}+D was moved from Duplicate to Rotate").as_str())
	);
	assert_eq!(state.settings.capture, None);
}

#[test]
fn escape_cancels_a_capture_without_closing_the_window() {
	let mut state = State::new(None);
	state.open_settings();
	state.begin_capture("rotate");
	let escape = rune::KeyEvent {
		key: rune::Key::Escape,
		mods: rune::Mods::default(),
	};

	assert!(state.capture_key(&escape));
	assert_eq!(state.settings.capture, None);
	assert!(state.settings.open);
}
