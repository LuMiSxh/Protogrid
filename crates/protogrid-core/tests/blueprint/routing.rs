// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::{ConduitEnd, ConduitId, PathError};
use serde_json::json;

#[test]
fn conduit_rules() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // 2: belt out on tile (2, 0), outside (3, 0)
	let bin1 = place(&mut session, "bin", 5, 2); // 3: belt in, outside (4, 2)
	let b = place(&mut session, "crusher", 0, 2); // 4: belt out outside (3, 2)
	let bin2 = place(&mut session, "bin", 5, 0); // 5: belt in, outside (4, 0)
	let pump = place(&mut session, "pump", 3, 1); // 6: pipe out, outside (4, 1)
	let tank = place(&mut session, "tank", 6, 1); // 7: pipe in, outside (5, 1)

	let first = belt(a, 1, bin1, 0, &[(3, 0), (4, 0), (4, 1), (4, 2)]);
	assert_eq!(session.call(Origin::User, first).expect("belt").conduits[0].0, 8);

	let pipe = Op::Connect {
		layer: Layer::Pipe,
		from: PortRef {
			facility: pump,
			port: 0,
		},
		to: PortRef {
			facility: tank,
			port: 0,
		},
		path: path(&[(4, 1), (5, 1)]),
	};
	session
		.call(Origin::User, pipe)
		.expect("a pipe may share a tile with a belt");

	let crossing = belt(b, 1, bin2, 0, &[(3, 2), (3, 1), (3, 0), (4, 0)]);
	assert_matches!(
		session.call(Origin::User, crossing),
		Err(Error::BlockedByFacility {
			facility: FacilityId(6),
			tile: Tile { x: 3, y: 1 },
			..
		})
	);
	let crossing = belt(b, 1, bin2, 0, &[(3, 2), (3, 3), (4, 3), (4, 2)]);
	assert_matches!(
		session.call(Origin::User, crossing),
		Err(Error::EndpointMismatch {
			expected: Tile { x: 4, y: 0 },
			found: Tile { x: 4, y: 2 },
			..
		})
	);
	let shared = belt(b, 1, bin2, 0, &[(3, 2), (4, 2), (4, 1), (4, 0)]);
	assert_matches!(
		session.call(Origin::User, shared),
		Err(Error::TileOccupied {
			layer: Layer::Belt,
			tile: Tile { x: 4, y: 2 },
			..
		})
	);
	let busy = belt(a, 1, bin2, 0, &[(3, 0), (4, 0)]);
	assert_matches!(
		session.call(Origin::User, busy),
		Err(Error::PortBusy {
			port: PortRef {
				facility: FacilityId(2),
				port: 1
			},
			..
		})
	);
	let wrong_layer = Op::Connect {
		layer: Layer::Pipe,
		from: PortRef { facility: b, port: 1 },
		to: PortRef {
			facility: bin2,
			port: 0,
		},
		path: path(&[(3, 2)]),
	};
	assert_matches!(
		session.call(Origin::User, wrong_layer),
		Err(Error::WrongLayer {
			layer: Layer::Pipe,
			port: PortRef {
				facility: FacilityId(4),
				port: 1
			},
			..
		})
	);
}

#[test]
fn input_port_cannot_start_a_conduit() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0);
	let bin = place(&mut session, "bin", 5, 0);
	// Port 0 of the crusher is its belt input on the west, outside tile (-1, 1).
	let result = session.call(Origin::User, belt(bin, 0, a, 0, &[(4, 0), (4, 1)]));
	assert_matches!(
		result,
		Err(Error::WrongFlow {
			port: PortRef {
				facility: FacilityId(3),
				port: 0
			},
			expected: Flow::Output,
			..
		})
	);
}

