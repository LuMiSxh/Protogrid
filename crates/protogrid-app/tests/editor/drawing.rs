// SPDX-License-Identifier: MPL-2.0
//! Drawing conduits: ports, pins, bridges, splitters, extensions and merges.

use super::*;

#[test]
fn dragging_from_a_port_to_a_port_commits_one_routed_conduit() {
	let mut ed = pump_and_loader();
	press(&mut ed, PUMP_PORT, Button::Primary, NONE);
	hover(&mut ed, 9, 5);
	let open = ed.preview().expect("a draft follows the cursor");
	assert_eq!(open.layer, Layer::Pipe);
	assert_eq!(open.tiles, tiles(&[(7, 5), (8, 5), (9, 5)]));
	assert_eq!(open.verdict, Verdict::Open);
	assert_eq!(
		ed.preview_points(),
		centres(&[(6, 5), (7, 5), (8, 5), (9, 5)]).as_slice(),
		"the ghost reaches back into the pump's port tile"
	);

	hover(&mut ed, 11, 5);
	let over_port = ed.preview().expect("still drafting");
	assert_eq!(over_port.tiles, tiles(&[(7, 5), (8, 5), (9, 5), (10, 5)]));
	assert_eq!(over_port.verdict, Verdict::Valid);
	assert_eq!(
		ed.preview_points(),
		centres(&[(6, 5), (7, 5), (8, 5), (9, 5), (10, 5), (11, 5)]).as_slice(),
		"the ghost reaches into both port tiles"
	);

	release(&mut ed);
	assert!(ed.preview().is_none());
	assert_eq!(journal_len(&ed), 3);
	assert_eq!(
		last_op(&ed),
		Some(Op::Connect {
			layer: Layer::Pipe,
			from: PortRef { facility: A, port: 0 },
			to: PortRef { facility: B, port: 0 },
			path: TilePath::new(tiles(&[(7, 5), (8, 5), (9, 5), (10, 5)])).expect("path"),
		})
	);
	assert_eq!(ed.scene().conduits().len(), 1);

	command(&mut ed, Command::Undo);
	assert_eq!(ed.scene().conduits().len(), 0);
	assert_eq!(journal_len(&ed), 2);
}

#[test]
fn the_belt_key_draws_a_belt_with_a_corner_from_anywhere_on_a_port_tile() {
	let mut ed = editor();
	place_building(&mut ed, "electric_mining_rig", 5, 5);
	place_building(&mut ed, "depot_loader", 12, 12);
	key(&mut ed, Key::Char('f'), NONE);
	assert!(ed.draw_armed(Layer::Belt));

	press(&mut ed, px(5, 6), Button::Primary, NONE);
	hover(&mut ed, 12, 12);
	let preview = ed.preview().expect("a draft follows the cursor");
	assert_eq!(preview.layer, Layer::Belt);
	assert_eq!(preview.verdict, Verdict::Valid);
	release(&mut ed);

	assert_eq!(ed.scene().conduits().len(), 1);
	assert_eq!(
		last_op(&ed),
		Some(Op::Connect {
			layer: Layer::Belt,
			from: PortRef { facility: A, port: 1 },
			to: PortRef { facility: B, port: 0 },
			path: TilePath::new(tiles(&[
				(5, 7),
				(5, 8),
				(5, 9),
				(5, 10),
				(5, 11),
				(6, 11),
				(7, 11),
				(8, 11),
				(9, 11),
				(10, 11),
				(11, 11),
				(12, 11)
			]))
			.expect("path"),
		})
	);
	assert!(
		ed.draw_armed(Layer::Belt),
		"the tool stays armed for the next belt"
	);
}

#[test]
fn a_run_dragged_from_bare_ground_onto_an_output_port_keeps_its_direction() {
	let mut ed = pump_and_loader();
	command(&mut ed, Command::ArmDraw(Layer::Pipe));
	press(&mut ed, px(9, 8), Button::Primary, NONE);
	ed.handle(Event::Move { at: PUMP_PORT });
	release(&mut ed);
	assert_eq!(
		last_op(&ed),
		Some(Op::Draw {
			sheet: SHEET,
			layer: Layer::Pipe,
			from: None,
			to: None,
			path: TilePath::new(tiles(&[(9, 8), (8, 8), (7, 8), (7, 7), (7, 6), (7, 5)])).expect("path"),
		})
	);
}

