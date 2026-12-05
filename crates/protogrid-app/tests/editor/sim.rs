// SPDX-License-Identifier: MPL-2.0
//! Source items and rates, simulate mode and tick markers.

use super::*;

#[test]
fn a_source_item_is_set_from_the_card_in_any_mode_and_simulate_asks_only_for_a_rate() {
	let mut ed = editor();
	place_building(&mut ed, "protogrid_spawner", 5, 5);
	click(&mut ed, 5, 5, NONE);
	assert!(ed.ticks().is_none());
	let card = toolbar::toolbar(&ed).expect("a card");
	assert_eq!(card.sim, None);
	let control = card.control.expect("a source has an item setting");
	assert!(control.limits.is_empty());
	assert_eq!(control.item_name, None);
	assert!(
		control
			.items
			.contains(&(ItemId("item_iron_ore".to_owned()), "Ferrium Ore".to_owned()))
	);

	command(&mut ed, Command::OpenItemPicker);
	assert!(ed.item_picker_open());
	pick_item(&mut ed, A, Some(IRON_ORE));
	assert!(!ed.item_picker_open());
	let control = toolbar::toolbar(&ed)
		.expect("a card")
		.control
		.expect("item setting");
	assert_eq!(control.item_name.as_deref(), Some("Ferrium Ore"));

	command(&mut ed, Command::ToggleSimulate);
	assert_eq!(
		delivery(&ed),
		Delivery::Set {
			per_minute: None,
			cap: 30.0
		}
	);
	assert_eq!(ed.readout().as_deref(), Some("Spawner: Idle"));
	command(
		&mut ed,
		Command::SetSourceRate {
			facility: A,
			rate: Some(15.0),
		},
	);
	assert_eq!(
		delivery(&ed),
		Delivery::Set {
			per_minute: Some(15.0),
			cap: 30.0
		}
	);
	assert_eq!(ed.readout().as_deref(), Some("Spawner: Not connected"));

	command(&mut ed, Command::Undo);
	assert_eq!(
		delivery(&ed),
		Delivery::Set {
			per_minute: None,
			cap: 30.0
		}
	);
	command(&mut ed, Command::Undo);
	assert_eq!(delivery(&ed), Delivery::NoItem);
	command(&mut ed, Command::ToggleSimulate);
	assert!(ed.ticks().is_none());
}

#[test]
fn a_mining_rig_card_offers_its_ores_and_shows_the_data_rate_read_only() {
	let mut ed = editor();
	place_building(&mut ed, "miner_1", 5, 5);
	click(&mut ed, 5, 5, NONE);
	let control = toolbar::toolbar(&ed)
		.expect("a card")
		.control
		.expect("item setting");
	let ids: Vec<&str> = control.items.iter().map(|(id, _)| id.0.as_str()).collect();
	assert_eq!(ids, ["item_originium_ore"]);

	pick_item(&mut ed, A, Some("item_originium_ore"));
	command(&mut ed, Command::ToggleSimulate);
	assert_eq!(delivery(&ed), Delivery::Data(20.0));
}

#[test]
fn an_agent_rate_shows_in_the_report_and_hint_and_survives_undo_and_redo() {
	let mut ed = editor();
	place_building(&mut ed, "protogrid_spawner", 5, 5);
	pick_item(&mut ed, A, Some(IRON_ORE));
	command(&mut ed, Command::ToggleSimulate);
	hover(&mut ed, 5, 5);
	assert_eq!(ed.readout().as_deref(), Some("Spawner: Idle"));

	let op = Op::SetSourceRate {
		facility: A,
		rate: Some(15.0),
	};
	ed.session()
		.call(protogrid_core::Origin::Agent, op)
		.expect("agent sets the rate");
	ed.follow_agent(&[]);
	let rate = |ed: &Editor| ed.session().blueprint().scenario().sources.get(&A).copied();
	assert_eq!(rate(&ed), Some(15.0));
	assert_eq!(ed.readout().as_deref(), Some("Spawner: Not connected"));

	command(&mut ed, Command::Undo);
	assert_eq!(rate(&ed), None);
	command(&mut ed, Command::Redo);
	assert_eq!(rate(&ed), Some(15.0));
	assert_eq!(ed.ticks().map(|run| run.state().facilities.len()), Some(1));
}

