// SPDX-License-Identifier: MPL-2.0
//! Chips, keycaps and the segmented control: the compact selectable elements.

use rune::{Color, El, row, text};

use crate::ui::tokens::{LABEL, colors, radius};

/// A small key chip: the hotkey of a panel or gesture, shown beside its heading.
pub fn key_hint(chord: &str) -> El {
	let c = colors();
	row()
		.h(16.0)
		.px(5.0)
		.center_y()
		.radius(radius::SM)
		.fill(c.field)
		.border(1.0, c.line)
		.child(text(chord).font(LABEL).color(c.dim))
}

/// A chip that marks the selected variant or the armed tool with a quiet accent ring rather than a
/// filled pill, so a row of chips keeps one rhythm and the canvas stays the brightest thing.
pub fn chip(key: &str, title: &str, lit: bool) -> El {
	let c = colors();
	row()
		.key(key)
		.h(22.0)
		.px(8.0)
		.center_y()
		.radius(radius::SM)
		.fill(if lit { c.accent.alpha(0.10) } else { c.field })
		.border(1.0, if lit { c.accent } else { Color::TRANSPARENT })
		.hover_fill(if lit { c.accent.alpha(0.16) } else { c.raised })
		.child(text(title).font(LABEL).color(c.text))
}

/// A segmented control: one chip per option on a shared matte track. The caller keys the track and
/// each chip, and adds their press handlers.
pub fn segmented(key: &str, items: impl IntoIterator<Item = El>) -> El {
	row()
		.key(key)
		.gap(2.0)
		.padding(2.0)
		.radius(radius::SM)
		.fill(colors().field)
		.children(items)
}