#[test]
fn a_belt_dragged_from_a_bridge_side_flows_away_from_it() {
	let mut ed = editor();
	place_building(&mut ed, "belt_bridge", 6, 10);
	command(&mut ed, Command::ArmDraw(Layer::Belt));
	let bridge = FacilityId(2);
	press(&mut ed, px(3, 10), Button::Primary, NONE);
	ed.handle(Event::Move { at: [97.5, 168.0] });
	release(&mut ed);
	assert_eq!(
		last_op(&ed),
		Some(Op::Draw {
			sheet: SHEET,
			layer: Layer::Belt,
			from: None,
			to: Some(PortRef {
				facility: bridge,
				port: 2
			}),
			path: TilePath::new(tiles(&[(3, 10), (4, 10), (5, 10)])).expect("path"),
		})
	);

	press(&mut ed, [110.5, 168.0], Button::Primary, NONE);
	hover(&mut ed, 9, 10);
	release(&mut ed);
	assert_eq!(
		last_op(&ed),
		Some(Op::Draw {
			sheet: SHEET,
			layer: Layer::Belt,
			from: Some(PortRef {
				facility: bridge,
				port: 6
			}),
			to: None,
			path: TilePath::new(tiles(&[(7, 10), (8, 10), (9, 10)])).expect("path"),
		})
	);
}

#[test]
fn a_route_armed_on_belt_takes_the_layer_of_the_pipe_port_it_starts_from() {
	let mut ed = pump_and_loader();
	command(&mut ed, Command::ArmDraw(Layer::Belt));
	press(&mut ed, PUMP_PORT, Button::Primary, NONE);
	assert!(ed.draw_armed(Layer::Pipe), "the pipe port switched the medium");
	assert_eq!(ed.medium(), Layer::Pipe);
	assert_eq!(
		ed.active_tool().medium,
		Some(("Pipe".to_owned(), Some(Layer::Pipe)))
	);

	hover(&mut ed, 11, 5);
	release(&mut ed);
	assert_eq!(
		last_op(&ed),
		Some(Op::Connect {
			layer: Layer::Pipe,
			from: PortRef { facility: A, port: 0 },
			to: PortRef { facility: B, port: 0 },
			path: TilePath::new(tiles(&[(7, 5), (8, 5), (9, 5), (10, 5)])).expect("path"),
		})
	);
}

#[test]
fn the_pipe_tool_ignores_belt_ports_and_draws_between_pipe_ports() {
	let mut ed = pump_and_loader();
	command(&mut ed, Command::ArmDraw(Layer::Pipe));
	press(&mut ed, px(6, 5), Button::Primary, NONE);
	hover(&mut ed, 11, 5);
	release(&mut ed);
	assert_eq!(ed.scene().conduits().len(), 1);

	command(&mut ed, Command::Undo);
	command(&mut ed, Command::ArmDraw(Layer::Belt));
	press(&mut ed, px(5, 5), Button::Primary, NONE);
	assert!(ed.preview().is_none(), "the pump has no belt port to start from");
}

#[test]
fn a_pipe_drawn_from_inside_a_facility_starts_at_its_port_and_a_drop_beside_an_input_joins_it() {
	let mut ed = pump_and_loader();
	command(&mut ed, Command::ArmDraw(Layer::Pipe));
	press(&mut ed, px(5, 5), Button::Primary, NONE);
	hover(&mut ed, 9, 5);
	release(&mut ed);
	assert_eq!(
		last_op(&ed),
		Some(Op::Draw {
			sheet: SHEET,
			layer: Layer::Pipe,
			from: Some(PortRef { facility: A, port: 0 }),
			to: None,
			path: TilePath::new(tiles(&[(7, 5), (8, 5), (9, 5)])).expect("path"),
		})
	);

	command(&mut ed, Command::Undo);
	press(&mut ed, px(5, 5), Button::Primary, NONE);
	hover(&mut ed, 12, 5);
	assert_eq!(ed.preview().expect("a draft").verdict, Verdict::Valid);
	release(&mut ed);
	assert_eq!(
		last_op(&ed),
		Some(Op::Connect {
			layer: Layer::Pipe,
			from: PortRef { facility: A, port: 0 },
			to: PortRef { facility: B, port: 0 },
			path: TilePath::new(tiles(&[(7, 5), (8, 5), (9, 5), (10, 5)])).expect("path"),
		})
	);
}

