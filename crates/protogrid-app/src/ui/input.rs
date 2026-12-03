// SPDX-License-Identifier: MPL-2.0
//! The text field: a matte input inside a framed box that takes the accent on focus.

use rune::{El, TextEdit, row, text_input};

use crate::ui::tokens::{LABEL, colors, radius};

/// The text input of a field, styled. The caller adds its key, its edit and submit handlers, then
/// wraps it in [`framed`].
pub fn input(edit: &TextEdit, key: &str, name: &str, placeholder: &str) -> El {
	let c = colors();
	text_input(edit, LABEL)
		.single_line()
		.key(key)
		.label(name)
		.color(c.text)
		.caret(c.accent, c.accent.alpha(0.3))
		.placeholder(placeholder, c.dim)
}

/// The box of a field: dark and hairline-bordered while idle, outlined in the accent while it has focus.
pub fn framed(input: El) -> El {
	let c = colors();
	row()
		.h(28.0)
		.px(8.0)
		.center_y()
		.radius(radius::SM)
		.fill(c.field)
		.border(1.0, c.line)
		.focus_within_ring(2.0, -2.0, c.accent)
		.child(input.grow(1.0))
}
