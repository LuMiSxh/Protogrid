// SPDX-License-Identifier: MPL-2.0
//! Conduits that start or end anywhere: drawing, extending, cutting, copying and the share code.

use std::sync::Arc;

use protogrid_core::analysis::{Warning, analyze};
use protogrid_core::catalog::{BuildingDef, BuildingId, Catalog, Depot, Layer, Side};
use protogrid_core::{
	ConduitEnd, ConduitId, ConduitPart, Document, FacilityId, Op, Origin, Placement, PortRef, Rotation,
	Session, SheetId, Tile, TilePath, codec,
};

const SHEET: SheetId = SheetId(1);

fn session() -> Session {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let mut session = Session::new(catalog);
	let op = Op::AddSheet {
		name: "main".to_owned(),
		w: 40,
		h: 40,
	};
	session.call(Origin::User, op).expect("add sheet");
	session
}

/// The 4x4 bus a depot part attaches to in these fixtures.
const BUS: &str = "log_hongs_bus_source";

/// Places `building` and its bus for a depot part, part first so the part keeps its id.
fn place_building(session: &mut Session, building: &str, at: Tile, rotation: Rotation) -> FacilityId {
	let id = BuildingId(building.to_owned());
	let def = session
		.catalog()
		.building(&id)
		.expect("building is in the catalog");
	let part = Op::Place {
		sheet: SHEET,
		building: id,
		at,
		rotation,
		recipe: None,
	};
	if !matches!(def.depot, Some(Depot::Loader | Depot::Unloader)) {
		return session.call(Origin::User, part).expect("places").facilities[0];
	}
	for bus_at in bus_spots(def, at, rotation) {
		let bus = Op::Place {
			sheet: SHEET,
			building: BuildingId(BUS.to_owned()),
			at: bus_at,
			rotation: Rotation::Deg0,
			recipe: None,
		};
		let batch = Op::Batch {
			ops: vec![part.clone(), bus],
		};
		if let Ok(outcome) = session.call(Origin::User, batch) {
			return outcome.facilities[0];
		}
	}
	panic!("no free Depot Bus spot for {building} at {at:?}");
}

/// The first spot tried is behind the part's port, then east and west and the remaining sides.
fn bus_spots(def: &BuildingDef, at: Tile, rotation: Rotation) -> Vec<Tile> {
	let placement = Placement { def, at, rotation };
	let footprint = placement.footprint();
	let port_side = placement.ports().next().map(|port| port.side);
	let mut sides = Vec::new();
	if let Some(behind) = port_side.map(Side::opposite) {
		sides.push(behind);
	}
	for side in [Side::East, Side::West, Side::North, Side::South] {
		if Some(side) != port_side && !sides.contains(&side) {
			sides.push(side);
		}
	}
	sides
		.into_iter()
		.map(|side| match side {
			Side::North => Tile::new(footprint.min.x - 1, footprint.min.y - 4),
			Side::South => Tile::new(footprint.min.x - 1, footprint.min.y + footprint.h),
			Side::East => Tile::new(footprint.min.x + footprint.w, footprint.min.y - 1),
			Side::West => Tile::new(footprint.min.x - 4, footprint.min.y - 1),
		})
		.collect()
}

/// The bus most recently placed by [`place_building`].
fn latest_bus(session: &Session) -> FacilityId {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	sheet
		.facilities
		.iter()
		.rev()
		.find_map(|(&id, facility)| (facility.building.0 == BUS).then_some(id))
		.expect("a bus was placed")
}

fn tiles(row: &[(i32, i32)]) -> Vec<Tile> {
	row.iter().map(|&(x, y)| Tile::new(x, y)).collect()
}

fn draw(session: &mut Session, layer: Layer, row: &[(i32, i32)]) -> ConduitId {
	let op = Op::Draw {
		sheet: SHEET,
		layer,
		from: None,
		to: None,
		path: TilePath::new(tiles(row)).expect("a path"),
	};
	session.call(Origin::User, op).expect("draws").conduits[0]
}