#[test]
fn tile_path_requires_orthogonal_steps_without_repeats() {
	let tiles = |points: &[(i32, i32)]| points.iter().map(|&(x, y)| tile(x, y)).collect::<Vec<_>>();
	assert_eq!(TilePath::new(vec![]), Err(PathError::Empty));
	assert_eq!(
		TilePath::new(tiles(&[(0, 0), (1, 1)])),
		Err(PathError::NotAdjacent { index: 1 })
	);
	assert_eq!(
		TilePath::new(tiles(&[(0, 0), (0, 1), (0, 3)])),
		Err(PathError::NotAdjacent { index: 2 })
	);
	assert_eq!(
		TilePath::new(tiles(&[(0, 0), (1, 0), (1, 1), (0, 1), (0, 0)])),
		Err(PathError::Revisit(tile(0, 0)))
	);
	let from_json = serde_json::from_value::<TilePath>(json!([{ "x": 0, "y": 0 }, { "x": 2, "y": 0 }]));
	assert!(from_json.is_err(), "deserializing must re-validate");
}

#[test]
fn routes_take_the_shortest_path_with_the_fewest_bends_around_facilities() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // 2: belt out on tile (2, 0), outside (3, 0)
	let (bp, catalog) = (session.blueprint(), session.catalog());
	assert_eq!(
		bp.route_from(catalog, out_port(a, 1), tile(4, 5))
			.expect("open ground"),
		path(&[(3, 0), (4, 0), (4, 1), (4, 2), (4, 3), (4, 4), (4, 5)])
	);

	place(&mut session, "tank", 4, 0); // 3: covers (4, 0) and (5, 0)
	let (bp, catalog) = (session.blueprint(), session.catalog());
	assert_eq!(
		bp.route_from(catalog, out_port(a, 1), tile(6, 0))
			.expect("around the tank"),
		path(&[(3, 0), (3, 1), (4, 1), (5, 1), (6, 1), (6, 0)])
	);
	assert_matches!(
		bp.route_from(catalog, out_port(a, 1), tile(4, 0)),
		Err(Error::NoRoute {
			from: Tile { x: 3, y: 0 },
			to: Tile { x: 4, y: 0 }
		})
	);
}

#[test]
fn connection_orders_ports_and_rejects_what_cannot_link() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // 2: belt out, outside (3, 0)
	let bin1 = place(&mut session, "bin", 5, 2); // 3: belt in, outside (4, 2)
	let b = place(&mut session, "crusher", 0, 2); // 4: belt out, outside (3, 2)
	let bin2 = place(&mut session, "bin", 5, 0); // 5: belt in, outside (4, 0)
	let tank = place(&mut session, "tank", 7, 5); // 6: pipe in

	// Given input first, the link still runs from the output.
	let connection = session
		.blueprint()
		.connection(session.catalog(), out_port(bin1, 0), out_port(a, 1))
		.expect("output and input of one layer");
	assert_eq!(connection.layer, Layer::Belt);
	assert_eq!(
		(connection.from, connection.to),
		(out_port(a, 1), out_port(bin1, 0))
	);
	assert_eq!(connection.path, path(&[(3, 0), (4, 0), (4, 1), (4, 2)]));
	session.call(Origin::User, connection.into()).expect("commit");

	let (bp, catalog) = (session.blueprint(), session.catalog());
	assert_matches!(
		bp.connection(catalog, out_port(b, 1), out_port(bin2, 0)),
		Err(Error::NoRoute {
			from: Tile { x: 3, y: 2 },
			to: Tile { x: 4, y: 0 }
		})
	);
	assert_matches!(
		bp.connection(catalog, out_port(a, 1), out_port(bin2, 0)),
		Err(Error::PortOccupied {
			port: PortRef {
				facility: FacilityId(2),
				port: 1
			},
			existing: ConduitId(7)
		})
	);
	assert_matches!(
		bp.connection(catalog, out_port(bin2, 0), out_port(bin1, 0)),
		Err(Error::SameFlow { .. })
	);
	assert_matches!(
		bp.connection(catalog, out_port(b, 1), out_port(tank, 0)),
		Err(Error::LayerMismatch { .. })
	);
}