#[test]
fn escape_and_releasing_on_open_ground_cancel_the_draft_and_a_pan_press_is_ignored() {
	let mut ed = pump_and_loader();
	press(&mut ed, PUMP_PORT, Button::Primary, NONE);
	hover(&mut ed, 9, 5);
	press(&mut ed, px(9, 9), Button::Secondary, NONE);
	assert_eq!(ed.pointer(), Pointer::Default);
	assert!(ed.preview().is_some());
	key(&mut ed, Key::Escape, NONE);
	assert!(ed.preview().is_none());
	release(&mut ed);
	assert_eq!(journal_len(&ed), 2);

	press(&mut ed, PUMP_PORT, Button::Primary, NONE);
	hover(&mut ed, 9, 9);
	release(&mut ed);
	assert_eq!(journal_len(&ed), 2);
	assert_eq!(ed.error(), None);
}

#[test]
fn releasing_on_an_incompatible_port_connects_nothing_and_says_why() {
	let mut ed = pump_and_loader();
	place_building(&mut ed, "fluid_pump", 5, 12); // C: its output tile is (6, 12)
	press(&mut ed, PUMP_PORT, Button::Primary, NONE);
	hover(&mut ed, 6, 12);
	assert_eq!(
		ed.preview().map(|preview| preview.tiles.clone()),
		Some(Vec::new())
	);
	release(&mut ed);
	assert_eq!(journal_len(&ed), 3);
	assert!(ed.error().is_some_and(|message| message.contains("same flow")));
}

#[test]
fn dragging_from_an_input_port_previews_the_path_it_commits() {
	let mut ed = pump_and_loader();
	// The loader's port tile is (11, 5); press just inside its west edge.
	press(&mut ed, [177.5, 88.0], Button::Primary, NONE);
	hover(&mut ed, 9, 5);
	let open = ed.preview().expect("drafting");
	assert_eq!(open.verdict, Verdict::Open);
	assert_eq!(open.tiles, tiles(&[(9, 5), (10, 5)]));

	hover(&mut ed, 6, 5);
	let preview = ed.preview().expect("drafting").clone();
	assert_eq!(preview.verdict, Verdict::Valid);
	assert_eq!(preview.tiles, tiles(&[(7, 5), (8, 5), (9, 5), (10, 5)]));
	release(&mut ed);
	let Some(Op::Connect { from, to, path, .. }) = last_op(&ed) else {
		panic!("expected a connect");
	};
	assert_eq!((from.facility, to.facility), (A, B));
	assert_eq!(path.tiles(), preview.tiles);
}

#[test]
fn the_belt_tool_draws_a_free_run_that_is_flagged_at_both_ends() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (6, 3));

	assert_eq!(
		last_op(&ed),
		Some(Op::Draw {
			sheet: SHEET,
			layer: Layer::Belt,
			from: None,
			to: None,
			path: TilePath::new(tiles(&[(3, 3), (4, 3), (5, 3), (6, 3)])).expect("path"),
		})
	);
	assert_eq!(dangling_tiles(&ed), tiles(&[(3, 3), (6, 3)]));
	assert!(ed.draw_armed(Layer::Belt), "the tool stays armed");
}

#[test]
fn a_right_click_while_drawing_pins_the_path_and_the_next_leg_turns_at_the_pin() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (6, 6));
	let unpinned = drawn_tiles(&ed);
	command(&mut ed, Command::Undo);

	hover(&mut ed, 3, 3);
	press(&mut ed, px(3, 3), Button::Primary, NONE);
	hover(&mut ed, 6, 3);
	let pinned_cues = ed.cues();
	ed.handle(Event::Press {
		at: px(6, 3),
		button: Button::Secondary,
		mods: NONE,
		time: Duration::from_secs(9),
	});
	hover(&mut ed, 6, 6);
	assert_eq!(
		ed.preview().expect("a draft").tiles,
		tiles(&[(3, 3), (4, 3), (5, 3), (6, 3), (6, 4), (6, 5), (6, 6)])
	);
	release(&mut ed);

	assert_eq!(
		drawn_tiles(&ed),
		tiles(&[(3, 3), (4, 3), (5, 3), (6, 3), (6, 4), (6, 5), (6, 6)])
	);
	assert_ne!(unpinned, drawn_tiles(&ed), "the router alone turns elsewhere");
	assert_eq!(pinned_cues[0].keys, ["Right-click"]);
	assert_eq!(pinned_cues[0].does, "pin the path");
	assert_eq!(journal_len(&ed), 1);
}

