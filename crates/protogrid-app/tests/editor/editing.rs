// SPDX-License-Identifier: MPL-2.0
//! Moving, rotating, copying, cutting, deleting, undo and redo.

use super::*;

#[test]
fn duplicate_pastes_the_selection_and_leaves_the_clipboard_alone() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	place_unit(&mut ed, 30, 10);
	click(&mut ed, 10, 10, NONE);
	key(&mut ed, Key::Char('c'), CMD);
	click(&mut ed, 30, 10, NONE);

	key(&mut ed, Key::Char('d'), CMD);
	hover(&mut ed, 20, 20);
	assert_eq!(ghost_rects(&ed), Some(vec![tile_rect(19, 19, 3, 3)]));
	press(&mut ed, px(20, 20), Button::Primary, NONE);
	release(&mut ed);
	assert_eq!(paste_of(&ed), (Tile::new(29, 9), -10, 10));

	key(&mut ed, Key::Char('v'), CMD);
	click(&mut ed, 50, 50, NONE);
	assert_eq!(paste_of(&ed), (Tile::new(9, 9), 40, 40));
}

#[test]
fn duplicate_without_a_copy_leaves_paste_empty() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	command(&mut ed, Command::Duplicate);
	hover(&mut ed, 20, 20);
	assert!(ed.ghost().is_some());
	key(&mut ed, Key::Escape, NONE);

	command(&mut ed, Command::Paste);
	assert_eq!(ed.ghost(), None);
	assert_eq!(ed.error(), Some("Nothing to paste: copy something first."));
}

#[test]
fn undo_during_a_drag_ends_it_without_moving_deleted_facilities() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	hover(&mut ed, 10, 10);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	hover(&mut ed, 15, 10);
	assert!(ed.ghost().is_some());

	key(&mut ed, Key::Char('z'), CMD);
	assert_eq!(facility_count(&ed), 0);
	assert_eq!(ed.ghost(), None);
	let entries = journal_len(&ed);
	release(&mut ed);
	assert_eq!((journal_len(&ed), ed.error()), (entries, None));
}

#[test]
fn dragging_a_facility_previews_then_emits_one_move() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);

	hover(&mut ed, 10, 10);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	hover(&mut ed, 13, 12);
	assert_eq!(
		ed.ghost(),
		Some(&Ghost {
			shown: vec![furnace(tile_rect(12, 11, 3, 3))],
			valid: true,
			conduits: Vec::new(),
			connections: Vec::new(),
		})
	);
	assert_eq!(journal_len(&ed), 1);
	release(&mut ed);

	assert_eq!(
		last_op(&ed),
		Some(Op::Move {
			facilities: vec![A],
			dx: 3,
			dy: 2
		})
	);
	assert_eq!(ed.scene().facility_at(Tile::new(13, 12)), Some(A));
	assert_eq!(ed.ghost(), None);
}

#[test]
fn a_rejected_move_snaps_back_with_the_error_in_the_status() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	place_unit(&mut ed, 14, 10);

	hover(&mut ed, 10, 10);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	hover(&mut ed, 12, 10);
	assert_eq!(ed.ghost().map(|g| g.valid), Some(false));
	release(&mut ed);

	assert!(
		ed.error().is_some_and(|e| e.contains("overlap")),
		"{:?}",
		ed.error()
	);
	assert_eq!(journal_len(&ed), 2);
	assert_eq!(ed.scene().facility_at(Tile::new(10, 10)), Some(A));
}

#[test]
fn escape_cancels_a_drag_without_an_op() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	hover(&mut ed, 10, 10);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	hover(&mut ed, 20, 10);
	key(&mut ed, Key::Escape, NONE);
	release(&mut ed);

	assert_eq!(journal_len(&ed), 1);
	assert_eq!(ed.ghost(), None);
	assert_eq!(selected(&ed), [A]);
}

