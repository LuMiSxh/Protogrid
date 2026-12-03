// SPDX-License-Identifier: MPL-2.0
//! The tab strip: one row of tabs under a window header, the active one carrying an accent rule.

use rune::{Color, El, col, el, row, text};

use crate::ui::tokens::{LABEL, colors, radius};

/// The height of a tab, so a strip reads as one row.
pub const TAB: f32 = 28.0;

/// A tab strip with `key`, `TAB` high and inset to match a window header.
pub fn tabs(key: &str, tabs: impl IntoIterator<Item = El>) -> El {
	row().key(key).h(TAB).gap(2.0).px(10.0).children(tabs)
}

/// One tab: dim while idle, a field fill on hover, and the accent rule under the active one. The
/// caller gives it its press handler.
pub fn tab(key: impl Into<String>, title: &str, active: bool) -> El {
	let c = colors();
	col()
		.key(key)
		.h(TAB)
		.px(10.0)
		.radius(radius::SM)
		.justify_center()
		.hover_fill(c.field)
		.child(
			row()
				.grow(1.0)
				.justify_center()
				.center_y()
				.child(text(title).font(LABEL).color(if active { c.text } else { c.dim })),
		)
		.child(
			el().w_full()
				.h(2.0)
				.fill(if active { c.accent } else { Color::TRANSPARENT }),
		)
}
