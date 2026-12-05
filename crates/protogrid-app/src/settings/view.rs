// SPDX-License-Identifier: MPL-2.0
//! The settings window: a modal over the editor with a general page and the keybinding table.

use std::path::Path;

use rune::{El, KeyEvent, TextEdit, Tx, col, el, row, text};

use crate::app::{State, key_of};
use crate::input::{Key, Mods};
use crate::keymap::{self, ACTIONS, Action, Chord};
use crate::ui::{self, colors, radius};

/// How wide and tall the settings window is, and how tall its scrolling table is.
const WINDOW_W: f32 = 680.0;
const WINDOW_H: f32 = 520.0;
const TABLE_H: f32 = 360.0;

/// The settings window's open state, its active page, and the chord capture in flight.
pub struct Window {
	pub open: bool,
	pub tab: Tab,
	pub search: TextEdit,
	/// The action whose next chord is being captured.
	pub capture: Option<&'static str>,
	/// What the last rebind displaced, or why a save failed.
	pub notice: Option<String>,
}

impl Default for Window {
	fn default() -> Window {
		Window {
			open: false,
			tab: Tab::General,
			search: TextEdit::new(""),
			capture: None,
			notice: None,
		}
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
	General,
	Keybindings,
}

/// The settings window, or an empty element while it is closed.
pub fn view(s: &State) -> El {
	if !s.settings.open {
		return el();
	}
	let window = ui::glass(radius::LG)
		.key("settings-window")
		.role("dialog")
		.label("Settings")
		.w(WINDOW_W)
		.h(WINDOW_H)
		.padding(12.0)
		.gap(8.0)
		.modal(true, |s: &mut State| s.close_settings())
		.on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
			if s.capture_key(ev) {
				true
			} else if matches!(ev.key, rune::Key::Escape) {
				s.close_settings();
				true
			} else {
				false
			}
		})
		.child(header())
		.child(
			row().grow(1.0).min_h(0.0).gap(8.0).child(sidebar(s)).child(
				ui::matte(radius::MD)
					.padding(12.0)
					.gap(8.0)
					.grow(1.0)
					.min_h(0.0)
					.child(body(s)),
			),
		);
	el().key("settings-overlay")
		.absolute(0.0, 0.0)
		.w_full()
		.h_full()
		.center()
		.fill(colors().bg.alpha(0.45))
		.child(window)
}

fn header() -> El {
	row()
		.h(28.0)
		.gap(8.0)
		.center_y()
		.child(ui::title("Settings"))
		.child(ui::spacer())
		.child(ui::button("settings-close", "Close").on_press(|s: &mut State| s.close_settings()))
}

fn sidebar(s: &State) -> El {
	ui::matte(radius::MD)
		.w(160.0)
		.padding(8.0)
		.gap(4.0)
		.child(
			ui::button_state("settings-tab-general", "General", s.settings.tab == Tab::General)
				.w_full()
				.on_press(|s: &mut State| s.settings.tab = Tab::General),
		)
		.child(
			ui::button_state(
				"settings-tab-keybindings",
				"Keybindings",
				s.settings.tab == Tab::Keybindings,
			)
			.w_full()
			.on_press(|s: &mut State| s.settings.tab = Tab::Keybindings),
		)
}

fn body(s: &State) -> El {
	match s.settings.tab {
		Tab::General => general(s),
		Tab::Keybindings => keybindings(s),
	}
}

fn general(s: &State) -> El {
	let settings_path = s.config_dir.as_deref().map(|dir| dir.join("settings.toml"));
	let autosave = s.autosave_path();
	col()
		.key("settings-general")
		.gap(10.0)
		.child(field(
			"Settings file",
			path_text(settings_path.as_deref(), "No config directory"),
		))
		.child(field(
			"Autosave",
			path_text(autosave, "No autosave (the blueprint is in memory)"),
		))
		.child(field(
			"MCP server",
			if s.agent_server() {
				"Running".to_owned()
			} else {
				"Not started".to_owned()
			},
		))
		.child(ui::spacer())
		.child(
			ui::button("settings-reset-all", "Reset all keybindings")
				.help("Restore every action to its default chord")
				.on_press(|s: &mut State| s.reset_bindings()),
		)
}

fn field(label: &str, value: String) -> El {
	col()
		.gap(2.0)
		.child(ui::dim(label))
		.child(text(value).font(ui::LABEL).color(colors().text).wrap_anywhere())
}

fn path_text(path: Option<&Path>, missing: &str) -> String {
	path.map_or_else(|| missing.to_owned(), |path| path.display().to_string())
}