#[test]
fn belts_and_pipes_route_straight_over_each_other() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // 2: belt out, outside (3, 0)
	let bin = place(&mut session, "bin", 5, 0); // 3: belt in, outside (4, 0)
	let pump = place(&mut session, "pump", 3, 5); // 4: pipe out, outside (4, 5)
	let tank = place(&mut session, "tank", 7, 5); // 5: pipe in, outside (6, 5)
	let b = place(&mut session, "crusher", 0, 7); // 6: belt out, outside (3, 7)
	let spare = place(&mut session, "pump", 3, 3); // 7: unused pipe out, outside (4, 3)

	let belt = session
		.blueprint()
		.connection(session.catalog(), out_port(a, 1), out_port(bin, 0))
		.expect("belt");
	session.call(Origin::User, belt.into()).expect("commit belt");
	let pipe = session
		.blueprint()
		.connection(session.catalog(), out_port(pump, 0), out_port(tank, 0))
		.expect("pipe");
	session.call(Origin::User, pipe.into()).expect("commit pipe");

	let (bp, catalog) = (session.blueprint(), session.catalog());
	// The pipe may end on the belt's tile (4, 0) ...
	assert_eq!(
		bp.route_from(catalog, out_port(spare, 0), tile(4, 0))
			.expect("pipe over belt"),
		path(&[(4, 3), (4, 2), (4, 1), (4, 0)])
	);
	// ... and the belt on the pipe's tile (5, 5).
	assert_eq!(
		bp.route_from(catalog, out_port(b, 1), tile(5, 5))
			.expect("belt over pipe"),
		path(&[(3, 7), (4, 7), (5, 7), (5, 6), (5, 5)])
	);
}

#[test]
fn auto_connect_places_the_bridges_and_the_run_in_one_step() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // output outside (3, 0)
	let bin = place(&mut session, "bin", 3, 5); // input outside (2, 5)
	let c = place(&mut session, "crusher", 0, 2); // output outside (3, 2)
	let d = place(&mut session, "bin", 9, 2); // input outside (8, 2)
	session
		.call(
			Origin::User,
			belt(c, 1, d, 0, &[(3, 2), (4, 2), (5, 2), (6, 2), (7, 2), (8, 2)]),
		)
		.expect("crossing belt");

	let outcome = session
		.call(
			Origin::User,
			Op::AutoConnect {
				from: out_port(a, 1),
				to: out_port(bin, 0),
				waypoints: Vec::new(),
				max_length: None,
			},
		)
		.expect("auto connect");
	assert_eq!(outcome.conduits.len(), 1);
	assert_eq!(outcome.facilities.len(), 1);
	let (_, bridge) = session
		.blueprint()
		.facility(outcome.facilities[0])
		.expect("bridge");
	assert_eq!(bridge.building, BuildingId("log_connector".to_owned()));
	assert_eq!(bridge.at.y, 2);
	assert!(
		(3..=8).contains(&bridge.at.x),
		"the bridge lies on the crossing belt: {}",
		bridge.at.x
	);
}

fn auto_connect_op(from: PortRef, to: PortRef, waypoints: &[(i32, i32)], max_length: Option<u32>) -> Op {
	Op::AutoConnect {
		from,
		to,
		waypoints: waypoints.iter().map(|&(x, y)| tile(x, y)).collect(),
		max_length,
	}
}

#[test]
fn auto_connect_passes_the_waypoints_without_reusing_a_tile() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // output outside (3, 0)
	let bin = place(&mut session, "bin", 5, 0); // input outside (4, 0)

	session
		.call(
			Origin::User,
			auto_connect_op(out_port(a, 1), out_port(bin, 0), &[(3, 3)], None),
		)
		.expect("auto connect via a waypoint");

	let conduit = session
		.blueprint()
		.sheet(SHEET)
		.expect("sheet")
		.conduits
		.values()
		.next();
	assert_eq!(
		conduit.expect("conduit").path,
		path(&[(3, 0), (3, 1), (3, 2), (3, 3), (4, 3), (4, 2), (4, 1), (4, 0)])
	);
}

