// SPDX-License-Identifier: MPL-2.0
//! Key chords and the table that maps them to editor commands. The defaults live here and nowhere
//! else; a settings table overrides them per action.

use std::fmt;
use std::str::FromStr;

use protogrid_core::catalog::Layer;

use crate::input::{Command, Key, Mods, Overlay, Panel};

/// A key with the modifiers held. `primary` is resolved to Cmd or Ctrl when a chord is parsed, so
/// a settings file means the same thing on every platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
	pub key: Key,
	pub mods: Mods,
}

/// The modifier `primary` names: Cmd on macOS, Ctrl elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Primary {
	Cmd,
	Ctrl,
}

impl Primary {
	pub(crate) const HOST: Primary = if cfg!(target_os = "macos") {
		Primary::Cmd
	} else {
		Primary::Ctrl
	};

	const fn mods(self) -> Mods {
		match self {
			Primary::Cmd => Mods { cmd: true, ..NONE },
			Primary::Ctrl => Mods { ctrl: true, ..NONE },
		}
	}
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChordError {
	#[error("empty chord")]
	Empty,
	#[error("`{0}` is not a key")]
	UnknownKey(String),
	#[error("two keys in one chord: `{0}` and `{1}`")]
	ExtraKey(String, String),
	#[error("no key, only modifiers")]
	MissingKey,
}

impl FromStr for Chord {
	type Err = ChordError;

	fn from_str(text: &str) -> Result<Chord, ChordError> {
		Chord::parse_with(text, Primary::HOST)
	}
}

impl Chord {
	/// A chord from a captured key and the modifiers held with it.
	pub const fn new(key: Key, mods: Mods) -> Chord {
		Chord { key, mods }
	}

	/// `+`-separated, any case: the modifiers `primary` (also `mod`), `cmd` (also `command`), `ctrl`
	/// (also `control`), `shift` and `alt`, then one key: `escape`, `delete`, `space` or a single
	/// character.
	pub(crate) fn parse_with(text: &str, primary: Primary) -> Result<Chord, ChordError> {
		if text.trim().is_empty() {
			return Err(ChordError::Empty);
		}
		let mut mods = Mods::default();
		let mut key: Option<(Key, &str)> = None;
		for part in text.split('+').map(str::trim) {
			match part.to_lowercase().as_str() {
				"primary" | "mod" => match primary {
					Primary::Cmd => mods.cmd = true,
					Primary::Ctrl => mods.ctrl = true,
				},
				"cmd" | "command" => mods.cmd = true,
				"ctrl" | "control" => mods.ctrl = true,
				"shift" => mods.shift = true,
				"alt" | "opt" | "option" => mods.alt = true,
				name => {
					let parsed = key_named(name).ok_or_else(|| ChordError::UnknownKey(part.to_owned()))?;
					if let Some((_, first)) = key {
						return Err(ChordError::ExtraKey(first.to_owned(), part.to_owned()));
					}
					key = Some((parsed, part));
				}
			}
		}
		let (key, _) = key.ok_or(ChordError::MissingKey)?;
		Ok(Chord { key, mods })
	}
}

fn key_named(name: &str) -> Option<Key> {
	match name {
		"escape" | "esc" => Some(Key::Escape),
		"delete" | "del" | "backspace" => Some(Key::Delete),
		"space" => Some(Key::Space),
		_ => {
			let mut chars = name.chars();
			let c = chars.next().filter(|_| chars.next().is_none())?;
			(c != '+').then_some(Key::Char(c))
		}
	}
}

/// The canonical spelling, which parses back to the same chord.
impl fmt::Display for Chord {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		for (held, name) in [
			(self.mods.cmd, "cmd"),
			(self.mods.ctrl, "ctrl"),
			(self.mods.alt, "alt"),
			(self.mods.shift, "shift"),
		] {
			if held {
				write!(f, "{name}+")?;
			}
		}
		match self.key {
			Key::Escape => f.write_str("escape"),
			Key::Delete => f.write_str("delete"),
			Key::Space => f.write_str("space"),
			Key::Char(c) => write!(f, "{c}"),
		}
	}
}