#[test]
fn pins_stack_and_escape_drops_them_all() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	hover(&mut ed, 3, 3);
	press(&mut ed, px(3, 3), Button::Primary, NONE);
	for (x, y) in [(3, 5), (6, 5)] {
		hover(&mut ed, x, y);
		assert!(!ed.secondary_click(px(x, y)));
	}
	hover(&mut ed, 6, 8);
	assert_eq!(
		ed.preview().expect("a draft").tiles,
		tiles(&[
			(3, 3),
			(3, 4),
			(3, 5),
			(4, 5),
			(5, 5),
			(6, 5),
			(6, 6),
			(6, 7),
			(6, 8)
		])
	);
	key(&mut ed, Key::Escape, NONE);
	assert!(ed.preview().is_none());
	assert_eq!(ed.scene().conduits().len(), 0);
}

#[test]
fn dragging_from_an_open_end_extends_the_run_and_one_undo_takes_it_back() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (6, 3));
	draw_run(&mut ed, (6, 3), (6, 6));

	assert_eq!(
		last_op(&ed),
		Some(Op::Extend {
			conduit: ConduitId(2),
			end: protogrid_core::ConduitEnd::To,
			tiles: tiles(&[(6, 4), (6, 5), (6, 6)]),
			port: None,
		})
	);
	assert_eq!(ed.scene().conduits().len(), 1);
	assert_eq!(dangling_tiles(&ed), tiles(&[(3, 3), (6, 6)]));

	command(&mut ed, Command::Undo);
	assert_eq!(dangling_tiles(&ed), tiles(&[(3, 3), (6, 3)]));
}

#[test]
fn drawing_across_a_belt_places_a_bridge_on_the_crossed_tile() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (9, 3));
	draw_run(&mut ed, (6, 1), (6, 6));

	assert_eq!(ed.scene().conduits().len(), 2);
	let bridge = ed
		.scene()
		.facility_at(Tile::new(6, 3))
		.expect("a bridge on the crossing");
	assert_eq!(
		ed.scene().get(bridge).map(|f| f.building.as_str()),
		Some("belt_bridge")
	);
	command(&mut ed, Command::Undo);
	assert_eq!(ed.scene().conduits().len(), 1);
	assert_eq!(ed.scene().facility_at(Tile::new(6, 3)), None);
}

#[test]
fn dropping_a_splitter_on_a_belt_splits_it_and_joins_both_halves_to_its_ports() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (6, 2), (6, 8));
	command(&mut ed, Command::Cancel);

	command(&mut ed, Command::Arm(building("splitter")));
	click(&mut ed, 6, 5, NONE);

	let runs: Vec<Vec<Tile>> = ed
		.scene()
		.conduits()
		.iter()
		.map(|run| run.tiles.clone())
		.collect();
	assert_eq!(runs.len(), 2);
	assert!(runs.contains(&tiles(&[(6, 2), (6, 3), (6, 4)])));
	assert!(runs.contains(&tiles(&[(6, 6), (6, 7), (6, 8)])));
	assert_eq!(dangling_tiles(&ed), tiles(&[(6, 2), (6, 8)]));
	command(&mut ed, Command::Undo);
	assert_eq!(ed.scene().conduits().len(), 1);
}

#[test]
fn a_splitter_dropped_on_a_pipe_is_placed_beside_it_and_leaves_the_pipe_whole() {
	let mut ed = editor();
	key(&mut ed, Key::Char('h'), NONE);
	draw_run(&mut ed, (6, 2), (6, 8));
	command(&mut ed, Command::Cancel);

	command(&mut ed, Command::Arm(building("splitter")));
	click(&mut ed, 6, 5, NONE);

	assert!(matches!(last_op(&ed), Some(Op::Place { .. })));
	assert_eq!(ed.scene().conduits().len(), 1);
}

