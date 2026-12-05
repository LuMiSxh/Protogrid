// SPDX-License-Identifier: MPL-2.0
//! The temporary agent focus: the rail tool, its drag, clear and resize behaviour.

use super::*;

fn focus(ed: &mut Editor, from: (i32, i32), to: (i32, i32)) {
	command(ed, Command::ArmFocus);
	drag(ed, from, to, NONE);
}

#[test]
fn dragging_with_the_focus_tool_sets_a_normalized_sheet_rectangle() {
	let mut ed = editor();
	focus(&mut ed, (5, 7), (2, 3));
	assert_eq!(
		ed.focus_area(),
		Some(Rect {
			min: Tile::new(2, 3),
			w: 4,
			h: 5
		})
	);
	assert_eq!(
		ed.session().focus(),
		Some((
			SHEET,
			Rect {
				min: Tile::new(2, 3),
				w: 4,
				h: 5
			}
		))
	);
}

#[test]
fn a_click_with_the_focus_tool_clears_the_rectangle() {
	let mut ed = editor();
	focus(&mut ed, (2, 3), (5, 7));
	assert!(ed.focus_area().is_some());
	click(&mut ed, 10, 10, NONE);
	assert_eq!(ed.focus_area(), None);
	assert_eq!(ed.session().focus(), None);
}

#[test]
fn escape_cancels_the_focus_tool_without_marking_anything() {
	let mut ed = editor();
	command(&mut ed, Command::ArmFocus);
	press(&mut ed, px(2, 3), Button::Primary, NONE);
	hover(&mut ed, 5, 7);
	key(&mut ed, Key::Escape, NONE);
	assert!(!ed.focus_armed());
	assert_eq!(ed.focus_area(), None);
}

#[test]
fn switching_sheets_hides_a_focus_made_on_another_one() {
	let mut ed = editor();
	focus(&mut ed, (2, 3), (5, 7));
	ed.add_sheet();
	assert_eq!(ed.focus_area(), None);
	ed.select_sheet(SHEET);
	assert!(ed.focus_area().is_some());
}

#[test]
fn resizing_the_sheet_clears_the_focus() {
	let mut ed = editor();
	focus(&mut ed, (2, 3), (5, 7));
	ed.resize_sheet(80, 80, 16).expect("the margin fits");
	assert_eq!(ed.focus_area(), None);
}

#[test]
fn the_focus_changes_neither_the_document_nor_the_revision() {
	let mut ed = editor();
	let document = ed.session().document();
	let revision = ed.revision();
	let entries = journal_len(&ed);
	focus(&mut ed, (2, 3), (5, 7));
	assert_eq!(ed.session().document(), document);
	assert_eq!(ed.revision(), revision);
	assert_eq!(journal_len(&ed), entries);
}
