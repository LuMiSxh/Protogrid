// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::{Clip, ConduitId};
use serde_json::json;

#[test]
fn batch_move_undoes_and_redoes_as_one_step() {
	let mut session = new_session();
	let (a, bin) = connected_pair(&mut session);
	let before = session.blueprint().clone();

	let batch = Op::Batch {
		ops: vec![
			Op::Move {
				facilities: vec![a, bin],
				dx: 1,
				dy: 2,
			},
			Op::AddComment {
				sheet: SHEET,
				at: tile(9, 9),
				text: "moved".to_owned(),
			},
		],
	};
	let outcome = session.call(Origin::Agent, batch).expect("batch");
	assert_eq!(outcome.comments.len(), 1);
	let after = session.blueprint().clone();
	let sheet = after.sheet(SHEET).expect("sheet");
	assert_eq!(sheet.facilities[&a].at, tile(1, 2));
	assert_eq!(sheet.facilities[&bin].at, tile(6, 2));
	let conduit = sheet.conduits.values().next().expect("conduit");
	assert_eq!(conduit.path.tiles(), [tile(4, 2), tile(5, 2)]);
	assert_eq!(
		(conduit.from, conduit.to),
		(Some(out_port(a, 1)), Some(out_port(bin, 0)))
	);
	assert_eq!(session.journal().last().expect("entry").origin, Origin::Agent);

	session.undo().expect("undo");
	assert_eq!(session.blueprint(), &before);
	session.redo().expect("redo");
	assert_eq!(session.blueprint(), &after);
	session.undo().expect("undo again");
	assert_eq!(session.blueprint(), &before);

	session
		.call(Origin::User, place_op("pump", 8, 8))
		.expect("new edit");
	assert_matches!(session.redo(), Err(Error::NothingToRedo));
}

#[test]
fn the_history_ends_show_as_can_undo_and_can_redo() {
	let mut session = new_session();
	assert!(session.can_undo());
	assert!(!session.can_redo());
	session.call(Origin::User, place_op("pump", 8, 8)).expect("place");
	assert!(session.can_undo());
	assert!(!session.can_redo());
	session.undo().expect("undo");
	assert!(session.can_undo());
	assert!(session.can_redo());
	session.undo().expect("undo the sheet");
	assert!(!session.can_undo());
	assert!(session.can_redo());
	session.redo().expect("redo the sheet");
	assert!(session.can_undo());
	assert!(session.can_redo());
	session.redo().expect("redo the pump");
	assert!(session.can_undo());
	assert!(!session.can_redo());
}

#[test]
fn rotating_a_connected_facility_frees_its_conduit_end_and_keeps_the_tiles() {
	let mut session = new_session();
	let (a, _) = connected_pair(&mut session);
	let before = session.blueprint().clone();

	session
		.call(
			Origin::User,
			Op::Rotate {
				facility: a,
				rotation: Rotation::Deg90,
			},
		)
		.expect("rotate");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let conduit = &sheet.conduits[&ConduitId(4)];
	assert_eq!(conduit.path.tiles(), [tile(3, 0), tile(4, 0)]);
	assert_eq!(conduit.from, None);
	assert_eq!(conduit.to, Some(out_port(FacilityId(3), 0)));

	session.undo().expect("undo");
	assert_eq!(session.blueprint(), &before);
}

#[test]
fn moving_one_end_of_a_conduit_frees_that_end_and_keeps_the_tiles() {
	let mut session = new_session();
	let (a, bin) = connected_pair(&mut session);
	let before = session.blueprint().clone();

	session
		.call(
			Origin::User,
			Op::Move {
				facilities: vec![bin],
				dx: 0,
				dy: 2,
			},
		)
		.expect("move");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(sheet.facilities[&bin].at, tile(5, 2));
	let conduit = &sheet.conduits[&ConduitId(4)];
	assert_eq!(conduit.path.tiles(), [tile(3, 0), tile(4, 0)]);
	assert_eq!(conduit.from, Some(out_port(a, 1)));
	assert_eq!(conduit.to, None);

	session.undo().expect("undo");
	assert_eq!(session.blueprint(), &before);
}

#[test]
fn a_move_off_the_sheet_fails_and_changes_nothing() {
	let mut session = new_session();
	let (a, bin) = connected_pair(&mut session);
	let before = session.blueprint().clone();

	let off_sheet = session.call(
		Origin::User,
		Op::Move {
			facilities: vec![a, bin],
			dx: 0,
			dy: 9,
		},
	);
	assert_matches!(off_sheet, Err(Error::OutOfSheet { .. }));
	assert_eq!(session.blueprint(), &before);
}

