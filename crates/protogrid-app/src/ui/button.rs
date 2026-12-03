// SPDX-License-Identifier: MPL-2.0
//! Text buttons and toggles: an 8 px radius, a raised hover, and a dim inert state.

use rune::{Color, El, Icon, icon, row, text};

use crate::ui::tokens::{LABEL, colors, radius};

/// A plain text button, raised while the pointer is over it; the caller gives it its press handler.
pub fn button(key: &str, title: &str) -> El {
	button_state(key, title, true)
}

/// A plain text button that is dim and inert while `on` is false.
pub fn button_state(key: &str, title: &str, on: bool) -> El {
	let c = colors();
	let button = row()
		.key(key)
		.h(24.0)
		.px(8.0)
		.center_y()
		.radius(radius::SM)
		.fill(if on { c.field } else { Color::TRANSPARENT })
		.border(1.0, if on { c.line } else { Color::TRANSPARENT })
		.hover_fill(if on { c.raised } else { Color::TRANSPARENT })
		.press_fill(if on { c.raised } else { Color::TRANSPARENT });
	let button = if on {
		button
	} else {
		button.disabled(true).opacity(0.4)
	};
	button.child(text(title).font(LABEL).color(if on { c.text } else { c.dim }))
}

/// A destructive text button: the danger colour on a faint danger tint, so it reads before a hover.
pub fn button_danger(key: &str, title: &str) -> El {
	let c = colors();
	row()
		.key(key)
		.h(24.0)
		.px(8.0)
		.center_y()
		.radius(radius::SM)
		.fill(c.danger.alpha(0.10))
		.border(1.0, c.danger.alpha(0.45))
		.hover_fill(c.danger.alpha(0.18))
		.press_fill(c.danger.alpha(0.26))
		.child(text(title).font(LABEL).color(c.danger))
}

/// An icon button of the same idle and inert states, its name the accessible label.
pub fn icon_button(key: &str, title: &str, mark: &'static Icon, on: bool) -> El {
	let c = colors();
	let button = row()
		.key(key)
		.w(28.0)
		.h(24.0)
		.center()
		.radius(radius::SM)
		.fill(if on { c.field } else { Color::TRANSPARENT })
		.border(1.0, if on { c.line } else { Color::TRANSPARENT })
		.hover_fill(if on { c.raised } else { Color::TRANSPARENT })
		.press_fill(if on { c.raised } else { Color::TRANSPARENT });
	let button = if on {
		button
	} else {
		button.disabled(true).opacity(0.4)
	};
	button
		.label(title)
		.child(icon(mark, 15.0).color(if on { c.text } else { c.dim }))
}

/// A switch for a layer or panel: a quiet outlined cell while on, absent while off, and a raised
/// fill on hover and press, so the three states never look alike.
pub fn toggle(key: &str, title: &str, on: bool) -> El {
	let c = colors();
	row()
		.key(key)
		.h(24.0)
		.px(8.0)
		.gap(6.0)
		.center_y()
		.radius(radius::SM)
		.fill(if on { c.field } else { Color::TRANSPARENT })
		.border(1.0, c.line)
		.hover_fill(if on { c.raised } else { c.field })
		.press_fill(c.raised)
		.child(text(title).font(LABEL).color(if on { c.text } else { c.dim }))
}

/// A mode switch that is on: the accent ring marks the active mode, where [`toggle`]'s quiet cell
/// would read as just another enabled layer.
pub fn toggle_accent(key: &str, title: &str, on: bool) -> El {
	let c = colors();
	row()
		.key(key)
		.h(24.0)
		.px(8.0)
		.gap(6.0)
		.center_y()
		.radius(radius::SM)
		.fill(if on {
			c.accent.alpha(0.14)
		} else {
			Color::TRANSPARENT
		})
		.border(1.0, if on { c.accent.alpha(0.85) } else { c.line })
		.hover_fill(if on { c.accent.alpha(0.20) } else { c.field })
		.press_fill(c.raised)
		.child(text(title).font(LABEL).color(if on { c.text } else { c.dim }))
}
