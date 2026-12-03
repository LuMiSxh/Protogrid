// SPDX-License-Identifier: MPL-2.0
//! The comment text field on the canvas: it opens where the comment sits, takes focus with the accent
//! border, saves on Enter and on a click elsewhere, and drops the edit on Esc. The editor decides
//! what a commit does; this module only holds the field's text.

use protogrid_core::CommentId;
use rune::tok::{self, type_};
use rune::{El, TextEdit, Tx, text_input};

use crate::app::{PANE, State};
use crate::camera::tile_rect;
use crate::editor::{CommentTarget, Editor};
use crate::input::{Command, Event};
use crate::layers::accent;
use crate::scene::NOTE_PAD;

const INPUT: &str = "comment-text";
const MIN_W: f32 = 140.0;
const CHAR_W: f32 = 7.0;

/// The comment whose plate the text field replaces.
pub fn editing(editor: &Editor) -> Option<CommentId> {
	match editor.comment_target()? {
		CommentTarget::Existing(id) => Some(id),
		CommentTarget::New(_) => None,
	}
}

/// The text field of the comment being edited, in world units; `None` when none is.
pub fn input(s: &State) -> Option<El> {
	let target = s.editor.comment_target()?;
	let [x, y, ..] = tile_rect(s.editor.comment_anchor(target)?);
	let width = (s.comment_text.text.chars().count() as f32 * CHAR_W + 2.0 * NOTE_PAD).max(MIN_W);
	let t = tok::theme(true);
	Some(
		text_input(&s.comment_text, type_::LABEL)
			.single_line()
			.key(INPUT)
			.label("Comment")
			.color(t.text)
			.fill(t.card)
			.border(2.0, accent())
			.padding(NOTE_PAD)
			.w(width)
			.absolute(x, y)
			.on_edit(|s: &mut State| &mut s.comment_text)
			.on_submit(|s: &mut State, tx: &mut Tx| {
				s.commit_comment();
				s.sync_comment(tx);
				tx.focus(PANE, false);
			})
			.on_escape(|s: &mut State, tx: &mut Tx| {
				s.editor.handle(Event::Command(Command::Cancel));
				s.sync_comment(tx);
				tx.focus(PANE, false);
			}),
	)
}

impl State {
	/// Saves the open comment field's text through the editor.
	pub(crate) fn commit_comment(&mut self) {
		self.editor.commit_comment(self.comment_text.text.clone());
	}

	/// Opens the field when the editor started a comment edit since the last call: it takes the
	/// comment's text and keyboard focus.
	pub(crate) fn sync_comment(&mut self, tx: &mut Tx) {
		let now = self.editor.comment_target();
		if now == self.commenting {
			return;
		}
		self.commenting = now;
		if let Some(target) = now {
			self.comment_text = TextEdit::new(self.editor.comment_text(target));
			tx.focus_when_shown(INPUT, true);
		}
	}
}