impl Chord {
	/// The chord as a label on screen: `Cmd+Shift+Z`, `Esc`, `F`. Modifiers come in the order
	/// `Display` writes them.
	pub fn label(&self) -> String {
		let mut parts: Vec<&str> = [
			(self.mods.cmd, "Cmd"),
			(self.mods.ctrl, "Ctrl"),
			(self.mods.alt, "Alt"),
			(self.mods.shift, "Shift"),
		]
		.into_iter()
		.filter(|&(held, _)| held)
		.map(|(_, name)| name)
		.collect();
		let key = match self.key {
			Key::Escape => "Esc".to_owned(),
			Key::Delete => "Delete".to_owned(),
			Key::Space => "Space".to_owned(),
			Key::Char(c) => c.to_uppercase().collect(),
		};
		parts.push(&key);
		parts.join("+")
	}
}

const NONE: Mods = Mods {
	shift: false,
	alt: false,
	cmd: false,
	ctrl: false,
};

const SHIFT: Mods = Mods {
	shift: true,
	alt: false,
	cmd: false,
	ctrl: false,
};

const PRIMARY: Mods = Primary::HOST.mods();

const fn chord(key: Key, mods: Mods) -> Chord {
	Chord { key, mods }
}

/// A bindable editor command, named as in the settings file.
pub struct Action {
	pub name: &'static str,
	pub command: Command,
	default: &'static [Chord],
}

