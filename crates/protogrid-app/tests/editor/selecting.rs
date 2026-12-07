// SPDX-License-Identifier: MPL-2.0
//! Box and click selection, layer visibility and what a click can pick.

use super::*;

#[test]
fn box_select_replaces_then_shift_adds_then_alt_subtracts() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	place_unit(&mut ed, 30, 10);
	command(&mut ed, Command::Cancel);

	drag(&mut ed, (5, 5), (14, 14), NONE);
	assert_eq!(selected(&ed), [A]);
	drag(&mut ed, (25, 5), (34, 14), SHIFT);
	assert_eq!(selected(&ed), [A, B]);
	drag(&mut ed, (5, 5), (14, 14), ALT);
	assert_eq!(selected(&ed), [B]);
	click(&mut ed, 60, 60, NONE);
	assert_eq!(selected(&ed), []);
}

#[test]
fn a_click_on_one_of_several_selected_facilities_narrows_the_selection() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	place_unit(&mut ed, 20, 10);
	command(&mut ed, Command::SelectAll);
	assert_eq!(selected(&ed), [A, B]);

	click(&mut ed, 20, 10, NONE);
	assert_eq!(selected(&ed), [B]);
}

#[test]
fn right_click_selects_what_is_under_it_and_cancels_an_armed_tool_instead_of_a_menu() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	command(&mut ed, Command::Cancel);
	command(&mut ed, Command::Cancel);

	assert!(ed.secondary_click(px(10, 10)));
	assert_eq!(selected(&ed), [A]);

	command(&mut ed, Command::Arm(building("separating_unit")));
	assert!(!ed.secondary_click(px(10, 10)));
	assert_eq!(
		ed.cues().iter().map(|cue| cue.does.as_str()).collect::<Vec<_>>(),
		["move", "duplicate", "rotate", "remove", "copy"]
	);
}

#[test]
fn a_click_on_a_conduit_selects_it_alone() {
	let mut ed = pump_and_loader();
	connect_pump_to_loader(&mut ed);
	click(&mut ed, 8, 5, CMD);
	assert_eq!(selected(&ed), []);
	assert_eq!(selected_conduits(&ed), [CONDUIT]);
	click(&mut ed, 5, 5, NONE);
	assert_eq!(selected(&ed), [A]);
	assert_eq!(selected_conduits(&ed), []);
}

#[test]
fn a_click_on_a_connected_port_selects_its_facility_instead_of_drawing() {
	let mut ed = pump_and_loader();
	connect_pump_to_loader(&mut ed);
	press(&mut ed, PUMP_PORT, Button::Primary, NONE);
	release(&mut ed);
	assert_eq!(selected(&ed), [A]);
	assert_eq!(selected_conduits(&ed), []);
	assert_eq!(ed.scene().conduits().len(), 1, "no second run is attempted");
}

#[test]
fn shift_adds_and_alt_removes_a_conduit_beside_the_facilities() {
	let mut ed = pump_and_loader();
	connect_pump_to_loader(&mut ed);
	click(&mut ed, 5, 5, NONE);
	click(&mut ed, 8, 5, Mods { shift: true, ..CMD });
	assert_eq!(selected(&ed), [A]);
	assert_eq!(selected_conduits(&ed), [CONDUIT]);
	click(&mut ed, 8, 5, Mods { alt: true, ..CMD });
	assert_eq!(selected(&ed), [A]);
	assert_eq!(selected_conduits(&ed), []);
}

#[test]
fn a_box_takes_the_conduit_tiles_it_touches_not_the_line() {
	let mut ed = pump_and_loader();
	connect_pump_to_loader(&mut ed);
	drag(&mut ed, (8, 4), (9, 6), NONE);
	assert_eq!(selected(&ed), []);
	assert_eq!(selected_conduits(&ed), []);
	assert_eq!(
		selected_tiles(&ed),
		[(CONDUIT, Tile::new(8, 5)), (CONDUIT, Tile::new(9, 5))]
	);
	drag(&mut ed, (4, 3), (13, 7), SHIFT);
	assert_eq!(selected(&ed), [A, B]);
	assert_eq!(selected_conduits(&ed), []);
	assert_eq!(selected_tiles(&ed).len(), 4);
}

#[test]
fn layer_keys_toggle_each_overlay_and_the_four_layers_start_shown() {
	let mut ed = editor();
	let shown = |ed: &Editor| {
		[
			Overlay::Underground,
			Overlay::Belts,
			Overlay::Facilities,
			Overlay::Pipes,
			Overlay::Power,
			Overlay::Warnings,
		]
		.map(|overlay| ed.shows(overlay))
	};
	assert_eq!(shown(&ed), [true, true, true, true, false, false]);
	for c in ['o', 'b', 'm', 'i', 'p', 'w'] {
		key(&mut ed, Key::Char(c), NONE);
	}
	assert_eq!(shown(&ed), [false, false, false, false, true, true]);
	key(&mut ed, Key::Char('p'), NONE);
	assert_eq!(shown(&ed), [false, false, false, false, false, true]);
}