fn dangling(session: &Session) -> Vec<(ConduitId, ConduitEnd, Tile)> {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	analyze(sheet, session.catalog())
		.warnings
		.into_iter()
		.filter_map(|warning| match warning {
			Warning::DanglingEnd { conduit, end, tile } => Some((conduit, end, tile)),
			_ => None,
		})
		.collect()
}

#[test]
fn a_run_drawn_across_a_pipe_keeps_its_direction_through_the_bridge() {
	let mut session = session();
	let vertical = draw(
		&mut session,
		Layer::Pipe,
		&[(5, 3), (5, 4), (5, 5), (5, 6), (5, 7)],
	);
	let across = tiles(&[(3, 5), (4, 5), (5, 5), (6, 5), (7, 5)]);
	let mut ops = session
		.blueprint()
		.bridge_ops(session.catalog(), SHEET, Layer::Pipe, &across)
		.expect("a bridge for the crossing");
	ops.push(Op::Draw {
		sheet: SHEET,
		layer: Layer::Pipe,
		from: None,
		to: None,
		path: TilePath::new(across.clone()).expect("a path"),
	});
	let drawn = session
		.call(Origin::User, Op::Batch { ops })
		.expect("crosses on a bridge");
	let horizontal = drawn.conduits[0];
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(sheet.conduits[&horizontal].path.tiles(), across);
	assert_eq!(
		sheet.conduits[&vertical].path.tiles(),
		tiles(&[(5, 3), (5, 4), (5, 5), (5, 6), (5, 7)])
	);
}

#[test]
fn a_free_run_dangles_at_both_ends_until_another_run_continues_it() {
	let mut session = session();
	let first = draw(&mut session, Layer::Belt, &[(3, 3), (4, 3), (5, 3)]);
	assert_eq!(
		dangling(&session),
		[
			(first, ConduitEnd::From, Tile::new(3, 3)),
			(first, ConduitEnd::To, Tile::new(5, 3))
		]
	);

	let second = draw(&mut session, Layer::Belt, &[(6, 3), (7, 3)]);
	assert_eq!(
		dangling(&session),
		[
			(first, ConduitEnd::From, Tile::new(3, 3)),
			(second, ConduitEnd::To, Tile::new(7, 3))
		]
	);

	let pipe = draw(&mut session, Layer::Pipe, &[(0, 0)]);
	assert_eq!(
		dangling(&session).last(),
		Some(&(pipe, ConduitEnd::To, Tile::new(0, 0)))
	);
}

#[test]
fn extending_an_open_end_grows_the_run_in_flow_order() {
	let mut session = session();
	let run = draw(&mut session, Layer::Belt, &[(5, 5), (6, 5)]);
	let extend = |end, row: &[(i32, i32)]| Op::Extend {
		conduit: run,
		end,
		tiles: tiles(row),
		port: None,
	};
	session
		.call(Origin::User, extend(ConduitEnd::To, &[(7, 5), (7, 6)]))
		.expect("extends the tail");
	session
		.call(Origin::User, extend(ConduitEnd::From, &[(4, 5), (3, 5)]))
		.expect("extends the head");

	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(
		sheet.conduits[&run].path.tiles(),
		tiles(&[(3, 5), (4, 5), (5, 5), (6, 5), (7, 5), (7, 6)])
	);
}

#[test]
fn joining_two_conduits_merges_them_under_the_first_id_and_refuses_what_does_not_meet() {
	let mut session = session();
	let first = draw(&mut session, Layer::Belt, &[(1, 1), (2, 1)]);
	let second = draw(&mut session, Layer::Belt, &[(3, 1), (4, 1)]);
	let pipe = draw(&mut session, Layer::Pipe, &[(5, 1), (6, 1)]);
	let join = |first, second| Op::Join { first, second };

	assert!(session.call(Origin::User, join(first, first)).is_err());
	assert!(session.call(Origin::User, join(second, first)).is_err());
	assert!(session.call(Origin::User, join(second, pipe)).is_err());
	session.call(Origin::User, join(first, second)).expect("joins");

	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(sheet.conduits.len(), 2);
	assert_eq!(
		sheet.conduits[&first].path.tiles(),
		tiles(&[(1, 1), (2, 1), (3, 1), (4, 1)])
	);
	session.undo().expect("undo");
	assert_eq!(session.blueprint().sheet(SHEET).expect("sheet").conduits.len(), 3);
}

