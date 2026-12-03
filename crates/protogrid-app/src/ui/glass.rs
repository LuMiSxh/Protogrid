// SPDX-License-Identifier: MPL-2.0
//! The two surfaces the chrome is built from: [`glass`] for floating chrome, which frosts what is
//! behind it, and [`matte`] for the bodies, lists and inputs that sit on it. No glass on glass, no
//! glow, no colour in the shadow.

use rune::{Color, El, Shadow, col, row};

use crate::ui::tokens::{
	self, GLASS_SHADOW_ALPHA, GLASS_SHADOW_BLUR, GLASS_SHADOW_Y, MATTE_HIGHLIGHT, colors, glass_fill,
};

/// A floating glass surface with corner `radius`: blur, tint, a uniform hairline ring with an extra
/// top-lit rim and one neutral shadow, laid out as a column.
pub fn glass(radius: f32) -> El {
	shell(col(), radius)
}

/// [`glass`] laid out as a row, for the horizontal bars that float: the dock and the sim transport.
pub fn glass_row(radius: f32) -> El {
	shell(row(), radius)
}

fn shell(surface: El, radius: f32) -> El {
	surface
		.radius(radius)
		.backdrop_blur(tokens::GLASS_BLUR)
		.fill(glass_fill())
		.border(1.0, colors().line)
		.box_shadow(Shadow {
			y: 1.0,
			color: Color::WHITE.alpha(tokens::GLASS_HIGHLIGHT),
			inset: true,
			..Shadow::default()
		})
		.shadow(
			GLASS_SHADOW_Y,
			GLASS_SHADOW_BLUR,
			Color::BLACK.alpha(GLASS_SHADOW_ALPHA),
		)
}

/// A matte body with corner `radius`: the opaque panel fill, a uniform hairline and a faint top rim,
/// with no blur or shadow, so dense lists and inputs stay readable over glass.
pub fn matte(radius: f32) -> El {
	col()
		.radius(radius)
		.fill(colors().panel)
		.border(1.0, colors().line)
		.box_shadow(Shadow {
			y: 1.0,
			color: Color::WHITE.alpha(MATTE_HIGHLIGHT),
			inset: true,
			..Shadow::default()
		})
}