#[test]
fn a_pipe_dragged_from_port_to_port_bridges_a_pipe_it_crosses() {
	let mut ed = pump_and_loader();
	key(&mut ed, Key::Char('h'), NONE);
	draw_run(&mut ed, (8, 2), (8, 8));
	command(&mut ed, Command::Cancel);

	press(&mut ed, PUMP_PORT, Button::Primary, NONE);
	hover(&mut ed, 11, 5);
	release(&mut ed);

	assert_eq!(ed.scene().conduits().len(), 2);
	let bridge = ed
		.scene()
		.facility_at(Tile::new(8, 5))
		.expect("a bridge on the crossing");
	assert_eq!(
		ed.scene().get(bridge).map(|f| f.building.as_str()),
		Some("pipe_bridge")
	);
	command(&mut ed, Command::Undo);
	assert_eq!(ed.scene().conduits().len(), 1);
}

#[test]
fn extending_an_open_end_onto_a_port_attaches_it() {
	let mut ed = pump_and_loader();
	key(&mut ed, Key::Char('h'), NONE);
	draw_run(&mut ed, (8, 5), (9, 5));
	draw_run(&mut ed, (9, 5), (11, 5));

	assert!(matches!(
		last_op(&ed),
		Some(Op::Extend { end: ConduitEnd::To, port: Some(port), .. }) if port.facility == B
	));
	assert_eq!(dangling_tiles(&ed), tiles(&[(8, 5)]));
}

#[test]
fn dragging_from_the_first_tile_extends_the_start_of_a_run() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (6, 3), (9, 3));
	draw_run(&mut ed, (6, 3), (3, 3));

	assert_eq!(
		last_op(&ed),
		Some(Op::Extend {
			conduit: ConduitId(2),
			end: ConduitEnd::From,
			tiles: tiles(&[(5, 3), (4, 3), (3, 3)]),
			port: None,
		})
	);
	assert_eq!(dangling_tiles(&ed), tiles(&[(3, 3), (9, 3)]));
}

#[test]
fn moving_a_facility_carries_its_free_ended_run() {
	let mut ed = pump_and_loader();
	key(&mut ed, Key::Char('h'), NONE);
	press(&mut ed, PUMP_PORT, Button::Primary, NONE);
	hover(&mut ed, 9, 5);
	release(&mut ed);
	command(&mut ed, Command::Cancel);
	assert_eq!(ed.scene().conduits()[0].tiles, tiles(&[(7, 5), (8, 5), (9, 5)]));

	drag(&mut ed, (5, 5), (5, 8), NONE);

	let run = &ed.scene().conduits()[0];
	assert_eq!(run.tiles, tiles(&[(7, 8), (8, 8), (9, 8)]));
	let session = ed.session();
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let conduit = &sheet.conduits[&CONDUIT];
	assert_eq!(
		(conduit.from, conduit.to),
		(Some(PortRef { facility: A, port: 0 }), None)
	);
}

#[test]
fn dragging_facilities_with_their_run_tiles_moves_one_wired_run() {
	let mut ed = pump_and_loader();
	connect_pump_to_loader(&mut ed);
	drag(&mut ed, (3, 3), (13, 7), NONE);

	drag(&mut ed, (4, 4), (6, 4), NONE);

	let session = ed.session();
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(sheet.conduits.len(), 1);
	let run = &sheet.conduits[&CONDUIT];
	assert_eq!(run.path.tiles(), tiles(&[(9, 5), (10, 5), (11, 5), (12, 5)]));
	assert_eq!(
		(run.from, run.to),
		(
			Some(PortRef { facility: A, port: 0 }),
			Some(PortRef { facility: B, port: 0 })
		)
	);
}

#[test]
fn a_run_released_on_an_open_start_joins_into_one_conduit() {
	let mut ed = belt_editor();
	draw_run(&mut ed, (8, 3), (12, 3));
	hover(&mut ed, 8, 3);
	press(&mut ed, px(3, 3), Button::Primary, NONE);
	hover(&mut ed, 8, 3);
	let preview = ed.preview().expect("a draft");
	assert_eq!(preview.verdict, Verdict::Valid);
	assert_eq!(
		preview.tiles,
		tiles(&[(3, 3), (4, 3), (5, 3), (6, 3), (7, 3), (8, 3)])
	);
	release(&mut ed);

	assert_eq!(
		conduit_paths(&ed),
		vec![tiles(&[
			(3, 3),
			(4, 3),
			(5, 3),
			(6, 3),
			(7, 3),
			(8, 3),
			(9, 3),
			(10, 3),
			(11, 3),
			(12, 3)
		])]
	);
	assert_eq!(dangling_tiles(&ed), tiles(&[(3, 3), (12, 3)]));
	command(&mut ed, Command::Undo);
	assert_eq!(
		conduit_paths(&ed),
		vec![tiles(&[(8, 3), (9, 3), (10, 3), (11, 3), (12, 3)])]
	);
}

