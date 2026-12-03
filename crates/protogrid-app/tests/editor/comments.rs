// SPDX-License-Identifier: MPL-2.0
//! Comment notes on the sheet.

use super::*;

#[test]
fn the_comment_tool_places_a_comment_and_a_blank_one_places_nothing() {
	let mut ed = editor();
	command(&mut ed, Command::ArmComment);
	click(&mut ed, 3, 4, NONE);
	assert_eq!(ed.comment_target(), Some(CommentTarget::New(Tile::new(3, 4))));
	assert!(!ed.comment_armed(), "the tool is spent once the field opens");
	ed.commit_comment("  ".to_owned());
	assert_eq!((ed.comment_target(), journal_len(&ed)), (None, 0));

	comment_at(&mut ed, 3, 4, "belts here");
	assert_eq!(
		last_op(&ed),
		Some(Op::AddComment {
			sheet: SHEET,
			at: Tile::new(3, 4),
			text: "belts here".to_owned()
		})
	);
	assert_eq!(
		note_texts(&ed),
		[(NOTE, Tile::new(3, 4), "belts here".to_owned())]
	);
	assert_eq!(ed.selection().comments().collect::<Vec<_>>(), [NOTE]);
}

#[test]
fn escape_drops_a_comment_edit_and_saving_the_same_text_is_no_step() {
	let mut ed = editor();
	comment_at(&mut ed, 3, 4, "keep");
	let steps = journal_len(&ed);

	command(&mut ed, Command::EditComment);
	assert_eq!(ed.comment_target(), Some(CommentTarget::Existing(NOTE)));
	key(&mut ed, Key::Escape, NONE);
	assert_eq!(ed.comment_target(), None);

	command(&mut ed, Command::EditComment);
	ed.commit_comment("keep".to_owned());
	assert_eq!((journal_len(&ed), ed.comment_target()), (steps, None));
}

#[test]
fn clicking_the_selected_comment_edits_it_and_a_new_text_updates_it() {
	let mut ed = editor();
	comment_at(&mut ed, 3, 4, "old");
	click(&mut ed, 3, 4, NONE);
	assert_eq!(ed.comment_target(), Some(CommentTarget::Existing(NOTE)));
	assert_eq!(ed.comment_text(CommentTarget::Existing(NOTE)), "old");
	ed.commit_comment("new".to_owned());
	assert_eq!(
		last_op(&ed),
		Some(Op::UpdateComment {
			comment: NOTE,
			text: "new".to_owned()
		})
	);

	command(&mut ed, Command::EditComment);
	ed.commit_comment(String::new());
	assert_eq!(last_op(&ed), Some(Op::RemoveComment { comment: NOTE }));
	assert!(note_texts(&ed).is_empty());
}

#[test]
fn dragging_a_comment_moves_it_in_one_step_and_delete_removes_it() {
	let mut ed = editor();
	comment_at(&mut ed, 3, 4, "move me");
	key(&mut ed, Key::Escape, NONE);
	assert!(ed.selection().is_empty());

	hover(&mut ed, 3, 4);
	press(&mut ed, px(3, 4), Button::Primary, NONE);
	hover(&mut ed, 10, 6);
	assert!(ed.moving_note().is_some());
	release(&mut ed);
	assert_eq!(
		last_op(&ed),
		Some(Op::MoveComment {
			comment: NOTE,
			at: Tile::new(10, 6)
		})
	);
	assert_eq!(ed.comment_target(), None, "a drag is no edit click");

	key(&mut ed, Key::Delete, NONE);
	assert_eq!(last_op(&ed), Some(Op::RemoveComment { comment: NOTE }));
}
