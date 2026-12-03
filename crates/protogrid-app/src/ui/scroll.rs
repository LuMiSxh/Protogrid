// SPDX-License-Identifier: MPL-2.0
//! Scroll viewports whose bar stays in view while the content overflows.

use rune::{El, ScrollSpec};
use rune_kit::{ScrollBar, ScrollBarStyle};

use crate::ui::tokens::colors;

/// A vertical scroll viewport `height` points tall whose scroll bar stays in view while the content
/// overflows.
pub fn scroll_list(list: El, height: f32) -> El {
	scrollbar(list.scroll(ScrollSpec::default()).h(height))
}

/// A vertical scroll viewport that fills the space its parent leaves it, whose scroll bar stays in
/// view while the content overflows. The parent chain must pass the space down with `grow`.
pub fn scroll_fill(list: El) -> El {
	scrollbar(list.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0))
}

/// `viewport`, a scroll viewport already sized, with a narrow quiet thumb that stays in view while
/// its content overflows: no track, rounded ends and half-strength dim at rest.
pub fn scrollbar(viewport: El) -> El {
	let c = colors();
	viewport.scroll_bar_styled(
		ScrollBarStyle::native(c.dim.alpha(0.5), c.dim.alpha(0.8))
			.width(3.0)
			.hover_width(3.0)
			.always_visible(),
	)
}
