// SPDX-License-Identifier: MPL-2.0
//! Camera gestures, framing and the port arrows.

use super::*;

#[test]
fn contains_accepts_the_sheet_edges_and_rejects_outside() {
	let ed = editor();
	assert!(ed.contains(Tile::new(0, 0)));
	assert!(ed.contains(Tile::new(79, 79)));
	assert!(!ed.contains(Tile::new(80, 0)));
	assert!(!ed.contains(Tile::new(0, 80)));
}

#[test]
fn pan_gestures_move_the_camera_without_touching_the_selection() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	command(&mut ed, Command::Cancel);

	press(&mut ed, [700.0, 400.0], Button::Secondary, NONE);
	assert_eq!(ed.pointer(), Pointer::Grabbing);
	let effect = ed.handle(Event::Move { at: [640.0, 450.0] });
	release(&mut ed);
	assert_eq!((effect, ed.camera().pan), (Effect::Pan, [-60.0, 50.0]));

	press(&mut ed, [100.0, 100.0], Button::Middle, NONE);
	ed.handle(Event::Move { at: [110.0, 120.0] });
	release(&mut ed);
	assert_eq!(ed.camera().pan, [-50.0, 70.0]);

	key(&mut ed, Key::Space, NONE);
	assert_eq!(ed.pointer(), Pointer::Grab);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	ed.handle(Event::Move {
		at: [px(10, 10)[0] + 5.0, px(10, 10)[1] - 5.0],
	});
	release(&mut ed);
	ed.handle(Event::KeyUp(Key::Space));
	assert_eq!((ed.camera().pan, selected(&ed)), ([-45.0, 65.0], vec![]));
}

#[test]
fn wheel_pans_when_precise_and_zooms_about_the_cursor_otherwise() {
	let mut ed = editor();
	let effect = ed.handle(Event::Wheel {
		at: [400.0, 300.0],
		delta: [10.0, 20.0],
		precise: true,
		zoom: false,
	});
	assert_eq!((effect, ed.camera().pan), (Effect::Pan, [10.0, 20.0]));

	let before = ed.camera().to_world([400.0, 300.0]);
	let effect = ed.handle(Event::Wheel {
		at: [400.0, 300.0],
		delta: [0.0, -100.0],
		precise: false,
		zoom: false,
	});
	assert_eq!((effect, ed.camera().scale), (Effect::Pan, 1.0));
	assert_eq!(ed.advance(0.07), Effect::Pan);
	assert!(ed.camera().scale > 1.0 && ed.camera().scale < 1.221_402_8);
	settle(&mut ed);
	let scale = ed.camera().scale;
	assert!((scale - 1.221_402_8).abs() < 1e-5, "scale {scale}");
	let after = ed.camera().to_world([400.0, 300.0]);
	assert!((after[0] - before[0]).abs() < 1e-3 && (after[1] - before[1]).abs() < 1e-3);

	ed.handle(Event::Magnify {
		at: [400.0, 300.0],
		delta: -0.5,
	});
	settle(&mut ed);
	assert!((ed.camera().scale - 0.610_701_4).abs() < 1e-5);
}

#[test]
fn reveal_selects_the_facilities_and_centres_the_camera_on_them() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	command(
		&mut ed,
		Command::Reveal {
			facilities: vec![A, FacilityId(99)],
			tile: None,
		},
	);
	assert_eq!(ed.selection().ids(), [A]);
	// Placed at tile 10 the 5x5 oven spans tiles 8..13, so its middle is world 168; the pane is 1280 by 800.
	let camera = ed.camera();
	assert_eq!((camera.scale, camera.pan), (1.0, [472.0, 472.0]));
}

#[test]
fn a_warning_that_names_no_facility_centres_on_its_tile() {
	let mut ed = editor();
	command(
		&mut ed,
		Command::Reveal {
			facilities: Vec::new(),
			tile: Some(Tile::new(59, 35)),
		},
	);
	assert!(ed.selection().ids().is_empty());
	// Tile 59,35 has its middle at world 952,568; the 1280 by 1280 pane wants that at its centre.
	let camera = ed.camera();
	assert_eq!((camera.scale, camera.pan), (1.0, [-312.0, 72.0]));
}

