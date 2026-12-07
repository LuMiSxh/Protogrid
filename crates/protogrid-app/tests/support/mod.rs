// SPDX-License-Identifier: MPL-2.0
//! Helpers for the headless Rune test crates. They send input through Rune's real pointer, wheel and
//! key routing, so each one reads like a user's gesture.

#![allow(dead_code, reason = "each test crate uses a different part of this module")]

use protogrid_app::app::{State, WINDOW, poll, view};
use rune::{Env, Key, KeyEvent, Mods, PointerButton, Runtime};

pub const DT: f64 = 1.0 / 60.0;

/// A runtime with the full palette, pointer clear of the docks.
pub fn plain_runtime() -> Runtime<State> {
	let mut rt = Runtime::new(State::new(None), view, WINDOW, Env::new(true, 1.0));
	rt.poll = Some(poll);
	rt.frame(0.0);
	rt.pointer_move(700.0, 400.0);
	rt.frame(DT);
	rt
}

/// A runtime whose palette search, typed after Cmd+K, narrows the list to the two refining units.
pub fn runtime() -> Runtime<State> {
	let mut rt = plain_runtime();
	command_key(&mut rt, 'k', cmd());
	rt.paste("refining_unit_solid");
	rt.frame(DT);
	// Leaving the window and re-entering the pane hands focus back from the search field.
	rt.pointer_leave();
	rt.frame(DT);
	rt.pointer_move(700.0, 400.0);
	rt.frame(DT);
	rt
}

pub fn cmd() -> Mods {
	Mods {
		cmd: true,
		..Mods::default()
	}
}

pub fn command_key(rt: &mut Runtime<State>, c: char, mods: Mods) {
	rt.key(KeyEvent {
		key: Key::Command(c),
		mods,
	});
	rt.frame(DT);
}

/// The window point at the centre of a tile, under the current camera.
pub fn at_tile(rt: &Runtime<State>, x: i32, y: i32) -> (f32, f32) {
	let camera = rt.state.editor().camera();
	let world = |tile: i32| tile as f32 * 16.0 + 8.0;
	(
		camera.pan[0] + world(x) * camera.scale,
		camera.pan[1] + world(y) * camera.scale,
	)
}

pub fn click_at(rt: &mut Runtime<State>, at: (f32, f32), button: PointerButton) {
	rt.pointer_move(at.0, at.1);
	rt.frame(DT);
	rt.button_down(at.0, at.1, button);
	rt.frame(DT);
	rt.button_up(at.0, at.1, button);
	rt.frame(DT);
}

pub fn drag(rt: &mut Runtime<State>, button: PointerButton, from: (f32, f32), to: (f32, f32)) {
	rt.pointer_move(from.0, from.1);
	rt.frame(DT);
	rt.button_down(from.0, from.1, button);
	rt.frame(DT);
	rt.pointer_move((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
	rt.frame(DT);
	rt.pointer_move(to.0, to.1);
	rt.frame(DT);
	rt.button_up(to.0, to.1, button);
	rt.frame(DT);
}

/// The drawn rect `[x, y, w, h]` of the element with `key`, as of the last frame.
pub fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
	rt.elements()
		.into_iter()
		.find(|element| element.key.as_deref() == Some(key))
		.expect("the element is on screen")
		.rect
}

/// Whether the element with `key` is on screen, as of the last frame.
pub fn has_element(rt: &Runtime<State>, key: &str) -> bool {
	rt.elements()
		.into_iter()
		.any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

/// A point over the palette row of `building`, found by its key.
pub fn palette_row(rt: &Runtime<State>, building: &str) -> (f32, f32) {
	let key = format!("building-{building}");
	(0..WINDOW.1 as i32)
		.step_by(2)
		.map(|y| (100.0, y as f32))
		.find(|&(x, y)| rt.elements_at(x, y).iter().any(|e| e.key() == Some(key.as_str())))
		.expect("palette row is on screen")
}

/// Clicks the palette row of `building` found by its key, as a user would.
pub fn arm_from_palette(rt: &mut Runtime<State>, building: &str) {
	let at = palette_row(rt, building);
	click_at(rt, at, PointerButton::Primary);
}

pub fn place(rt: &mut Runtime<State>, building: &str, x: i32, y: i32) {
	arm_from_palette(rt, building);
	let at = at_tile(rt, x, y);
	click_at(rt, at, PointerButton::Primary);
}

pub fn facilities(rt: &Runtime<State>) -> usize {
	rt.state.editor().scene().facilities().len()
}