#[test]
fn an_open_end_dragged_onto_another_open_start_merges_both_in_one_undo_step() {
	let mut ed = belt_editor();
	draw_run(&mut ed, (3, 3), (5, 3));
	draw_run(&mut ed, (8, 3), (10, 3));
	let before = journal_len(&ed);
	draw_run(&mut ed, (5, 3), (8, 3));

	assert_eq!(journal_len(&ed), before + 1);
	assert_eq!(
		conduit_paths(&ed),
		vec![tiles(&[
			(3, 3),
			(4, 3),
			(5, 3),
			(6, 3),
			(7, 3),
			(8, 3),
			(9, 3),
			(10, 3)
		])]
	);
	command(&mut ed, Command::Undo);
	assert_eq!(
		conduit_paths(&ed),
		vec![
			tiles(&[(3, 3), (4, 3), (5, 3)]),
			tiles(&[(8, 3), (9, 3), (10, 3)])
		]
	);
}

#[test]
fn a_run_released_on_an_opposing_end_is_refused() {
	let mut ed = belt_editor();
	draw_run(&mut ed, (3, 3), (6, 3));
	let before = journal_len(&ed);
	press(&mut ed, px(10, 3), Button::Primary, NONE);
	hover(&mut ed, 6, 3);
	let preview = ed.preview().expect("a draft");
	assert!(matches!(preview.verdict, Verdict::Invalid(_)));
	release(&mut ed);

	assert_eq!(journal_len(&ed), before);
	assert_eq!(conduit_paths(&ed), vec![tiles(&[(3, 3), (4, 3), (5, 3), (6, 3)])]);
}

#[test]
fn a_run_released_in_the_middle_of_a_conduit_is_refused_and_commits_nothing() {
	let mut ed = belt_editor();
	draw_run(&mut ed, (3, 3), (9, 3));
	let before = journal_len(&ed);
	press(&mut ed, px(6, 1), Button::Primary, NONE);
	hover(&mut ed, 6, 3);
	let preview = ed.preview().expect("a draft");
	assert!(matches!(preview.verdict, Verdict::Invalid(_)));
	assert_eq!(preview.tiles, tiles(&[(6, 3)]));
	release(&mut ed);

	assert_eq!(journal_len(&ed), before);
	assert_eq!(ed.scene().conduits().len(), 1);
}

#[test]
fn a_run_released_on_a_corner_tile_is_refused() {
	let mut ed = belt_editor();
	draw_run(&mut ed, (3, 3), (6, 3));
	draw_run(&mut ed, (6, 3), (6, 6));
	let before = journal_len(&ed);
	press(&mut ed, px(8, 1), Button::Primary, NONE);
	hover(&mut ed, 6, 3);
	assert!(matches!(
		ed.preview().expect("a draft").verdict,
		Verdict::Invalid(_)
	));
	release(&mut ed);
	assert_eq!(journal_len(&ed), before);
}

#[test]
fn dragging_across_a_belt_previews_the_bridge_and_release_builds_it() {
	let mut ed = belt_editor();
	draw_run(&mut ed, (3, 3), (9, 3));
	press(&mut ed, px(6, 1), Button::Primary, NONE);
	hover(&mut ed, 6, 6);
	let preview = ed.preview().expect("a draft");
	assert_eq!(preview.bridges, tiles(&[(6, 3)]));
	assert_eq!(
		preview.tiles,
		tiles(&[(6, 1), (6, 2), (6, 3), (6, 4), (6, 5), (6, 6)])
	);
	assert_eq!(ed.scene().facility_at(Tile::new(6, 3)), None);
	release(&mut ed);

	let bridge = ed.scene().facility_at(Tile::new(6, 3)).expect("a bridge");
	assert_eq!(
		ed.scene().get(bridge).map(|f| f.building.as_str()),
		Some("belt_bridge")
	);
}

