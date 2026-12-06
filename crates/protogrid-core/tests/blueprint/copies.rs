// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::Rect;

fn add_comment(session: &mut Session, at: (i32, i32), text: &str) {
	let op = Op::AddComment {
		sheet: SHEET,
		at: tile(at.0, at.1),
		text: text.to_owned(),
	};
	session.call(Origin::User, op).expect("comment");
}

#[test]
fn duplicating_a_sheet_copies_everything_under_fresh_ids_and_undoes_in_one_step() {
	let mut session = new_session();
	let (a, bin) = connected_pair(&mut session);
	add_comment(&mut session, (2, 5), "note");
	let before = session.blueprint().clone();

	let outcome = session
		.call(
			Origin::Agent,
			Op::DuplicateSheet {
				sheet: SHEET,
				name: "fork".to_owned(),
			},
		)
		.expect("duplicate");

	assert_eq!(outcome.sheets, [SheetId(6)]);
	assert_eq!(outcome.facilities, [FacilityId(7), FacilityId(8)]);
	assert_eq!(outcome.conduits.len(), 1);
	assert_eq!(outcome.comments.len(), 1);
	let fork = session.blueprint().sheet(SheetId(6)).expect("fork");
	assert_eq!((fork.name.as_str(), fork.w, fork.h), ("fork", 10, 10));
	assert_eq!(
		fork.facilities[&FacilityId(7)].building,
		BuildingId("crusher".to_owned())
	);
	assert_eq!(fork.facilities[&FacilityId(7)].at, tile(0, 0));
	assert_eq!(fork.facilities[&FacilityId(8)].at, tile(5, 0));
	let conduit = fork.conduits.values().next().expect("conduit");
	assert_eq!(conduit.path.tiles(), [tile(3, 0), tile(4, 0)]);
	assert_eq!(conduit.from, Some(out_port(FacilityId(7), 1)));
	assert_eq!(conduit.to, Some(out_port(FacilityId(8), 0)));
	assert_eq!(fork.comments.values().next().expect("comment").text, "note");
	let original = session.blueprint().sheet(SHEET).expect("original");
	assert_eq!(original.facilities.keys().copied().collect::<Vec<_>>(), [a, bin]);

	session.undo().expect("undo");
	assert_eq!(*session.blueprint(), before);
}

#[test]
fn copying_an_area_takes_only_what_lies_inside_at_the_offset() {
	let mut session = new_session();
	connected_pair(&mut session);
	let far = place(&mut session, "bin", 8, 8);
	let straddling = place(&mut session, "duo", 6, 0);
	add_comment(&mut session, (1, 1), "in");
	add_comment(&mut session, (9, 9), "out");

	let outcome = session
		.call(
			Origin::User,
			Op::CopyArea {
				from_sheet: SHEET,
				area: Rect {
					min: tile(0, 0),
					w: 7,
					h: 3,
				},
				to_sheet: SHEET,
				dx: 0,
				dy: 5,
			},
		)
		.expect("copy");

	assert_eq!(outcome.facilities.len(), 2);
	assert_eq!(outcome.conduits.len(), 1);
	assert_eq!(outcome.comments.len(), 1);
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(sheet.facilities.len(), 6);
	assert_eq!(sheet.facilities[&outcome.facilities[0]].at, tile(0, 5));
	assert_eq!(sheet.facilities[&outcome.facilities[1]].at, tile(5, 5));
	assert_eq!(
		sheet.conduits[&outcome.conduits[0]].path.tiles(),
		[tile(3, 5), tile(4, 5)]
	);
	assert_eq!(sheet.comments[&outcome.comments[0]].at, tile(1, 6));
	assert!(sheet.facilities.contains_key(&far));
	assert!(
		!outcome
			.facilities
			.iter()
			.any(|id| sheet.facilities[id].at == sheet.facilities[&straddling].at)
	);
}