#[test]
fn cutting_a_middle_tile_leaves_two_dangling_runs() {
	let mut session = session();
	let run = draw(&mut session, Layer::Belt, &[(1, 1), (2, 1), (3, 1), (4, 1)]);
	let outcome = session
		.call(
			Origin::User,
			Op::CutTiles {
				conduit: run,
				tiles: tiles(&[(3, 1)]),
			},
		)
		.expect("cuts");

	let tail = outcome.conduits[0];
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(sheet.conduits[&run].path.tiles(), tiles(&[(1, 1), (2, 1)]));
	assert_eq!(sheet.conduits[&tail].path.tiles(), tiles(&[(4, 1)]));
	assert_eq!(
		dangling(&session),
		[
			(run, ConduitEnd::From, Tile::new(1, 1)),
			(run, ConduitEnd::To, Tile::new(2, 1)),
			(tail, ConduitEnd::From, Tile::new(4, 1)),
			(tail, ConduitEnd::To, Tile::new(4, 1)),
		]
	);
}

#[test]
fn a_tile_and_a_line_copy_and_paste_as_free_runs() {
	let mut session = session();
	let run = draw(&mut session, Layer::Belt, &[(1, 1), (2, 1), (3, 1)]);
	for (part, dy) in [
		(ConduitPart::Line(run), 5),
		(ConduitPart::Tile(run, Tile::new(2, 1)), 9),
	] {
		let clip = session.blueprint().copy_parts(&[], &[part]).expect("copies");
		session
			.call(
				Origin::User,
				Op::Paste {
					sheet: SHEET,
					dx: 0,
					dy,
					clip,
				},
			)
			.expect("pastes");
	}

	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let pasted: Vec<Vec<Tile>> = sheet
		.conduits
		.values()
		.skip(1)
		.map(|conduit| conduit.path.tiles().to_vec())
		.collect();
	assert_eq!(pasted, [tiles(&[(1, 6), (2, 6), (3, 6)]), tiles(&[(2, 10)])]);
}

#[test]
fn a_facility_copy_does_not_copy_its_attached_run_twice() {
	let mut session = session();
	let place = |session: &mut Session, building: &str, at: Tile| {
		place_building(session, building, at, Rotation::Deg0)
	};
	let source = place(&mut session, "unloader_1", Tile::new(4, 5));
	let sink = place(&mut session, "loader_1", Tile::new(4, 11));
	let path = TilePath::new(tiles(&[(5, 6), (5, 7), (5, 8), (5, 9), (5, 10)])).expect("a path");
	let draw = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: Some(PortRef {
			facility: source,
			port: 0,
		}),
		to: Some(PortRef {
			facility: sink,
			port: 0,
		}),
		path,
	};
	let run = session.call(Origin::User, draw).expect("draws").conduits[0];

	// A box over the pair takes the facilities and the belt tiles, which are the same run.
	let parts: Vec<ConduitPart> = tiles(&[(5, 6), (5, 7), (5, 8), (5, 9), (5, 10)])
		.into_iter()
		.map(|tile| ConduitPart::Tile(run, tile))
		.collect();
	let clip = session
		.blueprint()
		.copy_parts(&[source, sink], &parts)
		.expect("copies");

	assert_eq!(clip.conduits.len(), 1, "the attached run comes along once");
	assert!(clip.conduits[0].from.is_some() && clip.conduits[0].to.is_some());
	assert_eq!(
		clip.conduits[0].path.tiles(),
		tiles(&[(5, 6), (5, 7), (5, 8), (5, 9), (5, 10)])
	);
}

