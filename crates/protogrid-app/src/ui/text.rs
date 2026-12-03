// SPDX-License-Identifier: MPL-2.0
//! Text and icons: the four type roles, and the square in front of an item or building name.

use protogrid_core::catalog::{BuildingId, ItemId};
use rune::{El, el, text};

use crate::sprites::Sprites;
use crate::ui::tokens::{HEADING, LABEL, NUMBER, colors};

/// The side of the square slot in front of an item or building name.
pub const ICON: f32 = 16.0;

pub fn label(content: impl Into<String>) -> El {
	text(content).font(LABEL).color(colors().text)
}

pub fn dim(content: impl Into<String>) -> El {
	text(content).font(LABEL).color(colors().dim)
}

pub fn number(content: impl Into<String>) -> El {
	text(content).font(NUMBER).color(colors().text)
}

pub fn heading(content: &str) -> El {
	text(content).font(HEADING).color(colors().dim)
}

/// The name of a floating window: bright, unlike the dim section headings inside it.
pub fn title(content: &str) -> El {
	text(content).font(HEADING).color(colors().text)
}

/// What an icon shows: a facility's picture or an item's, each with its own image in [`Sprites`].
pub enum Icon<'a> {
	Building(&'a BuildingId),
	Item(&'a ItemId),
}

/// The square in front of an item or building name: the game's image, or a grey square for an id the
/// game has no image for.
pub fn icon(sprites: &Sprites, icon: Icon<'_>) -> El {
	icon_sized(sprites, icon, ICON)
}

/// [`icon`] at an arbitrary side, for a list that shows a larger image than a label line.
pub fn icon_sized(sprites: &Sprites, icon: Icon<'_>, side: f32) -> El {
	let (id, image) = match icon {
		Icon::Building(id) => (id.0.as_str(), sprites.building_icon(&id.0)),
		Icon::Item(id) => (id.0.as_str(), sprites.item_icon(&id.0)),
	};
	let slot = el().w(side).h(side).role("img").label(id);
	match image {
		Some(pixels) => slot.pixels(pixels),
		None => slot.fill(colors().raised),
	}
}