/// Every bindable action with its default chords. Holding Space for pan and Cmd+K for search are
/// not actions.
pub const ACTIONS: [Action; 47] = [
	Action {
		name: "undo",
		command: Command::Undo,
		default: &[chord(Key::Char('z'), PRIMARY)],
	},
	Action {
		name: "redo",
		command: Command::Redo,
		default: &[chord(
			Key::Char('z'),
			Mods {
				shift: true,
				..PRIMARY
			},
		)],
	},
	Action {
		name: "copy",
		command: Command::Copy,
		default: &[chord(Key::Char('c'), PRIMARY)],
	},
	Action {
		name: "cut",
		command: Command::Cut,
		default: &[chord(Key::Char('x'), PRIMARY)],
	},
	Action {
		name: "paste",
		command: Command::Paste,
		default: &[chord(Key::Char('v'), PRIMARY)],
	},
	Action {
		name: "duplicate",
		command: Command::Duplicate,
		default: &[chord(Key::Char('d'), PRIMARY)],
	},
	Action {
		name: "select_all",
		command: Command::SelectAll,
		default: &[chord(Key::Char('a'), PRIMARY)],
	},
	Action {
		name: "delete",
		command: Command::Delete,
		default: &[chord(Key::Delete, NONE)],
	},
	Action {
		name: "rotate",
		command: Command::Rotate,
		default: &[chord(Key::Char('r'), NONE)],
	},
	Action {
		name: "cancel",
		command: Command::Cancel,
		default: &[chord(Key::Escape, NONE)],
	},
	Action {
		name: "pipette",
		command: Command::Pipette,
		default: &[chord(Key::Char('q'), NONE)],
	},
	Action {
		name: "toggle_underground",
		command: Command::Toggle(Overlay::Underground),
		default: &[chord(Key::Char('o'), NONE)],
	},
	Action {
		name: "toggle_belts",
		command: Command::Toggle(Overlay::Belts),
		default: &[chord(Key::Char('b'), NONE)],
	},
	Action {
		name: "toggle_facilities",
		command: Command::Toggle(Overlay::Facilities),
		default: &[chord(Key::Char('m'), NONE)],
	},
	Action {
		name: "toggle_pipes",
		command: Command::Toggle(Overlay::Pipes),
		default: &[chord(Key::Char('i'), NONE)],
	},
	Action {
		name: "toggle_power",
		command: Command::Toggle(Overlay::Power),
		default: &[chord(Key::Char('p'), NONE)],
	},
	Action {
		name: "toggle_warnings",
		command: Command::Toggle(Overlay::Warnings),
		default: &[chord(Key::Char('w'), NONE)],
	},
	Action {
		name: "toggle_simulate",
		command: Command::ToggleSimulate,
		default: &[chord(Key::Char('v'), NONE)],
	},
	Action {
		name: "sim_faster",
		command: Command::TickFaster,
		default: &[chord(Key::Char('.'), SHIFT)],
	},
	Action {
		name: "sim_slower",
		command: Command::TickSlower,
		default: &[chord(Key::Char(','), SHIFT)],
	},
	Action {
		name: "toggle_follow",
		command: Command::ToggleFollow,
		default: &[chord(Key::Char('t'), NONE)],
	},
	Action {
		name: "reset_view",
		command: Command::ResetView,
		default: &[chord(Key::Char('0'), NONE)],
	},
	Action {
		name: "fit_content",
		command: Command::FitContent,
		default: &[],
	},
	Action {
		name: "comment",
		command: Command::ArmComment,
		default: &[chord(Key::Char('n'), NONE)],
	},
	Action {
		name: "pair_underground",
		command: Command::ArmPair,
		default: &[chord(Key::Char('u'), NONE)],
	},
	Action {
		name: "draw_belt",
		command: Command::ArmDraw(Layer::Belt),
		default: &[chord(Key::Char('f'), NONE)],
	},
	Action {
		name: "draw_pipe",
		command: Command::ArmDraw(Layer::Pipe),
		default: &[chord(Key::Char('h'), NONE)],
	},
	Action {
		name: "focus_area",
		command: Command::ArmFocus,
		default: &[chord(Key::Char('f'), SHIFT)],
	},
	Action {
		name: "toggle_palette",
		command: Command::TogglePanel(Panel::Palette),
		default: &[chord(Key::Char('l'), NONE)],
	},
	Action {
		name: "toggle_plan",
		command: Command::TogglePanel(Panel::Plan),
		default: &[chord(Key::Char('g'), NONE)],
	},
	Action {
		name: "toggle_recipes",
		command: Command::TogglePanel(Panel::Recipes),
		default: &[chord(Key::Char('e'), NONE)],
	},
	Action {
		name: "toggle_sheet",
		command: Command::TogglePanel(Panel::Sheet),
		default: &[chord(Key::Char('s'), NONE)],
	},
	Action {
		name: "toggle_controls",
		command: Command::TogglePanel(Panel::Controls),
		default: &[chord(Key::Char('k'), NONE)],
	},
	Action {
		name: "new",
		command: Command::New,
		default: &[chord(Key::Char('n'), PRIMARY)],
	},
	Action {
		name: "open",
		command: Command::Open,
		default: &[chord(Key::Char('o'), PRIMARY)],
	},
	Action {
		name: "save",
		command: Command::Save,
		default: &[chord(Key::Char('s'), PRIMARY)],
	},
	Action {
		name: "save_as",
		command: Command::SaveAs,
		default: &[chord(
			Key::Char('s'),
			Mods {
				shift: true,
				..PRIMARY
			},
		)],
	},
	Action {
		name: "settings",
		command: Command::Settings,
		default: &[chord(Key::Char(','), PRIMARY)],
	},
	Action {
		name: "palette_1",
		command: Command::ArmSlot(1),
		default: &[chord(Key::Char('1'), NONE)],
	},
	Action {
		name: "palette_2",
		command: Command::ArmSlot(2),
		default: &[chord(Key::Char('2'), NONE)],
	},
	Action {
		name: "palette_3",
		command: Command::ArmSlot(3),
		default: &[chord(Key::Char('3'), NONE)],
	},
	Action {
		name: "palette_4",
		command: Command::ArmSlot(4),
		default: &[chord(Key::Char('4'), NONE)],
	},
	Action {
		name: "palette_5",
		command: Command::ArmSlot(5),
		default: &[chord(Key::Char('5'), NONE)],
	},
	Action {
		name: "palette_6",
		command: Command::ArmSlot(6),
		default: &[chord(Key::Char('6'), NONE)],
	},
	Action {
		name: "palette_7",
		command: Command::ArmSlot(7),
		default: &[chord(Key::Char('7'), NONE)],
	},
	Action {
		name: "palette_8",
		command: Command::ArmSlot(8),
		default: &[chord(Key::Char('8'), NONE)],
	},
	Action {
		name: "palette_9",
		command: Command::ArmSlot(9),
		default: &[chord(Key::Char('9'), NONE)],
	},
];