#[test]
fn copying_one_facility_leaves_its_run_to_a_building_behind() {
	let mut session = session();
	let place = |session: &mut Session, building: &str, at: Tile| {
		place_building(session, building, at, Rotation::Deg0)
	};
	let source = place(&mut session, "unloader_1", Tile::new(4, 5));
	let source_bus = latest_bus(&session);
	let sink = place(&mut session, "loader_1", Tile::new(4, 11));
	let path = TilePath::new(tiles(&[(5, 6), (5, 7), (5, 8), (5, 9), (5, 10)])).expect("a path");
	let draw = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: Some(PortRef {
			facility: source,
			port: 0,
		}),
		to: Some(PortRef {
			facility: sink,
			port: 0,
		}),
		path,
	};
	session.call(Origin::User, draw).expect("draws");

	let clip = session
		.blueprint()
		.copy(&[source, source_bus])
		.expect("copies the facility but not the run leaving it");
	assert!(clip.conduits.is_empty());
}

#[test]
fn selecting_the_tiles_of_a_run_into_a_building_left_behind_keeps_the_copied_end_wired() {
	let mut session = session();
	let place = |session: &mut Session, building: &str, at: Tile| {
		place_building(session, building, at, Rotation::Deg0)
	};
	let source = place(&mut session, "unloader_1", Tile::new(4, 5));
	let source_bus = latest_bus(&session);
	let sink = place(&mut session, "loader_1", Tile::new(4, 11));
	let path = TilePath::new(tiles(&[(5, 6), (5, 7), (5, 8), (5, 9), (5, 10)])).expect("a path");
	let draw = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: Some(PortRef {
			facility: source,
			port: 0,
		}),
		to: Some(PortRef {
			facility: sink,
			port: 0,
		}),
		path,
	};
	let run = session.call(Origin::User, draw).expect("draws").conduits[0];

	let parts = [Tile::new(5, 6), Tile::new(5, 7)].map(|tile| ConduitPart::Tile(run, tile));
	let clip = session
		.blueprint()
		.copy_parts(&[source, source_bus], &parts)
		.expect("copies the facility and the selected tiles");
	assert_eq!(clip.conduits.len(), 1);
	assert_eq!(
		(clip.conduits[0].from, clip.conduits[0].to),
		(Some(protogrid_core::ClipPort { facility: 0, port: 0 }), None)
	);
	assert_eq!(
		clip.conduits[0].path.tiles(),
		tiles(&[(5, 6), (5, 7)]),
		"only the selected stretch is copied"
	);
}

#[test]
fn moving_a_facility_carries_its_free_ended_run() {
	let mut session = session();
	let source = place_building(&mut session, "pump_1", Tile::new(5, 5), Rotation::Deg0);
	let path = TilePath::new(tiles(&[(8, 6), (9, 6), (10, 6)])).expect("a path");
	let draw = Op::Draw {
		sheet: SHEET,
		layer: Layer::Pipe,
		from: Some(PortRef {
			facility: source,
			port: 0,
		}),
		to: None,
		path,
	};
	let run = session.call(Origin::User, draw).expect("draws").conduits[0];

	session
		.call(
			Origin::User,
			Op::Move {
				facilities: vec![source],
				dx: 2,
				dy: 3,
			},
		)
		.expect("moves the pump");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let conduit = &sheet.conduits[&run];
	assert_eq!(conduit.path.tiles(), tiles(&[(10, 9), (11, 9), (12, 9)]));
	assert_eq!(
		(conduit.from, conduit.to),
		(
			Some(PortRef {
				facility: source,
				port: 0
			}),
			None
		)
	);
}

#[test]
fn copying_a_splitter_leaves_its_cut_stubs_behind() {
	let mut session = session();
	let run = draw(&mut session, Layer::Pipe, &[(1, 1), (2, 1), (3, 1)]);
	let inserted = Op::Insert {
		conduit: run,
		building: BuildingId("log_pipe_splitter".to_owned()),
		at: Tile::new(2, 1),
		rotation: Rotation::Deg0,
	};
	let unit = session.call(Origin::User, inserted).expect("inserts").facilities[0];

	let clip = session
		.blueprint()
		.copy(&[unit])
		.expect("copies the splitter alone");
	assert!(clip.conduits.is_empty(), "{:?}", clip.conduits);
}

