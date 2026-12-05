// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::Rect;

fn resize(session: &mut Session, w: u16, h: u16, margin: u16) -> Result<(), Error> {
	let op = Op::ResizeSheet {
		sheet: SHEET,
		w,
		h,
		margin,
	};
	session.call(Origin::User, op).map(drop)
}

#[test]
fn a_crop_keeps_only_the_facilities_and_conduits_meeting_it() {
	let mut session = new_session();
	let (a, bin) = connected_pair(&mut session);
	let far = place(&mut session, "bin", 8, 8);
	let cropped = session
		.blueprint()
		.cropped(
			session.catalog(),
			SHEET,
			Some(Rect {
				min: tile(0, 0),
				w: 6,
				h: 3,
			}),
		)
		.expect("crop");
	let sheet = cropped.sheet(SHEET).expect("sheet");
	assert_eq!(sheet.facilities.keys().copied().collect::<Vec<_>>(), [a, bin]);
	assert_eq!(sheet.conduits.len(), 1);
	assert!(!sheet.facilities.contains_key(&far));
}

#[test]
fn resizing_larger_keeps_content() {
	let mut session = new_session();
	let pump = place(&mut session, "pump", 1, 1);
	resize(&mut session, 20, 30, 0).expect("resize");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!((sheet.w, sheet.h, sheet.margin), (20, 30, 0));
	assert_eq!(sheet.facilities[&pump].at, tile(1, 1));
}

#[test]
fn raising_the_margin_shifts_content_with_the_aic() {
	let mut session = new_session();
	resize(&mut session, 40, 40, 0).expect("grow");
	let (a, bin) = connected_pair(&mut session);
	session
		.call(
			Origin::User,
			Op::AddComment {
				sheet: SHEET,
				at: tile(0, 0),
				text: "note".to_owned(),
			},
		)
		.expect("comment");

	resize(&mut session, 40, 40, 16).expect("margin");

	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(
		sheet.aic(),
		Rect {
			min: tile(16, 16),
			w: 8,
			h: 8
		}
	);
	assert_eq!(sheet.facilities[&a].at, tile(16, 16));
	assert_eq!(sheet.facilities[&bin].at, tile(21, 16));
	let conduit = sheet.conduits.values().next().expect("conduit");
	assert_eq!(conduit.path.tiles(), [tile(19, 16), tile(20, 16)]);
	assert_eq!(sheet.comments.values().next().expect("comment").at, tile(16, 16));
}

#[test]
fn lowering_the_margin_accepts_content_inside_the_aic() {
	let mut session = new_session();
	resize(&mut session, 40, 40, 16).expect("margin");
	let pump = place(&mut session, "pump", 16, 16);
	resize(&mut session, 40, 40, 0).expect("unmargin");

	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(
		sheet.aic(),
		Rect {
			min: tile(0, 0),
			w: 40,
			h: 40
		}
	);
	assert_eq!(sheet.facilities[&pump].at, tile(0, 0));
}

#[test]
fn lowering_the_margin_rejects_content_still_outside_the_aic() {
	let mut session = new_session();
	resize(&mut session, 40, 40, 16).expect("margin");
	let pump = place(&mut session, "pump", 2, 2);
	let before = session.blueprint().clone();

	assert_matches!(
		resize(&mut session, 40, 40, 0),
		Err(Error::OutOfSheet { sheet: SHEET, .. })
	);
	assert_eq!(session.blueprint(), &before);
	assert_eq!(
		session.blueprint().sheet(SHEET).expect("sheet").facilities[&pump].at,
		tile(2, 2)
	);
}

#[test]
fn invalid_sheet_sizes_are_rejected() {
	let mut session = new_session();
	for (w, h, margin) in [(0, 10, 0), (10, 0, 0), (10, 40, 5)] {
		assert_matches!(
			resize(&mut session, w, h, margin),
			Err(Error::InvalidSheetSize { .. })
		);
	}
	assert_eq!(session.blueprint().sheet(SHEET).expect("sheet").w, 10);
}

#[test]
fn a_sheet_starts_with_depot_access_and_set_sheet_depot_toggles_it() {
	let mut session = new_session();
	assert!(session.blueprint().sheet(SHEET).expect("sheet").depot);
	session
		.call(
			Origin::User,
			Op::SetSheetDepot {
				sheet: SHEET,
				enabled: false,
			},
		)
		.expect("turn the depot off");
	assert!(!session.blueprint().sheet(SHEET).expect("sheet").depot);
	session.undo().expect("undo");
	assert!(session.blueprint().sheet(SHEET).expect("sheet").depot);
}

#[test]
fn focus_sets_and_clears() {
	let mut session = new_session();
	let area = Rect {
		min: tile(1, 1),
		w: 4,
		h: 5,
	};
	assert_eq!(session.focus(), None);
	session.set_focus(SHEET, area).expect("focus");
	assert_eq!(session.focus(), Some((SHEET, area)));
	session.clear_focus();
	assert_eq!(session.focus(), None);
}

#[test]
fn focus_rejects_an_unknown_sheet_or_an_empty_or_outside_area() {
	let mut session = new_session();
	let area = Rect {
		min: tile(1, 1),
		w: 4,
		h: 4,
	};
	assert_matches!(
		session.set_focus(SheetId(9), area),
		Err(Error::UnknownSheet(SheetId(9)))
	);
	let empty = Rect {
		min: tile(1, 1),
		w: 0,
		h: 4,
	};
	assert_matches!(
		session.set_focus(SHEET, empty),
		Err(Error::InvalidFocus { sheet: SHEET, .. })
	);
	let outside = Rect {
		min: tile(8, 8),
		w: 4,
		h: 4,
	};
	assert_matches!(
		session.set_focus(SHEET, outside),
		Err(Error::InvalidFocus { sheet: SHEET, .. })
	);
	assert_eq!(session.focus(), None);
}

#[test]
fn focus_leaves_the_document_and_journal_alone() {
	let mut session = new_session();
	place(&mut session, "pump", 1, 1);
	let document = session.document();
	let entries = session.journal().len();
	let area = Rect {
		min: tile(0, 0),
		w: 2,
		h: 2,
	};

	session.set_focus(SHEET, area).expect("focus");
	assert_eq!(session.document(), document);
	assert_eq!(session.journal().len(), entries);
	session.clear_focus();
	assert_eq!(session.document(), document);
	assert_eq!(session.journal().len(), entries);
}
