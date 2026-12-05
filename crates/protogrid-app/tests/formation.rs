// SPDX-License-Identifier: MPL-2.0
//! Formation arrays through Rune's real input: the badge a forge's area draws and the card's slot
//! pickers.

use protogrid_app::app::{State, WINDOW, poll, view};
use protogrid_mcp::AgentTools;
use rune::{Env, Key, KeyEvent, Mods, PointerButton, Runtime};
use serde_json::json;

const DT: f64 = 1.0 / 60.0;

/// A runtime with the full palette, pointer clear of the docks.
fn plain_runtime() -> Runtime<State> {
	let mut rt = Runtime::new(State::new(None), view, WINDOW, Env::new(true, 1.0));
	rt.poll = Some(poll);
	rt.frame(0.0);
	rt.pointer_move(700.0, 400.0);
	rt.frame(DT);
	rt
}

fn cmd() -> Mods {
	Mods {
		cmd: true,
		..Mods::default()
	}
}

fn command_key(rt: &mut Runtime<State>, c: char, mods: Mods) {
	rt.key(KeyEvent {
		key: Key::Command(c),
		mods,
	});
	rt.frame(DT);
}

/// The window point at the centre of a tile, under the current camera.
fn at_tile(rt: &Runtime<State>, x: i32, y: i32) -> (f32, f32) {
	let camera = rt.state.editor().camera();
	let world = |tile: i32| tile as f32 * 16.0 + 8.0;
	(
		camera.pan[0] + world(x) * camera.scale,
		camera.pan[1] + world(y) * camera.scale,
	)
}

fn click_at(rt: &mut Runtime<State>, at: (f32, f32), button: PointerButton) {
	rt.pointer_move(at.0, at.1);
	rt.frame(DT);
	rt.button_down(at.0, at.1, button);
	rt.frame(DT);
	rt.button_up(at.0, at.1, button);
	rt.frame(DT);
}

/// The drawn rect `[x, y, w, h]` of the element with `key`, as of the last frame.
fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
	rt.elements()
		.into_iter()
		.find(|element| element.key.as_deref() == Some(key))
		.expect("the element is on screen")
		.rect
}

/// Whether the element with `key` is on screen, as of the last frame.
fn has_element(rt: &Runtime<State>, key: &str) -> bool {
	rt.elements()
		.into_iter()
		.any(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

/// A point over the palette row of `building`, found by its key.
fn palette_row(rt: &Runtime<State>, building: &str) -> (f32, f32) {
	let key = format!("building-{building}");
	(0..WINDOW.1 as i32)
		.step_by(2)
		.map(|y| (100.0, y as f32))
		.find(|&(x, y)| rt.elements_at(x, y).iter().any(|e| e.key() == Some(key.as_str())))
		.expect("palette row is on screen")
}

/// Searches the palette for `query` and places `building` at a tile, as a user would.
fn place_after_search(rt: &mut Runtime<State>, query: &str, building: &str, x: i32, y: i32) {
	command_key(rt, 'k', cmd());
	command_key(rt, 'a', cmd());
	rt.paste(query);
	rt.frame(DT);
	let row = palette_row(rt, building);
	click_at(rt, row, PointerButton::Primary);
	let at = at_tile(rt, x, y);
	click_at(rt, at, PointerButton::Primary);
}

/// The text of every element whose key starts with `prefix`, in draw order.
fn texts_with_prefix(rt: &Runtime<State>, prefix: &str) -> Vec<String> {
	rt.elements()
		.into_iter()
		.filter(|element| element.key.as_deref().is_some_and(|key| key.starts_with(prefix)))
		.filter_map(|element| element.text)
		.collect()
}

/// The first key on screen that starts with `prefix`.
fn key_starting(rt: &Runtime<State>, prefix: &str) -> String {
	rt.elements()
		.into_iter()
		.filter_map(|element| element.key)
		.find(|key| key.starts_with(prefix))
		.expect("an element with the prefix is on screen")
}

/// Feeds the forge's activation pipe from the tile outside its input port.
fn feed_activation(rt: &mut Runtime<State>) {
	let (facility, outside) = {
		let placed = rt
			.state
			.editor()
			.scene()
			.facilities()
			.first()
			.expect("the forge is on the sheet");
		(placed.id, placed.ports[0].outside())
	};
	let agent = AgentTools::new(rt.state.editor().shared().clone());
	agent
		.call(
			"apply_ops",
			json!({"ops": [{
				"op": "draw",
				"sheet": 1,
				"layer": "Pipe",
				"to": {"facility": facility.0, "port": 0},
				"path": [{"x": outside.x, "y": outside.y}],
			}]}),
		)
		.expect("the activation pipe lands");
	rt.frame(DT);
}

#[test]
fn a_fed_forge_of_luminance_projects_an_l1_array_badge() {
	let mut rt = plain_runtime();
	place_after_search(&mut rt, "magic_spawner_1", "magic_spawner_1", 20, 20);
	feed_activation(&mut rt);

	let badge = key_starting(&rt, "array-badge-");
	let text = rt
		.elements()
		.into_iter()
		.find(|element| element.key.as_deref() == Some(badge.as_str()))
		.and_then(|element| element.text);
	assert_eq!(text.as_deref(), Some("L1"));
}

#[test]
fn the_bipolars_second_slot_picker_sets_turbid_and_undo_restores_luminous() {
	let mut rt = plain_runtime();
	place_after_search(&mut rt, "magic_spawner_2", "magic_spawner_2", 20, 20);
	assert_eq!(
		texts_with_prefix(&rt, "array-badge-"),
		["L1 (stopped)", "L1 (stopped)"]
	);

	let [x, y, w, h] = rect_of(&rt, "toolbar-formation-1-open");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "toolbar-formation-1-picker"));
	// Let the open list settle before measuring its rows: a click during the shift lands one row off.
	for _ in 0..30 {
		rt.frame(DT);
	}

	let [x, y, w, h] = rect_of(&rt, "toolbar-formation-1-turbid");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(
		texts_with_prefix(&rt, "array-badge-"),
		["L1 (stopped)", "T1 (stopped)"]
	);

	command_key(&mut rt, 'z', cmd());
	assert_eq!(
		texts_with_prefix(&rt, "array-badge-"),
		["L1 (stopped)", "L1 (stopped)"]
	);
}

#[test]
fn an_array_badge_straddles_the_top_border_of_its_zone() {
	let mut rt = plain_runtime();
	place_after_search(&mut rt, "magic_spawner_1", "magic_spawner_1", 20, 20);
	feed_activation(&mut rt);

	let zone = rect_of(&rt, &key_starting(&rt, "array-zone-"));
	let badge = rect_of(&rt, &key_starting(&rt, "array-badge-"));
	assert!((badge[0] + badge[2] / 2.0 - (zone[0] + zone[2] / 2.0)).abs() < 0.5);
	assert!((badge[1] + badge[3] / 2.0 - zone[1]).abs() < 0.5);
}

#[test]
fn a_forge_without_an_activation_conduit_shows_a_stopped_badge() {
	let mut rt = plain_runtime();
	place_after_search(&mut rt, "magic_spawner_1", "magic_spawner_1", 20, 20);
	assert_eq!(texts_with_prefix(&rt, "array-badge-"), ["L1 (stopped)"]);
}