#[test]
fn alt_drag_duplicates_with_one_paste_and_selects_the_copy() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);

	drag(&mut ed, (10, 10), (14, 10), ALT);

	let original = Facility {
		building: building("refining_unit_solid"),
		at: Tile::new(9, 9),
		rotation: Rotation::Deg0,
		recipe: None,
		extra_recipes: Vec::new(),
		settings: Settings::default(),
	};
	assert_eq!(
		last_op(&ed),
		Some(Op::Paste {
			sheet: SHEET,
			dx: 4,
			dy: 0,
			clip: Clip {
				facilities: vec![original],
				conduits: vec![],
				undergrounds: vec![],
				..Clip::default()
			},
		})
	);
	assert_eq!(facility_count(&ed), 2);
	assert_eq!(selected(&ed), [B]);
}

#[test]
fn copy_then_paste_shows_a_ghost_until_the_click_and_undo_redo_walk_history() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	key(&mut ed, Key::Char('c'), CMD);
	key(&mut ed, Key::Char('v'), CMD);
	hover(&mut ed, 20, 20);
	assert_eq!(
		ed.ghost(),
		Some(&Ghost {
			shown: vec![furnace(tile_rect(19, 19, 3, 3))],
			valid: true,
			conduits: Vec::new(),
			connections: Vec::new(),
		})
	);
	assert_eq!(facility_count(&ed), 1);

	press(&mut ed, px(20, 20), Button::Primary, NONE);
	release(&mut ed);
	assert!(matches!(last_op(&ed), Some(Op::Paste { dx: 10, dy: 10, .. })));
	assert_eq!(facility_count(&ed), 2);
	assert_eq!(ed.ghost(), None);

	key(&mut ed, Key::Char('z'), CMD);
	assert_eq!(facility_count(&ed), 1);
	assert_eq!(selected(&ed), []);
	key(&mut ed, Key::Char('z'), Mods { shift: true, ..CMD });
	assert_eq!(facility_count(&ed), 2);
}

#[test]
fn a_pipe_over_a_belt_port_takes_one_click_and_the_port_behind_it_takes_two() {
	let mut ed = editor();
	place_building(&mut ed, "item_control_port", 6, 5);
	command(&mut ed, Command::ArmDraw(Layer::Pipe));
	draw_run(&mut ed, (3, 5), (9, 5));
	command(&mut ed, Command::Cancel);
	assert_eq!(conduit_paths(&ed).len(), 1);
	assert!(
		conduit_paths(&ed)[0].contains(&Tile::new(6, 5)),
		"{:?}",
		conduit_paths(&ed)
	);

	click(&mut ed, 6, 5, NONE);
	assert_eq!(selected_tiles(&ed), [(ConduitId(3), Tile::new(6, 5))]);
	assert!(selected(&ed).is_empty());

	double_click(&mut ed, 6, 5, Duration::from_millis(120));
	assert_eq!(selected(&ed), [A]);
}

#[test]
fn a_unit_in_front_of_an_output_marks_the_join_green_for_a_moment() {
	let mut ed = editor();
	place_building(&mut ed, "shredding_unit", 10, 10);
	let join = [Tile::new(10, 11), Tile::new(10, 12)];

	command(&mut ed, Command::Arm(building("splitter")));
	hover(&mut ed, 10, 12);
	assert_eq!(ed.ghost_connection_tiles(), join);

	click(&mut ed, 10, 12, NONE);
	assert!(ed.connection_flash_active());
	assert_eq!(ed.connection_tiles(), join);
	ed.advance_connections(1.0);
	assert!(!ed.connection_flash_active());
}

#[test]
fn a_pasted_pipe_marks_and_wires_the_port_it_lands_on() {
	let mut ed = editor();
	place_building(&mut ed, "spawner", 2, 8);
	place_building(&mut ed, "pipe_splitter", 10, 10);
	command(&mut ed, Command::ArmDraw(Layer::Pipe));
	draw_run(&mut ed, (2, 9), (2, 10));
	command(&mut ed, Command::Cancel);

	click(&mut ed, 2, 8, NONE);
	click(&mut ed, 2, 10, SHIFT);
	key(&mut ed, Key::Char('c'), CMD);
	key(&mut ed, Key::Char('v'), CMD);
	hover(&mut ed, 10, 7);
	assert!(
		ed.ghost_connection_tiles().contains(&Tile::new(10, 9)),
		"the splitter's input tile is marked"
	);

	press(&mut ed, px(10, 7), Button::Primary, NONE);
	release(&mut ed);
	let splitter = ed.scene().facility_at(Tile::new(10, 10)).expect("the splitter");
	let session = ed.session();
	let sheet = session.blueprint().sheet(ed.sheet()).expect("sheet");
	assert!(
		sheet.conduits.values().any(|run| run.to
			== Some(PortRef {
				facility: splitter,
				port: 0
			})),
		"the pasted pipe is wired to the splitter input"
	);
}

