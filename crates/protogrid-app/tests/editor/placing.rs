// SPDX-License-Identifier: MPL-2.0
//! Arming a tool, rotating the ghost and placing a building.

use super::*;

#[test]
fn arming_from_the_palette_again_resets_the_rotation() {
	let mut ed = editor();
	command(&mut ed, Command::Arm(building("separating_unit")));
	hover(&mut ed, 10, 10);
	key(&mut ed, Key::Char('r'), NONE);
	assert_eq!(ghost_rects(&ed), Some(vec![tile_rect(8, 7, 4, 6)]));

	command(&mut ed, Command::Arm(building("separating_unit")));
	assert_eq!(ghost_rects(&ed), Some(vec![tile_rect(7, 8, 6, 4)]));
}

#[test]
fn q_pipettes_the_hovered_facility_with_its_recipe() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	command(
		&mut ed,
		Command::SetRecipe {
			facility: A,
			recipe: recipe(POWDER),
		},
	);

	hover(&mut ed, 10, 10);
	key(&mut ed, Key::Char('q'), NONE);
	assert_eq!(
		ed.ghost().expect("the pipette armed the place tool").shown[0].building,
		building(OVEN)
	);

	click(&mut ed, 20, 20, NONE);
	match last_op(&ed) {
		Some(Op::Place {
			building: placed,
			rotation,
			recipe: carried,
			..
		}) => {
			assert_eq!(placed, building(OVEN));
			assert_eq!(rotation, Rotation::Deg0);
			assert_eq!(carried, recipe(POWDER));
		}
		other => panic!("expected a placement, got {other:?}"),
	}
}

#[test]
fn arming_from_the_palette_after_a_pipette_drops_the_carried_recipe() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	command(
		&mut ed,
		Command::SetRecipe {
			facility: A,
			recipe: recipe(POWDER),
		},
	);
	hover(&mut ed, 10, 10);
	key(&mut ed, Key::Char('q'), NONE);

	command(&mut ed, Command::Arm(building(OVEN)));
	click(&mut ed, 20, 20, NONE);
	match last_op(&ed) {
		Some(Op::Place { recipe, .. }) => assert_eq!(recipe, None),
		other => panic!("expected a placement, got {other:?}"),
	}
}

#[test]
fn a_second_button_during_a_drag_is_ignored() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	hover(&mut ed, 10, 10);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	hover(&mut ed, 13, 10);
	press(&mut ed, px(13, 10), Button::Secondary, NONE);
	assert_eq!(ed.pointer(), Pointer::Default);
	assert_eq!(ghost_rects(&ed), Some(vec![tile_rect(12, 9, 3, 3)]));

	release(&mut ed);
	let moved = Op::Move {
		facilities: vec![A],
		dx: 3,
		dy: 0,
	};
	assert_eq!(last_op(&ed), Some(moved));
}

#[test]
fn panning_the_wheel_during_a_drag_moves_the_ghost_with_the_pointer() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	hover(&mut ed, 10, 10);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	hover(&mut ed, 13, 10);

	ed.handle(Event::Wheel {
		at: px(13, 10),
		delta: [32.0, 0.0],
		precise: true,
		zoom: false,
	});
	assert_eq!(ghost_rects(&ed), Some(vec![tile_rect(10, 9, 3, 3)]));
	release(&mut ed);
	let moved = Op::Move {
		facilities: vec![A],
		dx: 1,
		dy: 0,
	};
	assert_eq!(last_op(&ed), Some(moved));
}

#[test]
fn losing_focus_releases_the_held_space_key() {
	let mut ed = editor();
	key(&mut ed, Key::Space, NONE);
	assert_eq!(ed.pointer(), Pointer::Grab);
	ed.handle(Event::FocusLost);
	assert_eq!(ed.pointer(), Pointer::Default);
}

#[test]
fn clicking_with_a_building_armed_places_it_centred_on_the_cursor_and_disarms() {
	let mut ed = editor();
	command(&mut ed, Command::Arm(building("refining_unit_solid")));
	hover(&mut ed, 10, 10);
	assert_eq!(
		ed.ghost(),
		Some(&Ghost {
			shown: vec![furnace(tile_rect(9, 9, 3, 3))],
			valid: true,
			conduits: Vec::new(),
			connections: Vec::new(),
		})
	);

	press(&mut ed, px(10, 10), Button::Primary, NONE);
	release(&mut ed);

	assert_eq!(
		last_op(&ed),
		Some(Op::Place {
			sheet: SHEET,
			building: building("refining_unit_solid"),
			at: Tile::new(9, 9),
			rotation: Rotation::Deg0,
			recipe: None,
		})
	);
	assert_eq!(selected(&ed), [A]);
	assert_eq!(ed.ghost(), None);
	assert_eq!(ed.scene().facility_at(Tile::new(11, 11)), Some(A));
	assert_eq!(ed.scene().facility_at(Tile::new(12, 11)), None);
}

#[test]
fn r_turns_the_ghost_and_shift_keeps_it_armed() {
	let mut ed = editor();
	command(&mut ed, Command::Arm(building("separating_unit")));
	hover(&mut ed, 10, 10);
	assert_eq!(ghost_rects(&ed), Some(vec![tile_rect(7, 8, 6, 4)]));

	key(&mut ed, Key::Char('r'), NONE);
	assert_eq!(ghost_rects(&ed), Some(vec![tile_rect(8, 7, 4, 6)]));

	click(&mut ed, 10, 10, SHIFT);
	assert_eq!(
		last_op(&ed),
		Some(Op::Place {
			sheet: SHEET,
			building: building("separating_unit"),
			at: Tile::new(8, 7),
			rotation: Rotation::Deg90,
			recipe: None,
		})
	);
	// Still armed, and the spot is taken now.
	assert_eq!(ed.ghost().map(|g| g.valid), Some(false));
}

#[test]
fn a_rejected_placement_shows_the_error_and_keeps_the_tool_armed() {
	let mut ed = editor();
	command(&mut ed, Command::Arm(building("refining_unit_solid")));
	hover(&mut ed, 0, 0);
	assert_eq!(ed.ghost().map(|g| g.valid), Some(false));

	press(&mut ed, px(0, 0), Button::Primary, NONE);
	release(&mut ed);

	assert!(
		ed.error()
			.is_some_and(|e| e.ends_with("is outside sheet SheetId(1)")),
		"{:?}",
		ed.error()
	);
	assert_eq!(journal_len(&ed), 0);
	assert!(ed.ghost().is_some());
}

#[test]
fn the_placement_ghost_marks_the_ports_it_would_take() {
	let mut ed = editor();
	command(&mut ed, Command::Arm(building("refining_unit_solid")));
	hover(&mut ed, 10, 10);
	assert!(port_arrows(&ed).is_empty());
	let tiles: Vec<_> = ed
		.ghost_ports()
		.into_iter()
		.map(PortArrow::of)
		.map(|arrow| arrow.tile)
		.collect();
	assert_eq!(
		tiles,
		[
			Tile::new(9, 8),
			Tile::new(10, 8),
			Tile::new(11, 8),
			Tile::new(9, 12),
			Tile::new(10, 12),
			Tile::new(11, 12),
		]
	);
}
