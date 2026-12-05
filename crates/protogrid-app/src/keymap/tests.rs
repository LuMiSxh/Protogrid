// SPDX-License-Identifier: MPL-2.0
use super::*;

const CMD: Mods = Mods { cmd: true, ..NONE };
const CTRL: Mods = Mods { ctrl: true, ..NONE };

fn table(text: &str) -> toml::Table {
	text.parse().expect("test settings are valid toml")
}

#[test]
fn chords_parse_in_any_case_and_print_canonically() {
	let parsed: Chord = "Cmd+Shift+Z".parse().expect("valid chord");
	assert_eq!(parsed, chord(Key::Char('z'), Mods { shift: true, ..CMD }));
	assert_eq!(parsed.to_string(), "cmd+shift+z");
	for alias in ["cmd+r", "command+R"] {
		assert_eq!(alias.parse(), Ok(chord(Key::Char('r'), CMD)), "{alias}");
	}
	for alias in ["ctrl+r", "control+R"] {
		assert_eq!(alias.parse(), Ok(chord(Key::Char('r'), CTRL)), "{alias}");
	}
	for (text, primary, canonical) in [
		("primary+c", Primary::Cmd, "cmd+c"),
		("mod+c", Primary::Cmd, "cmd+c"),
		("primary+c", Primary::Ctrl, "ctrl+c"),
		("mod+c", Primary::Ctrl, "ctrl+c"),
	] {
		let parsed = Chord::parse_with(text, primary).expect("valid chord");
		assert_eq!(parsed.to_string(), canonical, "{text} on {primary:?}");
		assert_eq!(canonical.parse::<Chord>(), Ok(parsed), "{text} on {primary:?}");
	}
	assert_eq!("esc".parse(), Ok(chord(Key::Escape, NONE)));
	assert_eq!("backspace".parse(), Ok(chord(Key::Delete, NONE)));
	assert_eq!(
		"alt+space".parse::<Chord>().map(|c| c.to_string()),
		Ok("alt+space".to_owned())
	);
}

#[test]
fn chord_labels_capitalise_keys_and_name_the_modifiers() {
	let cases = [
		("cmd+a", "Cmd+A"),
		("cmd+shift+z", "Cmd+Shift+Z"),
		("ctrl+1", "Ctrl+1"),
		("alt+space", "Alt+Space"),
		("escape", "Esc"),
		("esc", "Esc"),
		("delete", "Delete"),
		("backspace", "Delete"),
		("space", "Space"),
		("f", "F"),
	];
	for (text, label) in cases {
		let parsed: Chord = text.parse().expect("valid chord");
		assert_eq!(parsed.label(), label, "{text}");
	}
}

#[test]
fn malformed_chords_say_what_is_wrong() {
	assert_eq!("".parse::<Chord>(), Err(ChordError::Empty));
	assert_eq!("shift".parse::<Chord>(), Err(ChordError::MissingKey));
	assert_eq!(
		"mod+f5".parse::<Chord>(),
		Err(ChordError::UnknownKey("f5".to_owned()))
	);
	assert_eq!(
		"a+b".parse::<Chord>(),
		Err(ChordError::ExtraKey("a".to_owned(), "b".to_owned()))
	);
}