#[test]
fn moving_a_free_belt_between_two_ports_wires_both_ends() {
	let mut ed = editor();
	place_building(&mut ed, "spawner", 2, 6);
	place_building(&mut ed, "item_control_port", 10, 7);
	command(&mut ed, Command::ArmDraw(Layer::Belt));
	draw_run(&mut ed, (3, 10), (10, 10));
	command(&mut ed, Command::Cancel);
	click(&mut ed, 6, 10, CMD);

	hover(&mut ed, 6, 10);
	press(&mut ed, px(6, 10), Button::Primary, NONE);
	hover(&mut ed, 6, 6);
	let connections = ed.ghost_connection_tiles();
	assert!(
		connections.contains(&Tile::new(3, 6)) && connections.contains(&Tile::new(10, 6)),
		"both ports are marked: {connections:?}"
	);
	release(&mut ed);

	let spawner = ed.scene().facility_at(Tile::new(2, 6)).expect("the spawner");
	let conditioner = ed.scene().facility_at(Tile::new(10, 7)).expect("the conditioner");
	let session = ed.session();
	let sheet = session.blueprint().sheet(ed.sheet()).expect("sheet");
	assert!(
		sheet.conduits.values().any(|run| run.from
			== Some(PortRef {
				facility: spawner,
				port: 0
			})
			&& run.to
				== Some(PortRef {
					facility: conditioner,
					port: 0
				})),
		"the moved belt connects both ends"
	);
}

#[test]
fn rotating_a_paste_turns_the_ghost_and_not_the_copied_facility() {
	let mut ed = editor();
	place_building(&mut ed, "depot_unloader", 10, 10);
	key(&mut ed, Key::Char('c'), CMD);
	key(&mut ed, Key::Char('v'), CMD);
	hover(&mut ed, 20, 20);
	assert_eq!(
		ghost_rects(&ed),
		Some(vec![tile_rect(19, 22, 3, 1), tile_rect(18, 18, 4, 4)])
	);

	key(&mut ed, Key::Char('r'), NONE);
	assert_eq!(
		ghost_rects(&ed),
		Some(vec![tile_rect(18, 19, 1, 3), tile_rect(19, 18, 4, 4)])
	);
	let source = &ed.scene().facilities()[0];
	assert_eq!(
		(source.rect, source.rotation),
		(tile_rect(9, 10, 3, 1), Rotation::Deg0)
	);

	press(&mut ed, px(20, 20), Button::Primary, NONE);
	release(&mut ed);
	let Some(Op::Paste { clip, .. }) = last_op(&ed) else {
		panic!("expected a paste, got {:?}", last_op(&ed));
	};
	assert_eq!(clip.facilities[0].rotation, Rotation::Deg90);
}

#[test]
fn a_paste_ghosts_the_copied_belts_and_pipes_with_the_facilities() {
	let mut ed = editor();
	place_building(&mut ed, "depot_unloader", 5, 5);
	place_building(&mut ed, "depot_loader", 5, 11);
	command(&mut ed, Command::ArmDraw(Layer::Belt));
	press(&mut ed, [88.0, 94.0], Button::Primary, NONE);
	hover(&mut ed, 5, 11);
	release(&mut ed);
	command(&mut ed, Command::Cancel);

	command(&mut ed, Command::SelectAll);
	key(&mut ed, Key::Char('c'), CMD);
	key(&mut ed, Key::Char('v'), CMD);
	hover(&mut ed, 20, 20);
	let ghost = ed.ghost().expect("a paste ghost");
	assert_eq!(ghost.conduits.len(), 1);
	assert_eq!(ghost.conduits[0].layer, Layer::Belt);
	let along: Vec<(i32, i32)> = ghost.conduits[0]
		.points
		.iter()
		.map(|&[x, y]| ((x / 16.0) as i32, (y / 16.0) as i32))
		.collect();
	assert_eq!(
		along,
		[
			(20, 17),
			(20, 18),
			(20, 19),
			(20, 20),
			(20, 21),
			(20, 22),
			(20, 23)
		]
	);
}