#[test]
fn delete_removes_attached_conduits_and_undo_restores_them() {
	let mut session = new_session();
	let (_, bin) = connected_pair(&mut session);
	let before = session.blueprint().clone();

	session
		.call(
			Origin::User,
			Op::Delete {
				facilities: vec![bin],
				conduits: Vec::new(),
			},
		)
		.expect("delete");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!((sheet.facilities.len(), sheet.conduits.len()), (1, 0));
	session.undo().expect("undo");
	assert_eq!(session.blueprint(), &before);

	let conduit = *before
		.sheet(SHEET)
		.expect("sheet")
		.conduits
		.keys()
		.next()
		.expect("conduit");
	session
		.call(Origin::User, Op::Disconnect { conduit })
		.expect("disconnect");
	assert!(
		session
			.blueprint()
			.sheet(SHEET)
			.expect("sheet")
			.conduits
			.is_empty()
	);
}

#[test]
fn paste_adds_copies_with_fresh_ids_in_one_undo_step() {
	let mut session = new_session();
	let (a, bin) = connected_pair(&mut session);
	let before = session.blueprint().clone();

	let clip = session.copy(&[a, bin]).expect("copy");
	let outcome = session
		.call(
			Origin::User,
			Op::Paste {
				sheet: SHEET,
				dx: 0,
				dy: 4,
				clip: clip.clone(),
			},
		)
		.expect("paste");
	assert_eq!(outcome.facilities, [FacilityId(5), FacilityId(6)]);
	assert_eq!(outcome.conduits.len(), 1);
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(sheet.facilities[&FacilityId(5)].at, tile(0, 4));
	assert_eq!(
		sheet.conduits[&outcome.conduits[0]].path.tiles(),
		[tile(3, 4), tile(4, 4)]
	);
	assert_eq!(
		sheet.conduits[&outcome.conduits[0]].to,
		Some(PortRef {
			facility: FacilityId(6),
			port: 0
		})
	);

	let overlapping = Op::Paste {
		sheet: SHEET,
		dx: 1,
		dy: 0,
		clip,
	};
	assert_matches!(
		session.call(Origin::User, overlapping),
		Err(Error::Overlap { .. })
	);
	let empty = Op::Paste {
		sheet: SHEET,
		dx: 0,
		dy: 6,
		clip: Clip::default(),
	};
	session.call(Origin::User, empty).expect("empty paste");

	session.undo().expect("undo empty paste");
	session.undo().expect("undo paste");
	assert_eq!(session.blueprint(), &before);
}

#[test]
fn a_clip_turns_its_facilities_and_runs_about_their_box() {
	let mut session = new_session();
	let (crusher, bin) = connected_pair(&mut session);
	let clip = session.copy(&[crusher, bin]).expect("copy");

	let turned = clip.rotated(session.catalog(), 1);
	assert_eq!(turned.facilities[0].at, tile(0, 0));
	assert_eq!(turned.facilities[0].rotation, Rotation::Deg90);
	assert_eq!(turned.facilities[1].at, tile(1, 5));
	assert_eq!(turned.conduits[0].path.tiles(), [tile(1, 3), tile(1, 4)]);
	assert_eq!(clip.rotated(session.catalog(), 4), clip);
}

#[test]
fn ops_round_trip_as_tool_input() {
	let rotate = Op::Rotate {
		facility: FacilityId(2),
		rotation: Rotation::Deg90,
	};
	assert_eq!(
		serde_json::to_value(&rotate).expect("serialize"),
		json!({"op": "rotate", "facility": 2, "rotation": 90})
	);
	let place = json!({"op": "place", "sheet": 1, "building": "crusher", "at": {"x": 4, "y": 5}});
	assert_eq!(
		serde_json::from_value::<Op>(place).expect("place"),
		Op::Place {
			sheet: SHEET,
			building: BuildingId("crusher".to_owned()),
			at: tile(4, 5),
			rotation: Rotation::Deg0,
			recipe: None,
		}
	);
	let bad_rotation = json!({"op": "rotate", "facility": 2, "rotation": 45});
	assert!(serde_json::from_value::<Op>(bad_rotation).is_err());
}
