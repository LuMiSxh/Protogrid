// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::{ConduitId, PathError};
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
