// SPDX-License-Identifier: MPL-2.0
//! Note elements placed on the sheet.

use protogrid_core::CommentId;
use rune::tok::type_;
use rune::{Color, El, Shape, canvas, el, oklch, text};

use crate::scene::{NOTE_PAD, Scene};

use super::layer;

/// Every comment as a plate with its text, except `editing`, whose text field stands in its place.
pub fn notes(scene: &Scene, editing: Option<CommentId>) -> El {
	let shown: Vec<_> = scene
		.notes()
		.iter()
		.filter(|note| Some(note.id) != editing)
		.collect();
	let plates = shown.iter().fold(Shape::new(), |shape, note| {
		shape.rounded_rect(note.rect, 2.0, oklch(0.32, 0.06, 95.0))
	});
	shown
		.iter()
		.fold(layer(el()).child(layer(canvas(plates))), |layer_el, note| {
			layer_el.child(
				text(note.text.clone())
					.font(type_::LABEL)
					.color(Color::WHITE)
					.absolute(note.rect[0] + NOTE_PAD, note.rect[1] + NOTE_PAD),
			)
		})
}