fn keybindings(s: &State) -> El {
	let query = s.settings.search.text.trim().to_lowercase();
	let rows: Vec<El> = ACTIONS
		.iter()
		.filter(|action| matches(action, &query))
		.map(|action| action_row(s, action))
		.collect();
	let mut body = col()
		.key("settings-keybindings")
		.grow(1.0)
		.min_h(0.0)
		.gap(8.0)
		.child(
			ui::framed(
				ui::input(
					&s.settings.search,
					"settings-search",
					"Search keybindings",
					"Filter actions",
				)
				.on_edit(|s: &mut State| &mut s.settings.search)
				.autofocus(),
			)
			.key("settings-search-box")
			.help("Filter the table by action name or title"),
		);
	if let Some(action) = s.settings.capture {
		body = body.child(
			text(format!(
				"Press a key combination for {} — Escape cancels.",
				keymap::action_title(action)
			))
			.key("settings-capture")
			.font(ui::LABEL)
			.color(colors().accent)
			.wrap_anywhere(),
		);
	}
	if let Some(notice) = &s.settings.notice {
		body = body.child(
			text(notice.clone())
				.key("settings-notice")
				.font(ui::LABEL)
				.color(colors().text)
				.wrap_anywhere(),
		);
	}
	if rows.is_empty() {
		body.child(ui::dim("No actions match.").key("settings-empty"))
	} else {
		body.child(
			ui::scroll_list(
				col().key("settings-table-list").gap(2.0).w_full().children(rows),
				TABLE_H,
			)
			.key("settings-table"),
		)
	}
}

fn matches(action: &Action, query: &str) -> bool {
	query.is_empty()
		|| action.name.to_lowercase().contains(query)
		|| keymap::action_title(action.name).to_lowercase().contains(query)
}

fn action_row(s: &State, action: &Action) -> El {
	let name = action.name;
	let capturing = s.settings.capture == Some(name);
	let chord = s.editor.keymap().chord_of(name);
	let chord = match (capturing, chord) {
		(true, _) => ui::dim("Press a chord…"),
		(false, Some(chord)) => ui::key_hint(&chord.label()),
		(false, None) => ui::dim("Unbound"),
	};
	let rebind_title = if capturing { "Cancel" } else { "Rebind" };
	row()
		.key(format!("settings-action-{}", action.name))
		.h(28.0)
		.gap(8.0)
		.center_y()
		.child(ui::label(keymap::action_title(name)).grow(1.0))
		.child(chord)
		.child(
			ui::button(&format!("settings-rebind-{name}"), rebind_title).on_press(move |s: &mut State| {
				if capturing {
					s.cancel_capture();
				} else {
					s.begin_capture(name);
				}
			}),
		)
		.child(
			ui::button(&format!("settings-reset-{name}"), "Reset")
				.on_press(move |s: &mut State| s.reset_binding(name)),
		)
}

impl State {
	pub(crate) fn open_settings(&mut self) {
		self.settings.open = true;
		self.settings.capture = None;
		self.settings.notice = None;
	}

	pub(crate) fn close_settings(&mut self) {
		self.settings.open = false;
		self.settings.capture = None;
	}

	pub(crate) fn begin_capture(&mut self, action: &'static str) {
		self.settings.capture = Some(action);
		self.settings.notice = None;
	}

	pub(crate) fn cancel_capture(&mut self) {
		self.settings.capture = None;
	}

	/// Consumes the next key as the captured chord; true after Escape cancels or a chord applies.
	pub(crate) fn capture_key(&mut self, ev: &KeyEvent) -> bool {
		if self.settings.capture.is_none() {
			return false;
		}
		if matches!(ev.key, rune::Key::Escape) {
			self.cancel_capture();
			return true;
		}
		if let Some((key, mods)) = key_of(ev) {
			self.apply_chord(key, mods);
		}
		true
	}

	pub(crate) fn apply_chord(&mut self, key: Key, mods: Mods) {
		let Some(action) = self.settings.capture.take() else {
			return;
		};
		let chord = Chord::new(key, mods);
		let displaced = self.editor.keymap_mut().rebind(action, chord);
		self.settings.notice = displaced.filter(|other| *other != action).map(|other| {
			format!(
				"{} was moved from {} to {}",
				chord.label(),
				keymap::action_title(other),
				keymap::action_title(action)
			)
		});
		self.save_settings();
	}

	pub(crate) fn reset_binding(&mut self, action: &str) {
		self.editor.keymap_mut().reset(action);
		self.settings.capture = None;
		self.settings.notice = None;
		self.save_settings();
	}

	pub(crate) fn reset_bindings(&mut self) {
		self.editor.keymap_mut().reset_all();
		self.settings.capture = None;
		self.settings.notice = Some("All keybindings were reset to their defaults.".to_owned());
		self.save_settings();
	}

	fn save_settings(&mut self) {
		if let Err(error) = super::save_keymap(self.config_dir.as_deref(), self.editor.keymap()) {
			self.settings.notice = Some(format!("settings not saved: {error}"));
		}
	}
}