#[test]
fn auto_connect_refuses_a_route_longer_than_max_length() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0);
	let bin = place(&mut session, "bin", 5, 0);

	assert_matches!(
		session.call(
			Origin::User,
			auto_connect_op(out_port(a, 1), out_port(bin, 0), &[], Some(1))
		),
		Err(Error::RouteTooLong {
			from: Tile { x: 3, y: 0 },
			to: Tile { x: 4, y: 0 },
			length: 2,
			max: 1,
		})
	);
	assert_matches!(
		session.call(
			Origin::User,
			auto_connect_op(out_port(a, 1), out_port(bin, 0), &[(3, 3)], Some(7))
		),
		Err(Error::RouteTooLong {
			length: 8,
			max: 7,
			..
		})
	);
	assert!(
		session
			.blueprint()
			.sheet(SHEET)
			.expect("sheet")
			.conduits
			.is_empty()
	);
	session
		.call(
			Origin::User,
			auto_connect_op(out_port(a, 1), out_port(bin, 0), &[], Some(2)),
		)
		.expect("a route of exactly max_length tiles");
}

#[test]
fn a_detour_outside_the_search_margin_is_no_route() {
	let mut session = Session::new(catalog());
	let sheet = Op::AddSheet {
		name: "wide".to_owned(),
		w: 100,
		h: 100,
		margin: None,
	};
	session.call(Origin::User, sheet).expect("add sheet");
	let a = place(&mut session, "crusher", 0, 50); // belt out, outside (3, 50)
	// A wall at x = 6 over the whole search box, y 26..=74; going round it needs y 25 or 75.
	let wall = Op::Batch {
		ops: (26..=74).map(|y| place_op("bin", 6, y)).collect(),
	};
	session.call(Origin::User, wall).expect("wall");
	assert_matches!(
		session
			.blueprint()
			.route_from(session.catalog(), out_port(a, 1), tile(10, 50)),
		Err(Error::NoRoute {
			from: Tile { x: 3, y: 50 },
			to: Tile { x: 10, y: 50 }
		})
	);
}

fn draw(session: &mut Session, tiles: &[(i32, i32)]) -> ConduitId {
	let op = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: None,
		to: None,
		path: path(tiles),
	};
	session.call(Origin::User, op).expect("draw").conduits[0]
}

#[test]
fn an_open_end_is_found_by_layer_and_tile_and_never_on_a_port() {
	let mut session = new_session();
	connected_pair(&mut session);
	let free = draw(&mut session, &[(3, 3), (4, 3)]);
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");

	assert_eq!(
		sheet.open_end_at(Layer::Belt, tile(3, 3)),
		Some((free, ConduitEnd::From))
	);
	assert_eq!(
		sheet.open_end_at(Layer::Belt, tile(4, 3)),
		Some((free, ConduitEnd::To))
	);
	assert_eq!(sheet.open_end_at(Layer::Belt, tile(6, 6)), None);
	assert_eq!(sheet.open_end_at(Layer::Pipe, tile(4, 3)), None);
	assert_eq!(sheet.open_end_at(Layer::Belt, tile(3, 0)), None);
}

#[test]
fn an_open_end_routes_onto_another_open_end() {
	let mut session = new_session();
	let run = draw(&mut session, &[(3, 1), (3, 2)]);
	draw(&mut session, &[(8, 6), (8, 7)]);
	assert_eq!(
		session
			.blueprint()
			.route_open_end(session.catalog(), run, ConduitEnd::To, tile(8, 6))
			.expect("onto the open end"),
		[
			tile(3, 3),
			tile(3, 4),
			tile(3, 5),
			tile(3, 6),
			tile(4, 6),
			tile(5, 6),
			tile(6, 6),
			tile(7, 6),
			tile(8, 6)
		]
	);
}

#[test]
fn a_jump_over_a_bridge_costs_every_tile_it_covers() {
	let mut session = new_session();
	let run = draw(&mut session, &[(3, 1), (3, 2)]); // heads south
	place(&mut session, "log_connector", 5, 2);
	// Down then across has one bend; across the bridge then down has two.
	assert_eq!(
		session
			.blueprint()
			.route_open_end(session.catalog(), run, ConduitEnd::To, tile(7, 4))
			.expect("down then across"),
		[
			tile(3, 3),
			tile(3, 4),
			tile(4, 4),
			tile(5, 4),
			tile(6, 4),
			tile(7, 4)
		]
	);
}