#[test]
fn following_frames_the_agents_edit_and_stays_put_when_off() {
	assert_eq!(
		camera_after_agent_places(false),
		Camera::fitted_to([0.0, 0.0, 1280.0, 1280.0], [1280.0, 1280.0])
	);
	let camera = camera_after_agent_places(true);
	assert_eq!(camera.scale, 2.0);
	// The unit covers tiles 50..53 by 30..33, so its middle goes to the middle of the pane.
	assert_eq!(camera.to_world([640.0, 640.0]), [51.5 * 16.0, 31.5 * 16.0]);
}

#[test]
fn fit_and_reset_keys_move_the_camera() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	ed.handle(Event::Wheel {
		at: [0.0; 2],
		delta: [30.0, 40.0],
		precise: true,
		zoom: false,
	});
	assert_ne!(
		ed.camera(),
		Camera::fitted_to([0.0, 0.0, 1280.0, 1280.0], [1280.0, 1280.0])
	);
	key(&mut ed, Key::Char('0'), NONE);
	assert_eq!(
		ed.camera(),
		Camera::fitted_to([0.0, 0.0, 1280.0, 1280.0], [1280.0, 1280.0])
	);
	// `q` pipettes now, and fit content has no default key, so the fit itself is driven by command.
	command(&mut ed, Command::FitContent);
	assert_eq!(ed.camera().scale, 2.0);
	assert_eq!(
		ed.camera().to_world([640.0, 640.0]),
		[10.0 * 16.0 + 8.0, 10.0 * 16.0 + 8.0]
	);
}

#[test]
fn a_furnaces_arrows_ring_its_footprint_and_point_with_their_flows() {
	let ed = editor();
	let def = ed
		.catalog()
		.building(&building("refining_unit"))
		.expect("the catalog has a refining unit");
	assert_eq!(
		building_arrows(def, Tile::new(4, 5), Rotation::Deg0),
		[
			(Tile::new(4, 4), PortSide::South),
			(Tile::new(5, 4), PortSide::South),
			(Tile::new(6, 4), PortSide::South),
			(Tile::new(3, 6), PortSide::East),
			(Tile::new(4, 8), PortSide::South),
			(Tile::new(5, 8), PortSide::South),
			(Tile::new(6, 8), PortSide::South),
			(Tile::new(7, 6), PortSide::East),
		]
	);
}

#[test]
fn a_selected_facility_shows_an_arrow_for_each_of_its_ports() {
	let mut ed = editor();
	assert!(port_arrows(&ed).is_empty());
	place_unit(&mut ed, 10, 10);
	assert_eq!(
		port_arrows(&ed),
		[
			(A, Tile::new(9, 8), PortSide::South),
			(A, Tile::new(10, 8), PortSide::South),
			(A, Tile::new(11, 8), PortSide::South),
			(A, Tile::new(9, 12), PortSide::South),
			(A, Tile::new(10, 12), PortSide::South),
			(A, Tile::new(11, 12), PortSide::South),
		]
	);
}

#[test]
fn arming_a_draw_tool_shows_a_crosshair() {
	let mut ed = editor();
	assert_eq!(ed.pointer(), Pointer::Default);
	key(&mut ed, Key::Char('f'), NONE);
	assert_eq!(ed.pointer(), Pointer::Crosshair);
	key(&mut ed, Key::Escape, NONE);
	assert_eq!(ed.pointer(), Pointer::Default);
}

#[test]
fn a_connected_port_arrow_is_marked_wired() {
	let mut ed = editor();
	place_building(&mut ed, "shredding_unit", 10, 10);
	place_building(&mut ed, "splitter", 10, 12);
	click(&mut ed, 10, 10, NONE);

	assert!(
		ed.port_arrows()
			.iter()
			.any(|&(id, port, wired)| { id == A && port.tile == Tile::new(10, 11) && wired })
	);
}

#[test]
fn a_drag_moves_the_arrows_to_where_the_facility_would_land() {
	let mut ed = editor();
	place_unit(&mut ed, 10, 10);
	hover(&mut ed, 10, 10);
	press(&mut ed, px(10, 10), Button::Primary, NONE);
	hover(&mut ed, 20, 10);
	let landing = [
		(A, Tile::new(19, 8), PortSide::South),
		(A, Tile::new(20, 8), PortSide::South),
		(A, Tile::new(21, 8), PortSide::South),
		(A, Tile::new(19, 12), PortSide::South),
		(A, Tile::new(20, 12), PortSide::South),
		(A, Tile::new(21, 12), PortSide::South),
	];
	assert_eq!(port_arrows(&ed), landing);
	release(&mut ed);
	assert_eq!(port_arrows(&ed), landing);
}