#[test]
fn the_defaults_are_the_documented_bindings() {
	let keymap = Keymap::default();
	let shift_primary = Mods {
		shift: true,
		..PRIMARY
	};
	assert_eq!(keymap.command(Key::Char('z'), PRIMARY), Some(Command::Undo));
	assert_eq!(keymap.command(Key::Char('z'), shift_primary), Some(Command::Redo));
	assert_eq!(keymap.command(Key::Escape, NONE), Some(Command::Cancel));
	assert_eq!(keymap.command(Key::Delete, NONE), Some(Command::Delete));
	assert_eq!(keymap.command(Key::Char('q'), NONE), Some(Command::Pipette));
	assert_eq!(keymap.command(Key::Char('t'), NONE), Some(Command::ToggleFollow));
	assert_eq!(keymap.command(Key::Char('1'), NONE), Some(Command::ArmSlot(1)));
	assert_eq!(keymap.command(Key::Char('9'), NONE), Some(Command::ArmSlot(9)));
	assert_eq!(keymap.command(Key::Char('0'), NONE), Some(Command::ResetView));
	let shift = Mods { shift: true, ..NONE };
	assert_eq!(keymap.command(Key::Char('.'), shift), Some(Command::TickFaster));
	assert_eq!(keymap.command(Key::Char(','), shift), Some(Command::TickSlower));
	assert_eq!(keymap.command(Key::Char('f'), shift), Some(Command::ArmFocus));
	assert_eq!(keymap.command(Key::Char('j'), NONE), None);
	assert_eq!(keymap.command(Key::Char('1'), PRIMARY), None);
	assert_eq!(keymap.command(Key::Char('c'), NONE), None);
}

#[test]
fn the_file_commands_sit_on_the_primary_chords() {
	let keymap = Keymap::default();
	let shift_primary = Mods {
		shift: true,
		..PRIMARY
	};
	assert_eq!(keymap.command(Key::Char('n'), PRIMARY), Some(Command::New));
	assert_eq!(keymap.command(Key::Char('o'), PRIMARY), Some(Command::Open));
	assert_eq!(keymap.command(Key::Char('s'), PRIMARY), Some(Command::Save));
	assert_eq!(
		keymap.command(Key::Char('s'), shift_primary),
		Some(Command::SaveAs)
	);
}

#[test]
fn ctrl_cmd_and_primary_match_only_their_own_modifier() {
	let (keymap, problems) = Keymap::with_overrides(&table(
		"copy = \"ctrl+c\"\ncut = \"cmd+x\"\npaste = \"primary+v\"\n",
	));
	assert_eq!(problems, []);
	let cases = [
		(Key::Char('c'), CTRL, Some(Command::Copy)),
		(Key::Char('c'), CMD, None),
		(Key::Char('x'), CMD, Some(Command::Cut)),
		(Key::Char('x'), CTRL, None),
		(Key::Char('v'), PRIMARY, Some(Command::Paste)),
	];
	for (key, mods, command) in cases {
		assert_eq!(keymap.command(key, mods), command, "{key:?} with {mods:?}");
	}
}

#[test]
fn a_lone_shift_does_not_stop_a_bare_chord() {
	let shift = Mods { shift: true, ..NONE };
	assert_eq!(
		Keymap::default().command(Key::Char('r'), shift),
		Some(Command::Rotate)
	);
}

#[test]
fn an_override_replaces_that_actions_chords_only() {
	let (keymap, problems) = Keymap::with_overrides(&table("rotate = [\"j\", \"primary+r\"]\n"));
	assert_eq!(problems, []);
	assert_eq!(keymap.command(Key::Char('j'), NONE), Some(Command::Rotate));
	assert_eq!(keymap.command(Key::Char('r'), PRIMARY), Some(Command::Rotate));
	assert_eq!(keymap.command(Key::Char('r'), NONE), None);
	assert_eq!(keymap.command(Key::Char('z'), PRIMARY), Some(Command::Undo));
}

#[test]
fn an_empty_list_unbinds() {
	let (keymap, problems) = Keymap::with_overrides(&table("cancel = []\n"));
	assert_eq!(problems, []);
	assert_eq!(keymap.command(Key::Escape, NONE), None);
}

#[test]
fn bad_entries_are_reported_and_keep_the_defaults() {
	let (keymap, problems) = Keymap::with_overrides(&table(
		"fly = \"f\"\nrotate = \"mod+f5\"\nundo = 3\ncopy = [\"c\", 4]\n",
	));
	assert_eq!(
		problems.iter().map(ToString::to_string).collect::<Vec<_>>(),
		[
			"keymap: unknown action `fly`",
			"keymap: `rotate`: bad chord `mod+f5`: `f5` is not a key",
			"keymap: `undo` needs a chord or a list of chords",
			"keymap: `copy` needs a chord or a list of chords",
		]
	);
	assert_eq!(keymap, Keymap::default());
}