#[test]
fn simulate_mode_plays_ticks_on_command_updates_in_place_and_keeps_its_speed() {
	let mut ed = editor();
	place_building(&mut ed, "protogrid_spawner", 5, 5);
	assert!(ed.ticks().is_none(), "Simulate mode is off");

	command(&mut ed, Command::ToggleSimulate);
	assert!(ed.ticks().is_some(), "the ticks are the only view");
	command(&mut ed, Command::TickSpeed(Speed::Four));
	command(&mut ed, Command::TickPlay);
	command(&mut ed, Command::TickStep(50));
	let run = ed.ticks().expect("ticks mode");
	assert_eq!(
		(run.state().tick, run.playing(), run.speed()),
		(50, true, Speed::Four)
	);

	assert!(ed.advance_ticks(0.125), "a playing run plays what the time owes");
	assert_eq!(ed.ticks().map(|run| run.state().tick), Some(75));

	place_building(&mut ed, "protogrid_spawner", 9, 9);
	let run = ed.ticks().expect("ticks mode");
	assert_eq!(
		(run.state().tick, run.playing(), run.speed()),
		(75, true, Speed::Four),
		"a placement updates the run instead of restarting it"
	);

	command(&mut ed, Command::TickReset);
	let run = ed.ticks().expect("ticks mode");
	assert_eq!(
		(run.state().tick, run.playing(), run.speed()),
		(0, true, Speed::Four),
		"Reset is the explicit restart"
	);

	command(&mut ed, Command::ToggleSimulate);
	assert!(ed.ticks().is_none());
	assert!(!ed.advance_ticks(1.0));
}

#[test]
fn simulate_mode_keeps_the_run_and_its_items_through_edits_until_reset() {
	let mut ed = editor();
	place_rot(&mut ed, "protogrid_spawner", 5, 5, Rotation::Deg90);
	place_building(&mut ed, "loader_1", 5, 11);
	// The spawner's belt port sits on (5, 5), the loader's on (5, 11): draw the run between them.
	press(&mut ed, [88.0, 94.0], Button::Primary, NONE);
	hover(&mut ed, 5, 11);
	assert!(
		ed.preview().is_some_and(|draft| !draft.tiles.is_empty()),
		"a routed draft runs from the output port"
	);
	release(&mut ed);
	command(&mut ed, Command::Cancel);
	let drawn: Vec<ConduitId> = {
		let session = ed.session();
		session
			.blueprint()
			.sheet(SHEET)
			.expect("sheet")
			.conduits
			.keys()
			.copied()
			.collect()
	};
	assert_eq!(drawn, [ConduitId(5)], "the run between the ports is drawn");
	let conduit = drawn[0];
	pick_item(&mut ed, A, Some("item_carbon_enr_powder"));
	command(
		&mut ed,
		Command::SetSourceRate {
			facility: A,
			rate: Some(30.0),
		},
	);
	command(&mut ed, Command::ToggleSimulate);
	command(&mut ed, Command::TickStep(200));
	let before = ed.ticks().expect("ticks mode").state().clone();
	assert_eq!(before.tick, 200);
	assert!(
		!before.conduits[&conduit].items.is_empty(),
		"the belt carries items"
	);

	// A rate change applies to the running simulation, keeping the tick and every item on the belt.
	command(
		&mut ed,
		Command::SetSourceRate {
			facility: A,
			rate: Some(15.0),
		},
	);
	let run = ed.ticks().expect("ticks mode");
	assert_eq!(run.state().tick, 200);
	assert_eq!(
		run.state().conduits[&conduit].items,
		before.conduits[&conduit].items
	);

	// So do placing and deleting a facility elsewhere.
	place_building(&mut ed, "unloader_1", 20, 20);
	let run = ed.ticks().expect("ticks mode");
	assert_eq!(run.state().tick, 200);
	assert_eq!(
		run.state().conduits[&conduit].items,
		before.conduits[&conduit].items
	);
	click(&mut ed, 20, 20, NONE);
	command(&mut ed, Command::Delete);
	let run = ed.ticks().expect("ticks mode");
	assert_eq!(run.state().tick, 200);
	assert_eq!(
		run.state().conduits[&conduit].items,
		before.conduits[&conduit].items
	);

	// Only Reset returns to 0 and empties the runs.
	command(&mut ed, Command::TickReset);
	let run = ed.ticks().expect("ticks mode");
	assert_eq!(run.state().tick, 0);
	assert!(run.state().conduits[&conduit].items.is_empty());
}