#[test]
fn an_agent_placing_a_unit_on_a_hidden_layer_shows_that_layer() {
	let (mut ed, changes) = editor_with_changes();
	command(&mut ed, Command::Toggle(Overlay::Pipes));
	assert!(!ed.shows(Overlay::Pipes));
	let agent = AgentTools::new(ed.shared().clone());
	let unit = Layer::Pipe.bridge_building().0;
	let place = json!({"ops": [{"op": "place", "sheet": 1, "building": unit, "at": {"x": 30, "y": 30}}]});
	agent.call("apply_ops", place).expect("agent applies");

	let mut state = State::with_editor(ed, changes);
	assert!(state.follow_agents());
	assert!(state.editor().shows(Overlay::Pipes));
}

#[test]
fn a_hidden_layer_cannot_be_picked_so_a_click_falls_through() {
	let mut ed = pump_and_loader();
	connect_pump_to_loader(&mut ed);
	command(&mut ed, Command::Toggle(Overlay::Pipes));
	click(&mut ed, 8, 5, CMD);
	assert_eq!(selected_conduits(&ed), []);
	command(&mut ed, Command::Toggle(Overlay::Pipes));
	click(&mut ed, 8, 5, CMD);
	assert_eq!(selected_conduits(&ed), [CONDUIT]);
	command(&mut ed, Command::Toggle(Overlay::Facilities));
	click(&mut ed, 5, 5, NONE);
	assert_eq!(selected(&ed), []);
	command(&mut ed, Command::Toggle(Overlay::Facilities));
	click(&mut ed, 5, 5, NONE);
	assert_eq!(selected(&ed), [A]);
}

#[test]
fn hiding_underground_hides_the_inlet_and_outlet_units_from_picking() {
	let mut ed = underground_row();
	command(&mut ed, Command::Toggle(Overlay::Underground));
	click(&mut ed, 5, 5, NONE);
	assert_eq!(selected(&ed), []);
	command(&mut ed, Command::Toggle(Overlay::Underground));
	click(&mut ed, 5, 5, NONE);
	assert_eq!(selected(&ed), [LOADER]);
}

#[test]
fn drawing_placing_and_pairing_turn_a_hidden_layer_back_on() {
	let mut ed = editor();
	command(&mut ed, Command::Toggle(Overlay::Belts));
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (6, 3));
	assert!(ed.shows(Overlay::Belts));

	command(&mut ed, Command::Toggle(Overlay::Facilities));
	place_building(&mut ed, "refining_unit", 15, 15);
	assert!(ed.shows(Overlay::Facilities));

	command(&mut ed, Command::Toggle(Overlay::Underground));
	command(&mut ed, Command::ArmPair);
	assert!(ed.shows(Overlay::Underground));
}

#[test]
fn a_click_selects_one_tile_and_delete_leaves_two_dangling_runs() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (7, 3));
	command(&mut ed, Command::Cancel);

	click(&mut ed, 5, 3, NONE);
	assert_eq!(selected_conduits(&ed), []);
	assert_eq!(ed.selected_tiles().collect::<Vec<_>>(), tiles(&[(5, 3)]));

	key(&mut ed, Key::Delete, NONE);
	assert_eq!(ed.scene().conduits().len(), 2);
	assert_eq!(dangling_tiles(&ed), tiles(&[(3, 3), (4, 3), (6, 3), (7, 3)]));

	command(&mut ed, Command::Undo);
	assert_eq!(ed.scene().conduits().len(), 1);
}

#[test]
fn cmd_click_selects_the_whole_line_and_delete_removes_it() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (7, 3));
	command(&mut ed, Command::Cancel);

	click(&mut ed, 5, 3, CMD);
	assert_eq!(selected_conduits(&ed), [ConduitId(2)]);
	key(&mut ed, Key::Delete, NONE);
	assert_eq!(ed.scene().conduits().len(), 0);
}

#[test]
fn a_double_click_on_a_conduit_tile_selects_its_whole_line() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (7, 3));
	command(&mut ed, Command::Cancel);

	double_click(&mut ed, 5, 3, Duration::from_millis(200));
	assert_eq!(ed.selection().parts(), [ConduitPart::Line(ConduitId(2))]);
}

#[test]
fn arrows_hide_with_the_facility_layer() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	assert_eq!(port_arrows(&ed).len(), 6);
	command(&mut ed, Command::Toggle(Overlay::Facilities));
	assert!(port_arrows(&ed).is_empty());
}