#[test]
fn only_the_straight_tiles_of_a_conduit_need_a_bridge() {
	let mut session = new_session();
	let tiles = [(3, 3), (4, 3), (4, 4), (5, 4), (6, 4), (6, 5)];
	draw(&mut session, &tiles);
	let ops = session
		.blueprint()
		.bridge_ops(
			session.catalog(),
			SHEET,
			Layer::Belt,
			&tiles.map(|(x, y)| tile(x, y)),
		)
		.expect("bridge ops");
	assert_eq!(ops, [place_op("log_connector", 5, 4)]);
}

#[test]
fn a_conduit_over_a_bridge_needs_no_second_bridge() {
	let mut session = new_session();
	place(&mut session, "log_connector", 4, 3);
	draw(&mut session, &[(3, 3), (4, 3), (5, 3)]);
	let ops = session
		.blueprint()
		.bridge_ops(session.catalog(), SHEET, Layer::Belt, &[tile(4, 3)])
		.expect("bridge ops");
	assert_eq!(ops, []);
}

#[test]
fn a_run_starting_on_a_blocked_tile_is_no_route() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // belt out, outside (3, 0)
	place(&mut session, "pump", 3, 0);
	assert_matches!(
		session
			.blueprint()
			.route_from(session.catalog(), out_port(a, 1), tile(6, 5)),
		Err(Error::NoRoute {
			from: Tile { x: 3, y: 0 },
			to: Tile { x: 6, y: 5 }
		})
	);
}

#[test]
fn a_detour_beyond_the_search_margin_sideways_is_no_route() {
	let mut session = Session::new(catalog());
	let sheet = Op::AddSheet {
		name: "wide".to_owned(),
		w: 100,
		h: 100,
		margin: None,
	};
	session.call(Origin::User, sheet).expect("add sheet");
	// A wall at y = 13 over the whole search box, x 29..=77; going round it needs x 28 or 78.
	let wall = Op::Batch {
		ops: (29..=77).map(|x| place_op("bin", x, 13)).collect(),
	};
	session.call(Origin::User, wall).expect("wall");
	assert_matches!(
		session
			.blueprint()
			.route_ground(session.catalog(), SHEET, Layer::Belt, tile(53, 10), tile(53, 16)),
		Err(Error::NoRoute {
			from: Tile { x: 53, y: 10 },
			to: Tile { x: 53, y: 16 }
		})
	);
}

#[test]
fn a_route_may_use_the_last_row_and_column_but_not_leave_the_sheet() {
	let ground = |wall: &[(i32, i32)], from: Tile, to: Tile| {
		let mut session = new_session();
		let ops = wall.iter().map(|&(x, y)| place_op("bin", x, y)).collect();
		session.call(Origin::User, Op::Batch { ops }).expect("wall");
		session
			.blueprint()
			.route_ground(session.catalog(), SHEET, Layer::Belt, from, to)
	};
	let column: Vec<_> = (0..9).map(|y| (5, y)).collect();
	let row: Vec<_> = (0..9).map(|x| (x, 5)).collect();

	assert_eq!(
		ground(&column, tile(3, 0), tile(7, 0)).expect("through the last row"),
		path(&[
			(3, 0),
			(3, 1),
			(3, 2),
			(3, 3),
			(3, 4),
			(3, 5),
			(3, 6),
			(3, 7),
			(3, 8),
			(3, 9),
			(4, 9),
			(5, 9),
			(6, 9),
			(7, 9),
			(7, 8),
			(7, 7),
			(7, 6),
			(7, 5),
			(7, 4),
			(7, 3),
			(7, 2),
			(7, 1),
			(7, 0)
		])
	);
	assert_eq!(
		ground(&row, tile(0, 3), tile(0, 7)).expect("through the last column"),
		path(&[
			(0, 3),
			(1, 3),
			(2, 3),
			(3, 3),
			(4, 3),
			(5, 3),
			(6, 3),
			(7, 3),
			(8, 3),
			(9, 3),
			(9, 4),
			(9, 5),
			(9, 6),
			(9, 7),
			(8, 7),
			(7, 7),
			(6, 7),
			(5, 7),
			(4, 7),
			(3, 7),
			(2, 7),
			(1, 7),
			(0, 7)
		])
	);
	let closed: Vec<_> = (0..10).map(|y| (5, y)).collect();
	assert_matches!(
		ground(&closed, tile(3, 0), tile(7, 0)),
		Err(Error::NoRoute { .. })
	);
	let closed: Vec<_> = (0..10).map(|x| (x, 5)).collect();
	assert_matches!(
		ground(&closed, tile(0, 3), tile(0, 7)),
		Err(Error::NoRoute { .. })
	);
}