#[test]
fn a_clash_goes_to_the_later_entry_and_is_reported() {
	let (keymap, problems) = Keymap::with_overrides(&table("copy = \"primary+v\"\n"));
	let primary = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
	assert_eq!(
		problems,
		[Problem::Conflict {
			chord: format!("{primary}+v"),
			loser: "paste",
			winner: "copy"
		}]
	);
	assert_eq!(keymap.command(Key::Char('v'), PRIMARY), Some(Command::Copy));

	let (keymap, problems) = Keymap::with_overrides(&table("cut = \"j\"\ncopy = \"j\"\n"));
	assert_eq!(problems.len(), 1);
	assert_eq!(keymap.command(Key::Char('j'), NONE), Some(Command::Copy));
}

#[test]
fn settings_opens_on_the_primary_comma() {
	assert_eq!(
		Keymap::default().command(Key::Char(','), PRIMARY),
		Some(Command::Settings)
	);
	assert_eq!(
		Keymap::default().chord_of("settings"),
		Some(Chord::new(Key::Char(','), PRIMARY))
	);
}

#[test]
fn chord_of_returns_the_bound_chord_or_none() {
	assert_eq!(
		Keymap::default().chord_of("rotate"),
		Some(Chord::new(Key::Char('r'), NONE))
	);
	assert_eq!(Keymap::default().chord_of("fit_content"), None);
	assert_eq!(Keymap::default().chord_of("unknown"), None);
}

#[test]
fn rebind_moves_the_chord_and_names_the_action_it_displaced() {
	let chord = Chord::new(Key::Char('d'), PRIMARY);
	let mut keymap = Keymap::default();
	assert_eq!(keymap.rebind("delete", chord), Some("duplicate"));
	assert_eq!(keymap.chord_of("delete"), Some(chord));
	assert_eq!(keymap.chord_of("duplicate"), None);
	assert_eq!(keymap.command(Key::Char('d'), PRIMARY), Some(Command::Delete));
}

#[test]
fn rebinding_an_already_held_chord_reports_nothing() {
	let chord = Chord::new(Key::Char('r'), NONE);
	let mut keymap = Keymap::default();
	assert_eq!(keymap.rebind("rotate", chord), None);
	assert_eq!(keymap.chord_of("rotate"), Some(chord));
}

#[test]
fn reset_restores_one_action_and_reset_all_restores_every_action() {
	let mut keymap = Keymap::default();
	keymap.rebind("rotate", Chord::new(Key::Char('j'), NONE));
	keymap.reset("rotate");
	assert_eq!(keymap.chord_of("rotate"), Some(Chord::new(Key::Char('r'), NONE)));
	assert_eq!(keymap.command(Key::Char('j'), NONE), None);

	keymap.rebind("delete", Chord::new(Key::Char('j'), NONE));
	keymap.reset("undo");
	keymap.reset_all();
	assert_eq!(keymap, Keymap::default());
}

#[test]
fn overrides_round_trip_through_with_overrides() {
	let mut keymap = Keymap::default();
	keymap.rebind("rotate", Chord::new(Key::Char('j'), NONE));
	keymap.rebind("delete", Chord::new(Key::Char('y'), NONE));

	let overrides = keymap.overrides();
	assert_eq!(overrides.len(), 2);
	assert_eq!(overrides["rotate"].as_str(), Some("j"));
	assert_eq!(overrides["delete"].as_str(), Some("y"));

	let (loaded, problems) = Keymap::with_overrides(&overrides);
	assert_eq!(problems, []);
	assert_eq!(loaded.chord_of("rotate"), Some(Chord::new(Key::Char('j'), NONE)));
	assert_eq!(loaded.chord_of("delete"), Some(Chord::new(Key::Char('y'), NONE)));
}
