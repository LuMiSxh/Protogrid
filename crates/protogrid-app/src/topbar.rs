// SPDX-License-Identifier: MPL-2.0
//! The thin strip along the top of the window, over the canvas: the file name with its dirty marker,
//! the sheet tabs, the overlay toggles, Share and Import, and the agent indicator.

use rune::tok::type_;
use rune::{El, Tx, el, row, text};

use crate::app::State;
use crate::input::{Command, Event};
use crate::sheets;
use crate::ui::icons;
use crate::ui::{self, colors};

pub const HEIGHT: f32 = 32.0;
/// The room the macOS traffic lights take at the left of the strip.
const TRAFFIC_LIGHTS: f32 = 80.0;

pub fn view(s: &State) -> El {
	row()
		.key("topbar")
		.pin(Some(0.0), Some(0.0), Some(0.0), None)
		.h(HEIGHT)
		.pl(TRAFFIC_LIGHTS)
		.pr(8.0)
		.gap(4.0)
		.center_y()
		.fill(colors().panel)
		.border_sides([0.0, 0.0, 1.0, 0.0], colors().line)
		.child(
			text(s.title())
				.key("file-title")
				.font(type_::TITLE)
				.color(colors().text),
		)
		.child(sheets::tabs(s))
		.child(history(s))
		.child(
			ui::button("search-open", "Search ⌘K")
				.on_press_tx(|s: &mut State, tx: &mut Tx| s.open_search(tx)),
		)
		.child(ui::spacer())
		.child(simulate(s))
		.child(el().w(1.0).h(16.0).fill(colors().line))
		.children(open(s))
		.child(ui::button("share-open", "Share").on_press(|s: &mut State| s.open_share()))
		.child(ui::button("export-open", "Export").on_press(|s: &mut State| s.open_export()))
		.child(ui::button("import-open", "Import").on_press(|s: &mut State| s.open_import()))
		.children(agent(s))
}

/// The Open button, which the browser build leaves out: a tab has no files to open.
fn open(s: &State) -> Option<El> {
	let _ = s;
	#[cfg(target_arch = "wasm32")]
	{
		None
	}
	#[cfg(not(target_arch = "wasm32"))]
	{
		Some(ui::button("open-menu", "Open").on_press_tx(|s: &mut State, tx: &mut Tx| s.open_menu(tx)))
	}
}

/// The undo and redo buttons: dim and inert while the history has nothing for them.
fn history(s: &State) -> El {
	let can_undo = s.editor.can_undo();
	let can_redo = s.editor.can_redo();
	let undo = ui::icon_button("undo", "Undo", &icons::UNDO_2, can_undo);
	let undo = if can_undo {
		undo.on_press(|s: &mut State| {
			s.editor.handle(Event::Command(Command::Undo));
		})
	} else {
		undo
	};
	let redo = ui::icon_button("redo", "Redo", &icons::REDO_2, can_redo);
	let redo = if can_redo {
		redo.on_press(|s: &mut State| {
			s.editor.handle(Event::Command(Command::Redo));
		})
	} else {
		redo
	};
	row().key("history").gap(2.0).child(undo).child(redo)
}

/// The switch of Simulate mode: facilities take the tint of their status, sources get rate editors,
/// and the tick controls float under the top bar.
fn simulate(s: &State) -> El {
	row().key("simulate").gap(4.0).center_y().child(
		ui::toggle_accent("simulate-toggle", "Simulate", s.editor.ticks().is_some()).on_press(
			|s: &mut State| {
				s.editor.handle(Event::Command(Command::ToggleSimulate));
			},
		),
	)
}

/// The agent line, the app's signature: a small instrument lamp and its state, pressed to switch
/// follow mode. The lamp is red while the MCP server an agent connects to is not running, snow-white
/// while one is connected, and the accent while the camera follows the agent's edits.
/// The agent line; the browser build has no MCP server to show.
fn agent(s: &State) -> Option<El> {
	#[cfg(target_arch = "wasm32")]
	{
		let _ = s;
		None
	}
	#[cfg(not(target_arch = "wasm32"))]
	{
		Some(agent_card(s))
	}
}

#[cfg(not(target_arch = "wasm32"))]
fn agent_card(s: &State) -> El {
	let c = colors();
	let (lamp, caption) = match (s.agent_server(), s.editor.following()) {
		(true, true) => (c.accent, "Follow"),
		(true, false) => (c.text, "Agent"),
		(false, _) => (c.danger, "Agent off"),
	};
	row()
		.key("agent")
		.h(24.0)
		.px(8.0)
		.gap(8.0)
		.center_y()
		.hover_fill(c.raised)
		.on_press(|s: &mut State| {
			s.editor.handle(Event::Command(Command::ToggleFollow));
		})
		.child(el().w(8.0).h(8.0).fill(lamp).border(1.0, c.line))
		.child(ui::dim(caption))
}