#[test]
fn cut_removes_and_paste_restores() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	key(&mut ed, Key::Char('x'), CMD);
	assert_eq!(
		last_op(&ed),
		Some(Op::Delete {
			facilities: vec![A],
			conduits: Vec::new()
		})
	);
	assert_eq!(facility_count(&ed), 0);

	key(&mut ed, Key::Char('v'), CMD);
	click(&mut ed, 10, 10, NONE);
	assert_eq!(facility_count(&ed), 1);
	assert_eq!(ed.scene().facility_at(Tile::new(10, 10)), Some(B));
}

#[test]
fn delete_and_select_all() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	place_unit(&mut ed, 20, 10);
	key(&mut ed, Key::Char('a'), CMD);
	assert_eq!(selected(&ed), [A, B]);
	key(&mut ed, Key::Delete, NONE);
	assert_eq!(
		last_op(&ed),
		Some(Op::Delete {
			facilities: vec![A, B],
			conduits: Vec::new()
		})
	);
	assert_eq!((facility_count(&ed), selected(&ed)), (0, vec![]));
}

#[test]
fn r_rotates_the_selection_one_op_per_gesture() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	key(&mut ed, Key::Char('r'), NONE);
	assert_eq!(
		last_op(&ed),
		Some(Op::Rotate {
			facility: A,
			rotation: Rotation::Deg90
		})
	);

	place_unit(&mut ed, 20, 10);
	key(&mut ed, Key::Char('a'), CMD);
	key(&mut ed, Key::Char('r'), NONE);
	assert_eq!(
		last_op(&ed),
		Some(Op::Batch {
			ops: vec![
				Op::Rotate {
					facility: A,
					rotation: Rotation::Deg180
				},
				Op::Rotate {
					facility: B,
					rotation: Rotation::Deg90
				},
			]
		})
	);
}

#[test]
fn rotating_a_facility_mid_drag_turns_it_and_the_drop_applies_both_in_one_step() {
	let mut ed = editor();
	place_building(&mut ed, "separating_unit", 10, 10);
	hover(&mut ed, 10, 10);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	hover(&mut ed, 13, 10);
	key(&mut ed, Key::Char('r'), NONE);
	hover(&mut ed, 14, 10);
	assert_eq!(ghost_rects(&ed), Some(vec![tile_rect(11, 8, 4, 6)]));

	let entries = journal_len(&ed);
	release(&mut ed);
	assert_eq!(
		last_op(&ed),
		Some(Op::Batch {
			ops: vec![
				Op::Move {
					facilities: vec![A],
					dx: 4,
					dy: 0
				},
				Op::Rotate {
					facility: A,
					rotation: Rotation::Deg90
				},
			]
		})
	);
	assert_eq!(journal_len(&ed), entries + 1);
	assert_eq!(ed.scene().facility_at(Tile::new(11, 8)), Some(A));
	assert_eq!(
		ed.scene().get(A).map(|facility| facility.rotation),
		Some(Rotation::Deg90)
	);
}

#[test]
fn history_errors_reach_the_status_instead_of_panicking() {
	let mut ed = editor();
	key(&mut ed, Key::Char('z'), CMD);
	assert_eq!(ed.error(), Some("nothing to undo"));
	command(&mut ed, Command::Paste);
	assert_eq!(ed.error(), Some("Nothing to paste: copy something first."));
}

#[test]
fn escape_backs_out_one_level_at_a_time() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	command(&mut ed, Command::Arm(building("separating_unit")));
	hover(&mut ed, 30, 30);
	assert!(ed.ghost().is_some());

	key(&mut ed, Key::Escape, NONE);
	assert_eq!((ed.ghost(), selected(&ed)), (None, vec![A]));
	key(&mut ed, Key::Escape, NONE);
	assert_eq!(selected(&ed), []);
}

