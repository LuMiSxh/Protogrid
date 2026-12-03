// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::input::{Command, Key, Mods};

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
