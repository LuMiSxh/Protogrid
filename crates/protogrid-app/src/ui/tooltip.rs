// SPDX-License-Identifier: MPL-2.0
//! The card that trails the pointer: a small glass popover.

use rune::El;

use crate::ui::glass::glass;
use crate::ui::tokens::radius;

/// A compact glass card that trails the pointer, with `width` points of content.
pub fn tooltip(key: &str, width: f32) -> El {
	glass(radius::LG).key(key).w(width).padding(8.0).gap(3.0)
}