#[test]
fn copying_a_facility_leaves_its_free_ended_run_behind() {
	let mut session = session();
	let place = |session: &mut Session, building: &str, at: Tile| {
		place_building(session, building, at, Rotation::Deg0)
	};
	let source = place(&mut session, "unloader_1", Tile::new(4, 5));
	let source_bus = latest_bus(&session);
	let path = TilePath::new(tiles(&[(5, 6), (5, 7)])).expect("a path");
	let draw = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: Some(PortRef {
			facility: source,
			port: 0,
		}),
		to: None,
		path,
	};
	session.call(Origin::User, draw).expect("draws");

	let clip = session
		.blueprint()
		.copy(&[source, source_bus])
		.expect("copies the facility but not its free-ended run");
	assert!(clip.conduits.is_empty());
}

#[test]
fn a_pasted_free_end_lands_on_a_port_and_wires_to_it() {
	let mut session = session();
	let splitter = place_building(
		&mut session,
		"log_pipe_splitter",
		Tile::new(10, 10),
		Rotation::Deg0,
	);
	let run = draw(&mut session, Layer::Pipe, &[(2, 9), (3, 9), (4, 9)]);
	let clip = session
		.blueprint()
		.copy_parts(&[], &[ConduitPart::Line(run)])
		.expect("copies the free run");

	session
		.call(
			Origin::User,
			Op::Paste {
				sheet: SHEET,
				dx: 6,
				dy: 0,
				clip,
			},
		)
		.expect("pastes");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let pasted = sheet.conduits.values().nth(1).expect("the pasted run");
	assert_eq!(
		(pasted.path.tiles().to_vec(), pasted.from, pasted.to),
		(
			tiles(&[(8, 9), (9, 9), (10, 9)]),
			None,
			Some(PortRef {
				facility: splitter,
				port: 0
			})
		)
	);
}

#[test]
fn a_pasted_free_end_that_misses_every_port_stays_free() {
	let mut session = session();
	place_building(
		&mut session,
		"log_pipe_splitter",
		Tile::new(10, 10),
		Rotation::Deg0,
	);
	let run = draw(&mut session, Layer::Pipe, &[(2, 9), (3, 9), (4, 9)]);
	let clip = session
		.blueprint()
		.copy_parts(&[], &[ConduitPart::Line(run)])
		.expect("copies the free run");

	session
		.call(
			Origin::User,
			Op::Paste {
				sheet: SHEET,
				dx: 6,
				dy: 5,
				clip,
			},
		)
		.expect("pastes");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let pasted = sheet.conduits.values().nth(1).expect("the pasted run");
	assert_eq!(pasted.from, None);
	assert_eq!(pasted.to, None);
}

#[test]
fn selecting_a_run_into_a_building_left_behind_keeps_the_copied_end_wired() {
	let mut session = session();
	let place = |session: &mut Session, building: &str, at: Tile| {
		place_building(session, building, at, Rotation::Deg0)
	};
	let source = place(&mut session, "unloader_1", Tile::new(4, 5));
	let source_bus = latest_bus(&session);
	let sink = place(&mut session, "loader_1", Tile::new(4, 11));
	let path = TilePath::new(tiles(&[(5, 6), (5, 7), (5, 8), (5, 9), (5, 10)])).expect("a path");
	let draw = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: Some(PortRef {
			facility: source,
			port: 0,
		}),
		to: Some(PortRef {
			facility: sink,
			port: 0,
		}),
		path,
	};
	let run = session.call(Origin::User, draw).expect("draws").conduits[0];

	let clip = session
		.blueprint()
		.copy_parts(&[source, source_bus], &[ConduitPart::Line(run)])
		.expect("copies the facility and the explicitly selected run");
	assert_eq!(clip.conduits.len(), 1);
	assert_eq!(
		(clip.conduits[0].from, clip.conduits[0].to),
		(Some(protogrid_core::ClipPort { facility: 0, port: 0 }), None)
	);

	let pasted = session
		.call(
			Origin::User,
			Op::Paste {
				sheet: SHEET,
				dx: 10,
				dy: 0,
				clip,
			},
		)
		.expect("pastes");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let conduit = &sheet.conduits[&pasted.conduits[0]];
	assert_eq!(
		(conduit.from, conduit.to),
		(
			Some(PortRef {
				facility: pasted.facilities[0],
				port: 0
			}),
			None
		)
	);
}

