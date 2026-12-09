// SPDX-License-Identifier: MPL-2.0
//! Conduits that start or end anywhere: drawing, extending, cutting, copying and the share code.

use protogrid_core::analysis::{Warning, analyze};
use protogrid_core::catalog::{BuildingId, Layer};
use protogrid_core::{
	ConduitEnd, ConduitId, ConduitPart, Document, Error, FacilityId, Op, Origin, PathError, PortRef,
	Rotation, Session, Tile, TilePath, codec,
};

mod support;
use support::{BUS, SHEET};

/// The sheet "copy-belt-pair": an unloader at (4, 5) and a loader at (4, 11), each with its bus, and
/// the belt from the unloader's port to the loader's down x = 5.
struct BeltPair {
	session: Session,
	source: FacilityId,
	source_bus: FacilityId,
	sink: FacilityId,
	sink_bus: FacilityId,
	run: ConduitId,
}

fn belt_pair() -> BeltPair {
	let session = support::session("copy-belt-pair");
	let buses = support::all(&session, BUS);
	BeltPair {
		source: support::at(&session, (4, 5)),
		source_bus: buses[0],
		sink: support::at(&session, (4, 11)),
		sink_bus: buses[1],
		run: only_run(&session),
		session,
	}
}

fn only_run(session: &Session) -> ConduitId {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	*sheet.conduits.keys().next().expect("the sheet's run")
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
	let mut session = support::blank(40, 40);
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
	let mut session = support::blank(40, 40);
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
	let mut session = support::blank(40, 40);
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
	let mut session = support::blank(40, 40);
	let first = draw(&mut session, Layer::Belt, &[(1, 1), (2, 1)]);
	let second = draw(&mut session, Layer::Belt, &[(3, 1), (4, 1)]);
	let pipe = draw(&mut session, Layer::Pipe, &[(5, 1), (6, 1)]);
	let join = |first, second| Op::Join { first, second };

	assert!(matches!(
		session.call(Origin::User, join(first, first)),
		Err(Error::SelfJoin(conduit)) if conduit == first
	));
	assert!(matches!(
		session.call(Origin::User, join(second, first)),
		Err(Error::Path(PathError::NotAdjacent { index: 2 }))
	));
	assert!(matches!(
		session.call(Origin::User, join(second, pipe)),
		Err(Error::JoinLayers { first: a, second: b }) if (a, b) == (second, pipe)
	));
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
	let mut session = support::blank(40, 40);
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
	let mut session = support::blank(40, 40);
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
	let BeltPair {
		session,
		source,
		sink,
		run,
		..
	} = belt_pair();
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
fn selecting_a_run_into_a_building_left_behind_keeps_the_copied_end_wired() {
	let run = belt_pair().run;
	let cases: [(Vec<ConduitPart>, Vec<Tile>); 2] = [
		(
			vec![ConduitPart::Line(run)],
			tiles(&[(5, 6), (5, 7), (5, 8), (5, 9), (5, 10)]),
		),
		(
			[Tile::new(5, 6), Tile::new(5, 7)]
				.map(|tile| ConduitPart::Tile(run, tile))
				.to_vec(),
			tiles(&[(5, 6), (5, 7)]),
		),
	];
	for (parts, path) in cases {
		let BeltPair {
			mut session,
			source,
			source_bus,
			..
		} = belt_pair();
		let clip = session
			.blueprint()
			.copy_parts(&[source, source_bus], &parts)
			.expect("copies the facility and the selected parts");
		assert_eq!(clip.conduits.len(), 1);
		assert_eq!(
			(clip.conduits[0].from, clip.conduits[0].to),
			(Some(protogrid_core::ClipPort { facility: 0, port: 0 }), None)
		);
		assert_eq!(
			clip.conduits[0].path.tiles(),
			path,
			"only the selected parts are copied"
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
}

#[test]
fn moving_a_facility_carries_its_free_ended_run() {
	let mut session = support::session("move-pump-run");
	let source = support::at(&session, (5, 5));
	let run = *session
		.blueprint()
		.sheet(SHEET)
		.expect("sheet")
		.conduits
		.keys()
		.next()
		.expect("the pump's run");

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
	let mut session = support::blank(40, 40);
	let run = draw(&mut session, Layer::Pipe, &[(1, 1), (2, 1), (3, 1)]);
	let inserted = Op::Insert {
		conduit: run,
		building: BuildingId("pipe_splitter".to_owned()),
		at: Tile::new(2, 1),
		rotation: Rotation::Deg0,
	};
	let unit = session.call(Origin::User, inserted).expect("inserts").facilities[0];

	let clip = session
		.blueprint()
		.copy(&[unit])
		.expect("copies the splitter alone");
	assert_eq!(
		clip.facilities
			.iter()
			.map(|facility| facility.building.0.as_str())
			.collect::<Vec<_>>(),
		["pipe_splitter"]
	);
	assert_eq!(clip.conduits, []);
	assert!(clip.undergrounds.is_empty());
}

#[test]
fn copying_a_facility_and_its_bus_leaves_the_run_behind() {
	for name in ["copy-belt-pair", "copy-belt-free-end"] {
		let session = support::session(name);
		let source = support::at(&session, (4, 5));
		let source_bus = support::all(&session, BUS)[0];

		let clip = session
			.blueprint()
			.copy(&[source, source_bus])
			.expect("copies the facility but not the run leaving it");
		assert!(clip.conduits.is_empty(), "{name}");
	}
}

#[test]
fn a_pasted_free_end_wires_to_the_port_it_lands_on_and_stays_free_otherwise() {
	let splitter = support::at(&support::session("paste-run-by-splitter"), (10, 10));
	let cases = [
		(
			6,
			0,
			tiles(&[(8, 9), (9, 9), (10, 9)]),
			Some(PortRef {
				facility: splitter,
				port: 0,
			}),
		),
		(6, 5, tiles(&[(8, 14), (9, 14), (10, 14)]), None),
	];
	for (dx, dy, path, to) in cases {
		let mut session = support::session("paste-run-by-splitter");
		let run = only_run(&session);
		let clip = session
			.blueprint()
			.copy_parts(&[], &[ConduitPart::Line(run)])
			.expect("copies the free run");

		session
			.call(
				Origin::User,
				Op::Paste {
					sheet: SHEET,
					dx,
					dy,
					clip,
				},
			)
			.expect("pastes");
		let sheet = session.blueprint().sheet(SHEET).expect("sheet");
		let pasted = sheet.conduits.values().nth(1).expect("the pasted run");
		assert_eq!(
			(pasted.path.tiles().to_vec(), pasted.from, pasted.to),
			(path, None, to),
			"paste offset ({dx}, {dy})"
		);
	}
}

#[test]
fn a_pasted_facility_pair_keeps_its_copied_run_connected() {
	let BeltPair {
		mut session,
		source,
		source_bus,
		sink,
		sink_bus,
		..
	} = belt_pair();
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
	let mut session = support::blank(40, 40);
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
	let mut session = support::blank(40, 40);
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
	let mut session = support::blank(40, 40);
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

/// A section of the Depot Bus linked to a port, as the game needs: the port at (10, 10), 4x4, and the
/// section below it.
fn depot_bus_section(session: &mut Session) -> FacilityId {
	support::place(session, SHEET, "depot_bus_port", (10, 10));
	support::place(session, SHEET, "depot_bus_section", (10, 14))
}

fn draw_op(layer: Layer, row: &[(i32, i32)]) -> Op {
	Op::Draw {
		sheet: SHEET,
		layer,
		from: None,
		to: None,
		path: TilePath::new(tiles(row)).expect("a path"),
	}
}

/// The depot pieces conduits meet: a bus section linked to its port, a loader and an unloader.
fn depot_pieces(session: &mut Session) -> [FacilityId; 3] {
	[
		depot_bus_section(session),
		support::place(session, SHEET, "depot_loader", (20, 10)),
		support::place(session, SHEET, "depot_unloader", (30, 10)),
	]
}

#[test]
fn a_pipe_runs_over_depot_bus_sections_loaders_and_unloaders() {
	for (column, row) in [(10, 16), (20, 10), (30, 10)] {
		let mut session = support::blank(40, 40);
		depot_pieces(&mut session);
		let path = [(column - 1, row), (column, row), (column + 1, row)];
		let result = session.call(Origin::User, draw_op(Layer::Pipe, &path));
		assert!(result.is_ok(), "({column}, {row}): unexpected {result:?}");
	}
}

#[test]
fn a_belt_cannot_be_drawn_over_depot_bus_sections_loaders_or_unloaders() {
	let mut session = support::blank(40, 40);
	let pieces = depot_pieces(&mut session);
	for (part, (column, row)) in pieces.into_iter().zip([(10, 16), (20, 10), (30, 10)]) {
		let path = [(column - 1, row), (column, row), (column + 1, row)];
		let result = session.call(Origin::User, draw_op(Layer::Belt, &path));
		assert!(
			matches!(
				&result,
				Err(Error::BlockedByFacility { facility, tile, .. })
					if *facility == part && *tile == Tile::new(column, row)
			),
			"({column}, {row}): unexpected {result:?}"
		);
	}
}

#[test]
fn a_belt_cannot_be_drawn_over_an_item_control_port() {
	let mut session = support::blank(40, 40);
	support::place(&mut session, SHEET, "item_control_port", (10, 10));
	let result = session.call(Origin::User, draw_op(Layer::Belt, &[(9, 10), (10, 10), (11, 10)]));
	assert!(
		matches!(result, Err(Error::BlockedByFacility { .. })),
		"unexpected {result:?}"
	);
}