#[test]
fn copying_an_area_onto_a_facility_is_refused() {
	let mut session = new_session();
	connected_pair(&mut session);
	let before = session.blueprint().clone();

	let result = session.call(
		Origin::User,
		Op::CopyArea {
			from_sheet: SHEET,
			area: Rect {
				min: tile(0, 0),
				w: 7,
				h: 3,
			},
			to_sheet: SHEET,
			dx: 1,
			dy: 0,
		},
	);

	assert_matches!(result, Err(Error::Overlap { .. }));
	assert_eq!(*session.blueprint(), before);
}

fn move_to(facility: FacilityId, at: (i32, i32), rotation: Option<Rotation>) -> Op {
	Op::MoveTo {
		facility,
		at: tile(at.0, at.1),
		rotation,
	}
}

#[test]
fn move_to_turns_a_building_where_move_then_rotate_would_overlap() {
	let mut session = new_session();
	let crusher = place(&mut session, "crusher", 0, 0);
	let above = place(&mut session, "pump", 1, 2);
	let right = place(&mut session, "pump", 5, 0);

	let moved = session.call(
		Origin::User,
		Op::Move {
			facilities: vec![crusher],
			dx: 3,
			dy: 0,
		},
	);
	assert_matches!(moved, Err(Error::Overlap { .. }));
	let turned = session.call(
		Origin::User,
		Op::Rotate {
			facility: crusher,
			rotation: Rotation::Deg90,
		},
	);
	assert_matches!(turned, Err(Error::Overlap { .. }));

	let op = move_to(crusher, (3, 0), Some(Rotation::Deg90));
	session.call(Origin::User, op).expect("move_to");

	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(sheet.facilities[&crusher].at, tile(3, 0));
	assert_eq!(sheet.facilities[&crusher].rotation, Rotation::Deg90);
	assert_eq!(sheet.facilities[&above].at, tile(1, 2));
	assert_eq!(sheet.facilities[&right].at, tile(5, 0));
}

#[test]
fn move_to_refuses_a_final_footprint_that_overlaps() {
	let mut session = new_session();
	let crusher = place(&mut session, "crusher", 0, 0);
	place(&mut session, "pump", 4, 2);

	let op = move_to(crusher, (3, 1), Some(Rotation::Deg90));

	assert_matches!(session.call(Origin::User, op), Err(Error::Overlap { .. }));
}

#[test]
fn a_move_to_without_rotation_keeps_the_rotation() {
	let mut session = new_session();
	let crusher = place(&mut session, "crusher", 0, 0);
	let op = move_to(crusher, (4, 4), None);
	session.call(Origin::User, op).expect("move_to");

	let facility = &session.blueprint().sheet(SHEET).expect("sheet").facilities[&crusher];
	assert_eq!((facility.at, facility.rotation), (tile(4, 4), Rotation::Deg0));
}

#[test]
fn a_sheet_can_be_added_with_a_margin() {
	let mut session = new_session();
	let add = |margin| Op::AddSheet {
		name: "wide".to_owned(),
		w: 40,
		h: 40,
		margin,
	};

	let id = session.call(Origin::User, add(Some(16))).expect("add").sheets[0];
	let sheet = session.blueprint().sheet(id).expect("sheet");
	assert_eq!(
		sheet.aic(),
		Rect {
			min: tile(16, 16),
			w: 8,
			h: 8
		}
	);
	assert_matches!(
		session.call(Origin::User, add(Some(20))),
		Err(Error::InvalidSheetSize { .. })
	);
}

#[test]
fn an_add_sheet_without_a_margin_still_deserialises() {
	let op: Op = serde_json::from_str(r#"{"op":"add_sheet","name":"old","w":8,"h":9}"#).expect("old op");

	assert_eq!(
		op,
		Op::AddSheet {
			name: "old".to_owned(),
			w: 8,
			h: 9,
			margin: None
		}
	);
	assert_eq!(
		serde_json::to_string(&op).expect("json"),
		r#"{"op":"add_sheet","name":"old","w":8,"h":9}"#
	);
}