#[test]
fn box_selected_belt_tiles_move_and_delete_alone() {
	let mut ed = editor();
	command(&mut ed, Command::ArmDraw(Layer::Belt));
	press(&mut ed, px(20, 20), Button::Primary, NONE);
	hover(&mut ed, 25, 20);
	release(&mut ed);
	command(&mut ed, Command::Cancel);
	let belt = ConduitId(2);
	drag(&mut ed, (20, 19), (22, 21), NONE);
	assert_eq!(
		selected_tiles(&ed),
		[
			(belt, Tile::new(20, 20)),
			(belt, Tile::new(21, 20)),
			(belt, Tile::new(22, 20))
		]
	);
	drag(&mut ed, (21, 20), (21, 23), NONE);
	let moved: Vec<Tile> = ed
		.scene()
		.conduits()
		.iter()
		.flat_map(|run| run.tiles.clone())
		.collect();
	assert_eq!(moved.len(), 6);
	assert!(moved.contains(&Tile::new(21, 23)) && !moved.contains(&Tile::new(21, 20)));
	let drawn = |ed: &Editor| -> Vec<Vec<Tile>> {
		let mut runs: Vec<Vec<Tile>> = ed
			.scene()
			.conduits()
			.iter()
			.map(|run| run.tiles.clone())
			.collect();
		runs.sort();
		runs
	};
	assert_eq!(
		drawn(&ed),
		[
			tiles(&[(20, 23), (21, 23), (22, 23)]),
			tiles(&[(23, 20), (24, 20), (25, 20)])
		]
	);
	assert!(
		ed.scene()
			.conduits()
			.iter()
			.all(|run| !pieces(&run.points).is_empty())
	);
	command(&mut ed, Command::Undo);
	assert_eq!(
		drawn(&ed),
		[tiles(&[
			(20, 20),
			(21, 20),
			(22, 20),
			(23, 20),
			(24, 20),
			(25, 20)
		])]
	);
	drag(&mut ed, (20, 19), (22, 21), NONE);
	key(&mut ed, Key::Delete, NONE);
	assert_eq!(
		last_op(&ed),
		Some(Op::CutTiles {
			conduit: belt,
			tiles: tiles(&[(20, 20), (21, 20), (22, 20)]),
		})
	);
	assert_eq!(
		ed.scene()
			.conduits()
			.iter()
			.map(|run| run.tiles.len())
			.sum::<usize>(),
		3
	);
}

#[test]
fn delete_removes_selected_facilities_and_conduits_in_one_undo_step() {
	let mut ed = pump_and_loader();
	connect_pump_to_loader(&mut ed);
	click(&mut ed, 5, 5, NONE);
	click(&mut ed, 8, 5, Mods { shift: true, ..CMD });
	key(&mut ed, Key::Delete, NONE);
	assert_eq!(
		last_op(&ed),
		Some(Op::Batch {
			ops: vec![
				Op::Disconnect { conduit: CONDUIT },
				Op::Delete {
					facilities: vec![A],
					conduits: Vec::new()
				}
			],
		})
	);
	assert_eq!(journal_len(&ed), 4);
	assert_eq!(facility_count(&ed), 1);
	assert_eq!(ed.scene().conduits().len(), 0);
	command(&mut ed, Command::Undo);
	assert_eq!(journal_len(&ed), 3);
	assert_eq!(facility_count(&ed), 2);
	assert_eq!(ed.scene().conduits().len(), 1);
}

#[test]
fn dragging_a_selected_tile_moves_just_that_tile() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (7, 3));
	command(&mut ed, Command::Cancel);

	click(&mut ed, 5, 3, NONE);
	hover(&mut ed, 5, 3);
	press(&mut ed, px(5, 3), Button::Primary, NONE);
	hover(&mut ed, 5, 8);
	release(&mut ed);
	let runs: Vec<Vec<Tile>> = ed
		.scene()
		.conduits()
		.iter()
		.map(|run| run.tiles.clone())
		.collect();
	assert_eq!(runs.len(), 3);
	assert!(runs.contains(&tiles(&[(5, 8)])));
}
