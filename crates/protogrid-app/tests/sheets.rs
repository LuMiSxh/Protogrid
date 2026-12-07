// SPDX-License-Identifier: MPL-2.0
//! Sheets through the editor: adding, switching, renaming and removing them, and the fall-back to
//! the first sheet when the one on the canvas is removed.

use protogrid_app::editor::{Editor, bundled_session};
use protogrid_core::catalog::BuildingId;
use protogrid_core::{Op, Origin, Rotation, SheetId, Tile};
use protogrid_mcp::SharedSession;

const FIRST: SheetId = SheetId(1);

fn editor() -> Editor {
	let (session, sheet) = bundled_session().expect("bundled catalog starts a session");
	assert_eq!(sheet, FIRST);
	let (shared, _changes) = SharedSession::new(session, || {});
	Editor::new(shared, sheet, [1280.0, 1280.0])
}

#[test]
fn add_sheet_is_named_by_count_sized_80_by_80_and_shown() {
	let mut ed = editor();
	ed.add_sheet();
	let added = ed.sheet();
	assert_ne!(added, FIRST);
	let session = ed.session();
	let sheet = session.blueprint().sheet(added).expect("the added sheet");
	assert_eq!((sheet.name.as_str(), sheet.w, sheet.h), ("Sheet 2", 80, 80));
}

#[test]
fn switching_sheets_shows_only_the_facilities_of_the_chosen_one() {
	let mut ed = editor();
	ed.add_sheet();
	let second = ed.sheet();
	let pump = Op::Place {
		sheet: FIRST,
		building: BuildingId("fluid_pump".to_owned()),
		at: Tile::new(4, 4),
		rotation: Rotation::Deg0,
		recipe: None,
	};
	ed.session()
		.call(Origin::User, pump)
		.expect("the pump fits on the first sheet");

	ed.select_sheet(second);
	assert_eq!(ed.scene().facilities().len(), 0);
	ed.select_sheet(FIRST);
	assert_eq!(ed.scene().facilities().len(), 1);
}

#[test]
fn removing_the_shown_sheet_falls_back_to_the_first() {
	let mut ed = editor();
	ed.add_sheet();
	let second = ed.sheet();
	ed.remove_sheet(second);
	assert_eq!(ed.sheet(), FIRST);
}