/// `toggle_underground` as `Toggle Underground`, for the help menu and the settings table.
fn readable(name: &str) -> String {
	name.split('_')
		.map(|word| {
			let mut chars = word.chars();
			match chars.next() {
				Some(first) => first.to_uppercase().chain(chars).collect(),
				None => String::new(),
			}
		})
		.collect::<Vec<String>>()
		.join(" ")
}

/// The readable title of an action, as the settings table and the help menu show it.
pub fn action_title(name: &str) -> String {
	readable(name)
}

/// Something in the settings that was not applied.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
	#[error("keymap: unknown action `{0}`")]
	UnknownAction(String),
	#[error("keymap: `{action}` needs a chord or a list of chords")]
	BadValue { action: String },
	#[error("keymap: `{action}`: bad chord `{chord}`: {source}")]
	BadChord {
		action: String,
		chord: String,
		source: ChordError,
	},
	#[error("keymap: `{chord}` was bound to `{loser}`, now `{winner}` has it")]
	Conflict {
		chord: String,
		loser: &'static str,
		winner: &'static str,
	},
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
	bindings: Vec<(Chord, &'static str)>,
}

/// One shortcut as the help menu lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct ShortcutRow {
	pub action: &'static str,
	pub title: String,
	pub chord: String,
	pub command: Command,
}

impl Default for Keymap {
	fn default() -> Keymap {
		Keymap {
			bindings: ACTIONS
				.iter()
				.flat_map(|action| action.default.iter().map(|&chord| (chord, action.name)))
				.collect(),
		}
	}
}

impl Keymap {
	/// The command bound to the key. A lone Shift is ignored when nothing binds it, so holding
	/// Shift to keep placing does not stop a bare-key chord such as `r`.
	pub fn command(&self, key: Key, mods: Mods) -> Option<Command> {
		let lone_shift = Mods { shift: false, ..mods };
		let lookups = [
			Some(mods),
			(mods.shift && lone_shift == Mods::default()).then_some(lone_shift),
		];
		let name = lookups.into_iter().flatten().find_map(|mods| {
			let wanted = Chord { key, mods };
			self.bindings
				.iter()
				.find(|(chord, _)| *chord == wanted)
				.map(|&(_, name)| name)
		})?;
		ACTIONS
			.iter()
			.find(|action| action.name == name)
			.map(|action| action.command.clone())
	}

	/// The first chord bound to `action`, or `None` when it is unbound.
	pub fn chord_of(&self, action: &str) -> Option<Chord> {
		self.bindings
			.iter()
			.find(|(_, name)| *name == action)
			.map(|&(chord, _)| chord)
	}

