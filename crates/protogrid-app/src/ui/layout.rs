// SPDX-License-Identifier: MPL-2.0
//! The structural helpers every panel shares: the push to the far end of a row, and the divider.

use rune::{El, el};

use crate::ui::tokens::colors;

/// Pushes what follows it in a row to the far end.
pub fn spacer() -> El {
	el().grow(1.0)
}

pub fn separator() -> El {
	el().w_full().h(1.0).fill(colors().line)
}