#[test]
fn a_route_goes_round_the_near_end_of_a_wall() {
	let mut session = new_session();
	let wall = Op::Batch {
		ops: (3..=6).map(|y| place_op("bin", 5, y)).collect(),
	};
	session.call(Origin::User, wall).expect("wall");
	assert_eq!(
		session
			.blueprint()
			.route_ground(session.catalog(), SHEET, Layer::Belt, tile(2, 4), tile(8, 4))
			.expect("round the wall"),
		path(&[
			(2, 4),
			(2, 3),
			(2, 2),
			(3, 2),
			(4, 2),
			(5, 2),
			(6, 2),
			(7, 2),
			(8, 2),
			(8, 3),
			(8, 4)
		])
	);
}

#[test]
fn auto_connect_refuses_a_repeated_waypoint() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0);
	let bin = place(&mut session, "bin", 5, 0);

	assert_matches!(
		session.call(
			Origin::User,
			auto_connect_op(out_port(a, 1), out_port(bin, 0), &[(3, 3), (3, 3)], None)
		),
		Err(Error::RepeatedWaypoint {
			tile: Tile { x: 3, y: 3 }
		})
	);
}

#[test]
fn auto_connect_refuses_a_waypoint_on_the_start_tile() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // output outside (3, 0)
	let bin = place(&mut session, "bin", 5, 0);

	assert_matches!(
		session.call(
			Origin::User,
			auto_connect_op(out_port(a, 1), out_port(bin, 0), &[(3, 0)], None)
		),
		Err(Error::RepeatedWaypoint {
			tile: Tile { x: 3, y: 0 }
		})
	);
}

#[test]
fn auto_connect_refuses_a_waypoint_on_the_end_tile() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0);
	let bin = place(&mut session, "bin", 5, 0); // input outside (4, 0)

	assert_matches!(
		session.call(
			Origin::User,
			auto_connect_op(out_port(a, 1), out_port(bin, 0), &[(4, 0)], None)
		),
		Err(Error::RepeatedWaypoint {
			tile: Tile { x: 4, y: 0 }
		})
	);
}

#[test]
fn auto_connect_detours_round_a_later_waypoint_instead_of_crossing_it() {
	let mut session = new_session();
	let a = place(&mut session, "crusher", 0, 0); // output outside (3, 0)
	let bin = place(&mut session, "bin", 5, 1); // input outside (4, 1)

	session
		.call(
			Origin::User,
			auto_connect_op(out_port(a, 1), out_port(bin, 0), &[(3, 2), (3, 1)], None),
		)
		.expect("auto connect via two waypoints");

	let conduit = session
		.blueprint()
		.sheet(SHEET)
		.expect("sheet")
		.conduits
		.values()
		.next();
	assert_eq!(
		conduit.expect("conduit").path,
		path(&[
			(3, 0),
			(4, 0),
			(5, 0),
			(6, 0),
			(6, 1),
			(6, 2),
			(5, 2),
			(4, 2),
			(3, 2),
			(3, 1),
			(4, 1),
		])
	);
}
