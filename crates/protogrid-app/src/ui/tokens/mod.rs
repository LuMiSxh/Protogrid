// SPDX-License-Identifier: MPL-2.0
//! The design tokens every element draws from: the cold graphite ramp, type, the 4 px spacing and
//! 8/12/16 radius scales, the glass material constants and the presence spring. The accent marks
//! selection, the active tool and focus, and nothing else.

use std::sync::LazyLock;

use protogrid_core::catalog::Rarity;
use rune::tok::{motion, type_};
use rune::{Color, TextStyle, Transition, oklch};

use crate::sim::Tone;

pub const LABEL: TextStyle = type_::LABEL;
/// Numbers: monospaced, so columns of rates line up.
pub const NUMBER: TextStyle = type_::LABEL.mono();
pub const HEADING: TextStyle = TextStyle::new(11.0, 600.0);

/// The 4 px spacing scale: one step, then the usual gaps and paddings.
pub mod space {
	pub const S1: f32 = 4.0;
	pub const S2: f32 = 8.0;
	pub const S3: f32 = 12.0;
	pub const S4: f32 = 16.0;
	pub const S5: f32 = 20.0;
	pub const S6: f32 = 24.0;
}

/// The corner scale: chips and buttons, HUD rows and cards, then panels and popovers.
pub mod radius {
	pub const SM: f32 = 8.0;
	pub const MD: f32 = 12.0;
	pub const LG: f32 = 16.0;
}

/// The backdrop blur's Gaussian sigma, in points.
pub const GLASS_BLUR: f32 = 18.0;
/// The glass tint's own alpha over the blurred backdrop: low enough that the frost reads through.
pub const GLASS_ALPHA: f32 = 0.48;
/// The extra white alpha of the top rim drawn inside the uniform hairline.
pub const GLASS_HIGHLIGHT: f32 = 0.26;
/// The faint top rim that keeps a matte body from reading as a flat rectangle.
pub const MATTE_HIGHLIGHT: f32 = 0.06;
/// The one neutral ambient shadow: offset, CSS blur (2 sigma) and black alpha.
pub const GLASS_SHADOW_Y: f32 = 8.0;
pub const GLASS_SHADOW_BLUR: f32 = 24.0;
pub const GLASS_SHADOW_ALPHA: f32 = 0.45;

/// The cold translucent tint a glass surface lays over its blur.
const GLASS_TINT: &str = "#14181e";

pub struct Colors {
	pub bg: Color,
	pub panel: Color,
	pub raised: Color,
	pub field: Color,
	pub line: Color,
	pub text: Color,
	pub dim: Color,
	pub accent: Color,
	pub on_accent: Color,
	pub danger: Color,
}

static COLORS: LazyLock<Colors> = LazyLock::new(|| Colors {
	bg: shade("#0e1013"),
	panel: shade("#16181c"),
	raised: shade("#1d2126"),
	field: shade("#101216"),
	line: shade("#2a2f36"),
	text: shade("#eef1f5"),
	dim: shade("#8f97a3"),
	accent: shade("#58b6ff"),
	on_accent: shade("#0d1116"),
	danger: shade("#ff5d5d"),
});

fn shade(code: &str) -> Color {
	rune::color::hex(code).unwrap_or(Color::WHITE)
}

pub fn colors() -> &'static Colors {
	&COLORS
}

/// The fill of a glass surface: the cold tint at its glass alpha, drawn over the blur.
pub fn glass_fill() -> Color {
	shade(GLASS_TINT).alpha(GLASS_ALPHA)
}

/// The ring colour of an item badge: the game's quality colours, grey through green, blue and purple to
/// gold. Estimated.
pub fn rarity_color(rarity: Rarity) -> Color {
	match rarity {
		Rarity::Common => oklch(0.72, 0.01, 250.0),
		Rarity::Uncommon => oklch(0.74, 0.17, 145.0),
		Rarity::Rare => oklch(0.70, 0.14, 245.0),
		Rarity::Epic => oklch(0.66, 0.20, 305.0),
		Rarity::Legendary => oklch(0.82, 0.15, 85.0),
	}
}

/// The one warning amber: the shared tone of every abnormal-but-live ISA-101 status and of the
/// warnings overlay. It sits cold enough to belong with the graphite ramp.
pub fn warning() -> Color {
	shade("#d9a13c")
}

/// The Power overlay's coverage fill, which the legend swatch shares.
pub fn power_cover() -> Color {
	oklch(0.85, 0.12, 95.0)
}

/// The Gas overlay's environment fill: a cold, desaturated steel that sits apart from power's amber.
pub fn gas_cover() -> Color {
	oklch(0.72, 0.05, 205.0)
}

/// A facility's status colour in Simulate mode. Running and idle have none: the absence of a tint
/// is the all-running signal, and an abnormal unit gets one shared amber or the danger red.
pub fn tone_color(tone: Tone) -> Option<Color> {
	Some(match tone {
		Tone::Running | Tone::Idle => return None,
		Tone::Starved | Tone::Overfed | Tone::BackedUp | Tone::Clogged | Tone::Refusing => warning(),
		Tone::Unpowered => colors().danger,
	})
}

/// How a floating panel or card enters and leaves: a short spring, a fade and a barely visible scale.
pub fn presence() -> Transition {
	Transition::scale(0.98)
		.combined(Transition::offset(0.0, 4.0))
		.springs(motion::pair::SNAP)
}

#[cfg(test)]
mod tests;