#[test]
fn tick_markers_follow_a_belt_that_turns_into_a_facility() {
	let mut ed = editor();
	place_rot(&mut ed, "protogrid_spawner", 5, 5, Rotation::Deg90);
	place_building(&mut ed, "loader_1", 9, 7);
	// The spawner's south port is on (5, 5), the loader's north port on (9, 7): the belt leaves
	// (5, 6) east and its last tile (9, 6) turns south into the loader.
	press(&mut ed, [88.0, 94.0], Button::Primary, NONE);
	hover(&mut ed, 9, 7);
	release(&mut ed);
	command(&mut ed, Command::Cancel);
	let run = ed.scene().conduits().first().expect("the belt").id;
	let (points, track_tiles) = {
		let belt = ed.scene().conduit(run).expect("the belt");
		(belt.points.clone(), belt.tiles.len())
	};
	assert_eq!(
		points,
		vec![
			[88.0, 88.0],
			[88.0, 104.0],
			[104.0, 104.0],
			[120.0, 104.0],
			[136.0, 104.0],
			[152.0, 104.0],
			[152.0, 120.0],
		],
		"a source port, the path centres and a sink port below the corner tile"
	);

	pick_item(&mut ed, A, Some(IRON_ORE));
	command(
		&mut ed,
		Command::SetSourceRate {
			facility: A,
			rate: Some(30.0),
		},
	);
	command(&mut ed, Command::ToggleSimulate);
	// Play until an item sits on the corner tile, whose centre is p = 4 tiles from the path start.
	let mut state = None;
	for _ in 0..700 {
		command(&mut ed, Command::TickStep(1));
		let tick = ed.ticks().expect("ticks mode").state().clone();
		if tick.conduits[&run]
			.items
			.first()
			.is_some_and(|head| head.position == 4.0)
		{
			state = Some(tick);
			break;
		}
	}
	let state = state.expect("an item reaches the corner tile");
	let conduit = &state.conduits[&run];
	let head = conduit.items.first().expect("head first");
	assert_eq!(head.position, 4.0);
	let found = protogrid_app::sim::tick_markers(&points, track_tiles, conduit);
	let on_arc = |[x, y]: [f32; 2], (cx, cy): (f32, f32)| {
		let (dx, dy) = (x - cx, y - cy);
		((dx * dx + dy * dy).sqrt() - 8.0).abs() < 0.1
	};
	let (corner, _) = found.last().expect("markers");
	assert!(
		on_arc(corner.at, (144.0, 112.0)) && corner.at[0] < 152.0 && corner.at[1] > 104.0,
		"the head has started the turn into the loader: {:?}",
		corner.at
	);
	for (marker, _) in &found {
		let [x, y] = marker.at;
		let source = x == 88.0 && y == 88.0;
		let east = y == 104.0 && (88.0..=152.0).contains(&x);
		let south = x == 152.0 && (104.0..=120.0).contains(&y);
		let corner = on_arc(marker.at, (96.0, 96.0)) || on_arc(marker.at, (144.0, 112.0));
		assert!(source || east || south || corner, "{marker:?} is off the belt");
	}

	// Half a tile on, the head follows the turn into the loader instead of staying on the belt.
	command(&mut ed, Command::TickStep(50));
	let state = ed.ticks().expect("ticks mode").state();
	let conduit = &state.conduits[&run];
	assert_eq!(conduit.items[0].position, 4.5);
	let found = protogrid_app::sim::tick_markers(&points, track_tiles, conduit);
	let (turning, _) = found.last().expect("markers");
	assert_eq!(
		[
			(turning.at[0] * 100.0).round() / 100.0,
			(turning.at[1] * 100.0).round() / 100.0
		],
		[151.91, 111.1],
		"the head follows the corner arc into the loader: {:?}",
		turning.at
	);
}