#[test]
fn a_pasted_facility_pair_keeps_its_copied_run_connected() {
	let mut session = session();
	let place = |session: &mut Session, building: &str, at: Tile| {
		place_building(session, building, at, Rotation::Deg0)
	};
	let source = place(&mut session, "unloader_1", Tile::new(4, 5));
	let source_bus = latest_bus(&session);
	let sink = place(&mut session, "loader_1", Tile::new(4, 11));
	let sink_bus = latest_bus(&session);
	let path = TilePath::new(tiles(&[(5, 6), (5, 7), (5, 8), (5, 9), (5, 10)])).expect("a path");
	let draw = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: Some(PortRef {
			facility: source,
			port: 0,
		}),
		to: Some(PortRef {
			facility: sink,
			port: 0,
		}),
		path,
	};
	session.call(Origin::User, draw).expect("draws");

	let clip = session
		.blueprint()
		.copy(&[source, source_bus, sink, sink_bus])
		.expect("copies both facilities and their run");
	let pasted = session
		.call(
			Origin::User,
			Op::Paste {
				sheet: SHEET,
				dx: 10,
				dy: 0,
				clip,
			},
		)
		.expect("pastes");

	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let conduit = &sheet.conduits[&pasted.conduits[0]];
	assert_eq!(
		conduit.from,
		Some(PortRef {
			facility: pasted.facilities[0],
			port: 0
		})
	);
	assert_eq!(
		conduit.to,
		Some(PortRef {
			facility: pasted.facilities[2],
			port: 0
		})
	);
	assert_eq!(
		conduit.path.tiles(),
		tiles(&[(15, 6), (15, 7), (15, 8), (15, 9), (15, 10)])
	);
}

#[test]
fn copied_tiles_of_one_run_keep_their_stretches() {
	let mut session = session();
	let run = draw(
		&mut session,
		Layer::Belt,
		&[(1, 1), (2, 1), (3, 1), (4, 1), (5, 1)],
	);
	let parts = [(4, 1), (1, 1), (2, 1)].map(|(x, y)| ConduitPart::Tile(run, Tile::new(x, y)));
	let clip = session.blueprint().copy_parts(&[], &parts).expect("copies");

	let copied: Vec<Vec<Tile>> = clip.conduits.iter().map(|c| c.path.tiles().to_vec()).collect();
	assert_eq!(copied, [tiles(&[(1, 1), (2, 1)]), tiles(&[(4, 1)])]);
	assert!(clip.conduits.iter().all(|c| c.from.is_none() && c.to.is_none()));
}

#[test]
fn free_ends_survive_the_share_code() {
	let mut session = session();
	draw(&mut session, Layer::Pipe, &[(7, 7), (8, 7)]);
	let code = codec::encode(&session.document()).expect("encodes");
	let decoded: Document = codec::decode(&code).expect("decodes");

	let conduit = decoded
		.blueprint
		.sheet(SHEET)
		.expect("sheet")
		.conduits
		.values()
		.next()
		.expect("a conduit")
		.clone();
	assert_eq!(
		(conduit.layer, conduit.from, conduit.to),
		(Layer::Pipe, None, None)
	);
	assert_eq!(conduit.path.tiles(), tiles(&[(7, 7), (8, 7)]));
}

#[test]
fn a_save_from_before_free_ends_still_loads() {
	let mut session = session();
	draw(&mut session, Layer::Belt, &[(2, 2)]);
	let mut json = serde_json::to_value(session.document()).expect("serializes");
	let conduits = json
		.pointer_mut("/blueprint/sheets/1/conduits")
		.expect("conduits");
	conduits["2"]["from"] = serde_json::json!({ "facility": 9, "port": 0 });
	let loaded: Document = serde_json::from_value(json).expect("loads");
	let conduit = &loaded.blueprint.sheet(SHEET).expect("sheet").conduits[&ConduitId(2)];
	assert_eq!(conduit.from.map(|port| port.facility.0), Some(9));
}