#[test]
fn a_one_tile_run_between_two_ports_of_one_bridge_draws_its_tile() {
	let mut ed = editor();
	place_building(&mut ed, "belt_bridge", 20, 20);
	key(&mut ed, Key::Char('f'), NONE);
	// Out of the east output and released on the east input: a one-tile run beside the bridge.
	press(&mut ed, [335.0, 328.0], Button::Primary, NONE);
	release(&mut ed);
	assert!(conduit_paths(&ed).contains(&tiles(&[(21, 20)])));
	assert_eq!(ghost_tiles(&ed), []);
}

#[test]
fn a_run_from_an_output_port_back_over_its_own_bridge_draws_every_tile() {
	let mut ed = editor();
	place_building(&mut ed, "belt_bridge", 5, 5);
	key(&mut ed, Key::Char('f'), NONE);
	// Out of the east output, then back west across the bridge: the router jumps the bridge tile,
	// which is also the port's tile.
	press(&mut ed, [95.0, 88.0], Button::Primary, NONE);
	hover(&mut ed, 3, 5);
	release(&mut ed);
	assert_eq!(conduit_paths(&ed), vec![tiles(&[(6, 5), (5, 5), (4, 5), (3, 5)])]);
	assert_eq!(ghost_tiles(&ed), []);
}

#[test]
fn moving_and_deleting_box_selected_run_tiles_leaves_no_ghost_tiles() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (3, 3), (9, 3));
	command(&mut ed, Command::Cancel);

	drag(&mut ed, (5, 2), (7, 4), NONE);
	drag(&mut ed, (6, 3), (6, 9), NONE);
	assert_eq!(ghost_tiles(&ed), []);
	command(&mut ed, Command::Undo);
	assert_eq!(ghost_tiles(&ed), []);

	drag(&mut ed, (5, 2), (7, 4), NONE);
	key(&mut ed, Key::Delete, NONE);
	assert_eq!(ghost_tiles(&ed), []);
}

#[test]
fn moving_and_rotating_a_facility_keeps_its_runs_drawn() {
	let mut ed = pump_and_loader();
	connect_pump_to_loader(&mut ed);
	drag(&mut ed, (5, 5), (5, 9), NONE);
	assert_eq!(ghost_tiles(&ed), []);
	key(&mut ed, Key::Char('r'), NONE);
	assert_eq!(ghost_tiles(&ed), []);
	command(&mut ed, Command::Undo);
	assert_eq!(ghost_tiles(&ed), []);
}

#[test]
fn dropping_a_splitter_on_a_run_draws_both_halves() {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	draw_run(&mut ed, (6, 2), (6, 8));
	command(&mut ed, Command::Cancel);
	command(&mut ed, Command::Arm(building("splitter")));
	click(&mut ed, 6, 5, NONE);
	assert_eq!(ghost_tiles(&ed), []);
	command(&mut ed, Command::Undo);
	assert_eq!(ghost_tiles(&ed), []);
}

#[test]
fn copying_a_bridge_with_its_run_pastes_two_drawn_runs() {
	let mut ed = editor();
	place_building(&mut ed, "belt_bridge", 5, 5);
	key(&mut ed, Key::Char('f'), NONE);
	press(&mut ed, [95.0, 88.0], Button::Primary, NONE);
	hover(&mut ed, 3, 5);
	release(&mut ed);
	command(&mut ed, Command::Cancel);

	double_click(&mut ed, 5, 5, Duration::from_millis(120));
	click(&mut ed, 4, 5, Mods { shift: true, ..CMD });
	key(&mut ed, Key::Char('c'), CMD);
	key(&mut ed, Key::Char('v'), CMD);
	click(&mut ed, 20, 20, NONE);
	assert_eq!(ed.scene().conduits().len(), 2);
	assert_eq!(facility_count(&ed), 2);
	assert_eq!(ghost_tiles(&ed), []);
}

#[test]
fn a_click_on_a_splitter_port_with_the_pipe_tool_armed_draws_nothing() {
	let mut ed = editor();
	place_building(&mut ed, "pipe_splitter", 10, 10);
	command(&mut ed, Command::ArmDraw(Layer::Pipe));
	let before = journal_len(&ed);

	press(
		&mut ed,
		[10.0 * 16.0 + 14.0, 10.0 * 16.0 + 8.0],
		Button::Primary,
		NONE,
	);
	release(&mut ed);

	assert_eq!(ed.scene().conduits().len(), 0);
	assert_eq!(journal_len(&ed), before);
}
