// SPDX-License-Identifier: MPL-2.0
//! The comment tool: placing, editing and moving the text notes on a sheet. The text field lives in
//! the shell; the editor only knows which comment it edits and takes the text back on commit.

use protogrid_core::{CommentId, Op, Tile};

use super::{Editor, Gesture, Tool};
use crate::camera::{TILE, WorldRect};
use crate::input::Mods;
use crate::selection::{Item, SelectMode};

/// What a comment edit does when it is committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentTarget {
	/// A new comment on this tile.
	New(Tile),
	Existing(CommentId),
}

impl Editor {
	/// The comment whose text field is open.
	pub fn comment_target(&self) -> Option<CommentTarget> {
		self.comment
	}

	/// The text the field of `target` starts with.
	pub fn comment_text(&self, target: CommentTarget) -> String {
		match target {
			CommentTarget::New(_) => String::new(),
			CommentTarget::Existing(id) => self.scene.note(id).map_or_default(|note| note.text.clone()),
		}
	}

	/// The tile the box of `target` starts on.
	pub fn comment_anchor(&self, target: CommentTarget) -> Option<Tile> {
		match target {
			CommentTarget::New(tile) => Some(tile),
			CommentTarget::Existing(id) => self.scene.note(id).map(|note| note.at),
		}
	}

	/// Closes the open text field with `text`: a new comment is added unless the text is blank, an
	/// existing one is updated when the text changed, or removed when it is blank.
	pub fn commit_comment(&mut self, text: String) {
		let Some(target) = self.comment.take() else {
			return;
		};
		let blank = text.trim().is_empty();
		let op = match target {
			CommentTarget::New(_) if blank => None,
			CommentTarget::New(at) => Some(Op::AddComment {
				sheet: self.sheet,
				at,
				text,
			}),
			CommentTarget::Existing(comment) if blank => Some(Op::RemoveComment { comment }),
			CommentTarget::Existing(comment) => self
				.scene
				.note(comment)
				.is_some_and(|note| note.text != text)
				.then_some(Op::UpdateComment { comment, text }),
		};
		let Some(outcome) = op.and_then(|op| self.apply(op)) else {
			return;
		};
		if !outcome.comments.is_empty() {
			let items: Vec<Item> = outcome.comments.into_iter().map(Item::Comment).collect();
			self.selection.apply(&items, SelectMode::Replace);
		}
	}

	/// The box a comment being dragged would have if released now.
	pub fn moving_note(&self) -> Option<WorldRect> {
		let Gesture::Note { id, offset, .. } = self.gesture else {
			return None;
		};
		let [x, y, w, h] = self.scene.note(id)?.rect;
		(offset != (0, 0)).then_some([x + offset.0 as f32 * TILE, y + offset.1 as f32 * TILE, w, h])
	}

	/// A click with the comment tool: on a comment it edits it, on the sheet it starts a new one.
	pub(super) fn place_comment(&mut self, tile: Tile, world: [f32; 2]) {
		if !self.contains(tile) {
			return;
		}
		self.tool = Tool::None;
		self.comment = Some(match self.scene.note_at(world) {
			Some(id) => CommentTarget::Existing(id),
			None => CommentTarget::New(tile),
		});
		self.refresh_ghost();
	}

	/// The comment selected, when exactly one comment is selected.
	pub fn single_comment(&self) -> Option<CommentId> {
		let mut comments = self.selection.comments();
		match (comments.next(), comments.next()) {
			(Some(id), None) => Some(id),
			_ => None,
		}
	}

	pub(super) fn edit_selected_comment(&mut self) {
		self.comment = self
			.single_comment()
			.map(CommentTarget::Existing)
			.or(self.comment);
	}

	pub(super) fn begin_note(&mut self, id: CommentId, press: Tile, mods: Mods) {
		let item = Item::Comment(id);
		let was_selected = self.selection.len() == 1 && self.selection.contains(item) && !mods.shift;
		if !self.selection.contains(item) {
			let mode = if mods.shift {
				SelectMode::Add
			} else {
				SelectMode::Replace
			};
			self.selection.apply(&[item], mode);
		}
		self.gesture = Gesture::Note {
			id,
			press,
			offset: (0, 0),
			was_selected,
		};
	}

	/// A release moves the comment, or, without a move on a lone selected comment, opens its text.
	pub(super) fn finish_note(&mut self, id: CommentId, offset: (i32, i32), was_selected: bool) {
		if offset == (0, 0) {
			if was_selected {
				self.comment = Some(CommentTarget::Existing(id));
			}
			return;
		}
		let Some(note) = self.scene.note(id) else {
			return;
		};
		let bounds = self.sheet_bounds();
		let max = Tile::new(
			(bounds.min.x + bounds.w - 1).max(bounds.min.x),
			(bounds.min.y + bounds.h - 1).max(bounds.min.y),
		);
		let clamp = |coordinate: i32, lo: i32, hi: i32| coordinate.clamp(lo, hi);
		let at = Tile::new(
			clamp(note.at.x + offset.0, bounds.min.x, max.x),
			clamp(note.at.y + offset.1, bounds.min.y, max.y),
		);
		self.apply(Op::MoveComment { comment: id, at });
	}
}