	/// Binds `chord` to `action` and drops whatever else held it. Returns the action displaced from
	/// that chord, when it was another one.
	pub fn rebind(&mut self, action: &'static str, chord: Chord) -> Option<&'static str> {
		if !ACTIONS.iter().any(|known| known.name == action) {
			return None;
		}
		let displaced = self
			.bindings
			.iter()
			.find(|(taken, name)| *taken == chord && *name != action)
			.map(|&(_, name)| name);
		self.bindings
			.retain(|(taken, name)| *taken != chord && *name != action);
		self.bindings.push((chord, action));
		displaced
	}

	/// Restores `action` to its default chords, displacing any chord another action took meanwhile.
	pub fn reset(&mut self, action: &str) {
		let Some(default) = ACTIONS.iter().find(|known| known.name == action) else {
			return;
		};
		self.bindings.retain(|(_, name)| *name != action);
		let mut problems = Vec::new();
		for &chord in default.default {
			bind(&mut self.bindings, chord, default.name, &mut problems);
		}
	}

	/// Restores every action to its defaults.
	pub fn reset_all(&mut self) {
		*self = Keymap::default();
	}

	/// The actions whose bindings differ from the defaults, as the `[keymap]` table a save writes.
	/// An action with one chord is a string, several are a list, and none is an empty list.
	pub fn overrides(&self) -> toml::Table {
		let mut overrides = toml::Table::new();
		for action in &ACTIONS {
			let current: Vec<Chord> = self
				.bindings
				.iter()
				.filter(|(_, name)| *name == action.name)
				.map(|&(chord, _)| chord)
				.collect();
			if current.as_slice() == action.default {
				continue;
			}
			let value = match current.as_slice() {
				[] => toml::Value::Array(Vec::new()),
				[chord] => toml::Value::String(chord.to_string()),
				chords => toml::Value::Array(
					chords
						.iter()
						.map(|chord| toml::Value::String(chord.to_string()))
						.collect(),
				),
			};
			overrides.insert(action.name.to_owned(), value);
		}
		overrides
	}

	/// The first chord bound to `command`, as a label: `G`, `Cmd+N`, `Esc`.
	pub fn chord_label(&self, command: &Command) -> Option<String> {
		let action = ACTIONS.iter().find(|action| action.command == *command)?;
		let (chord, _) = self.bindings.iter().find(|(_, name)| *name == action.name)?;
		Some(chord.label())
	}

	/// Every action that has a chord, in table order, with a readable title for the help menu.
	pub fn shortcuts(&self) -> Vec<ShortcutRow> {
		ACTIONS
			.iter()
			.filter_map(|action| {
				let (chord, _) = self.bindings.iter().find(|(_, name)| *name == action.name)?;
				Some(ShortcutRow {
					action: action.name,
					title: readable(action.name),
					chord: chord.to_string(),
					command: action.command.clone(),
				})
			})
			.collect()
	}

	/// The defaults with each action in `overrides` rebound to its chords (one string or a list;
	/// an empty list unbinds). An entry that cannot be applied is reported and leaves that action's
	/// defaults. A chord taken by two actions goes to the one listed later in the table; the
	/// earlier loses just that chord and the clash is reported.
	pub fn with_overrides(overrides: &toml::Table) -> (Keymap, Vec<Problem>) {
		let mut problems = Vec::new();
		let mut wanted: Vec<(&'static str, Vec<Chord>)> = Vec::new();
		for (name, value) in overrides {
			let Some(action) = ACTIONS.iter().find(|action| action.name == name) else {
				problems.push(Problem::UnknownAction(name.clone()));
				continue;
			};
			match chords_of(name, value) {
				Ok(chords) => wanted.push((action.name, chords)),
				Err(problem) => problems.push(problem),
			}
		}
		let mut bindings: Vec<(Chord, &'static str)> = Keymap::default()
			.bindings
			.into_iter()
			.filter(|(_, name)| wanted.iter().all(|(rebound, _)| rebound != name))
			.collect();
		for (name, chords) in wanted {
			for chord in chords {
				bind(&mut bindings, chord, name, &mut problems);
			}
		}
		(Keymap { bindings }, problems)
	}
}

fn chords_of(action: &str, value: &toml::Value) -> Result<Vec<Chord>, Problem> {
	let bad_value = || Problem::BadValue {
		action: action.to_owned(),
	};
	let texts: Vec<&str> = match value {
		toml::Value::String(text) => vec![text.as_str()],
		toml::Value::Array(items) => items
			.iter()
			.map(|item| item.as_str().ok_or_else(bad_value))
			.collect::<Result<_, _>>()?,
		_ => return Err(bad_value()),
	};
	texts
		.into_iter()
		.map(|text| {
			text.parse().map_err(|source| Problem::BadChord {
				action: action.to_owned(),
				chord: text.to_owned(),
				source,
			})
		})
		.collect()
}

fn bind(
	bindings: &mut Vec<(Chord, &'static str)>,
	chord: Chord,
	name: &'static str,
	problems: &mut Vec<Problem>,
) {
	if let Some(at) = bindings.iter().position(|(taken, _)| *taken == chord) {
		let (_, loser) = bindings.remove(at);
		if loser != name {
			problems.push(Problem::Conflict {
				chord: chord.to_string(),
				loser,
				winner: name,
			});
		}
	}
	bindings.push((chord, name));
}

#[cfg(test)]
mod tests;
