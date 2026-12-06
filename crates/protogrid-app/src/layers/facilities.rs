// SPDX-License-Identifier: MPL-2.0
//! Facilities: bodies, glyphs, badges and placeholders for each building.

use std::rc::Rc;

use crate::ui;
use protogrid_core::Rotation;
use protogrid_core::catalog::{Layer, Rarity};
use rune::tok::motion;
use rune::{Color, El, LineCap, Shape, Spring, Transition, canvas, el, oklch};

use crate::camera::{TILE, WorldRect, rect_world, tile_rect};
use crate::input::Overlay;
use crate::scene::{Placed, Scene};
use crate::sprites::Sprites;

use super::{MARK, layer, ring};

/// The layer a facility is drawn and picked on: an underground inlet or outlet goes with the
/// undergrounds; a belt unit sits on the belts, under the pipes, and a pipe unit on the pipes; every
/// other facility goes with the facilities.
pub fn layer_of(placed: &Placed) -> Overlay {
	match placed.unit_layer {
		Some(Layer::Belt) => Overlay::Belts,
		Some(Layer::Pipe) => Overlay::Pipes,
		None if placed.is_underground() => Overlay::Underground,
		None => Overlay::Facilities,
	}
}

/// Building parts keep their place and turn instantly, and fade out when the building is removed.
fn building_el(el: El) -> El {
	el.motion(Spring::NONE).rotate_motion(Spring::NONE).transition(
		Transition::asymmetric(Transition::none(), Transition::opacity()).springs(motion::pair::SNAP),
	)
}

/// Each facility of `wanted` as its composed image turned to its rotation, with its glyph and item badge
/// upright on top. A facility with no image shows as a plain outlined rectangle.
pub(super) fn facilities(scene: Rc<Scene>, sprites: Rc<Sprites>, wanted: Overlay) -> El {
	let (drawn, bare): (Vec<_>, Vec<_>) = scene
		.facilities()
		.iter()
		.filter(|placed| layer_of(placed) == wanted)
		.partition(|placed| sprites.building(&placed.building).is_some());
	let world = drawn.iter().fold(layer(el()), |world, placed| {
		let rect = rect_world(placed.rect);
		let body = facility_body(&sprites, &placed.building, rect, placed.rotation)
			.map(|body| body.key(format!("facility-{}-body", placed.id.0)))
			.map(building_el);
		let badge = placed
			.badge
			.as_deref()
			.and_then(|item| badge_el(&sprites, item, placed.badge_rarity, rect))
			.map(|badge| badge.key(format!("facility-{}-badge", placed.id.0)))
			.map(building_el);
		let glyph = glyph_el(&sprites, &placed.building, rect)
			.map(|glyph| glyph.key(format!("facility-{}-glyph", placed.id.0)))
			.map(building_el);
		let port_icons = placed.port_icons.iter().filter_map(|icon| {
			badge_el(&sprites, &icon.item, icon.rarity, tile_rect(icon.tile))
				.map(|badge| badge.key(format!("facility-{}-port-{}-icon", placed.id.0, icon.port)))
				.map(building_el)
		});
		body.into_iter()
			.chain(glyph)
			.chain(badge)
			.chain(port_icons)
			.fold(world, El::child)
	});
	let shape = bare.iter().fold(Shape::new(), |shape, placed| {
		let rect = rect_world(placed.rect);
		if placed.sim_only {
			return placeholder(shape, rect, ui::colors().accent);
		}
		ring(
			shape.rect(rect, oklch(0.45, 0.02, 250.0)),
			rect,
			MARK,
			oklch(0.75, 0.02, 250.0),
		)
	});
	let badges = bare.iter().filter(|placed| placed.sim_only).filter_map(|placed| {
		let item = placed.badge.as_deref()?;
		badge_el(&sprites, item, placed.badge_rarity, rect_world(placed.rect))
			.map(|badge| badge.key(format!("facility-{}-badge", placed.id.0)))
			.map(building_el)
	});
	world.child(layer(canvas(shape))).children(badges)
}

/// A building protogrid has and the game does not: an outlined tile with a plus in `color`.
fn placeholder(shape: Shape, rect: WorldRect, color: Color) -> Shape {
	let [x, y, w, h] = rect;
	let (cx, cy, arm) = (x + w / 2.0, y + h / 2.0, w.min(h) * 0.25);
	ring(shape, rect, MARK, color)
		.line([cx - arm, cy], [cx + arm, cy], MARK, LineCap::Butt, color)
		.line([cx, cy - arm], [cx, cy + arm], MARK, LineCap::Butt, color)
}

/// The body image of one facility on `rect`, turned about the centre; none when the building has no
/// image.
pub(super) fn facility_body(
	sprites: &Sprites,
	building: &str,
	rect: WorldRect,
	rotation: Rotation,
) -> Option<El> {
	let pixels = sprites.building(building)?;
	let [x, y, w, h] = body_rect(rect, rotation);
	Some(
		el().absolute(x, y)
			.size(w, h)
			.pixels(pixels)
			.rotate(f32::from(u16::from(rotation)).to_radians()),
	)
}

/// The glyph of a building, upright at the centre of `rect`; none when the building has none.
pub(super) fn glyph_el(sprites: &Sprites, building: &str, rect: WorldRect) -> Option<El> {
	let pixels = sprites.glyph(building)?;
	let side = rect[2].min(rect[3]);
	Some(
		el().absolute(rect[0] + (rect[2] - side) / 2.0, rect[1] + (rect[3] - side) / 2.0)
			.size(side, side)
			.pixels(pixels),
	)
}

/// The item badge is one tile across, as measured on the game's blueprint view (a third of a 3x3
/// machine's edge). Its swap mark is 0.28 tile wide, centred 0.39 tile right of and 0.41 above the badge.
const BADGE: f32 = TILE;

const SWAP: f32 = TILE * 0.28;

const SWAP_AT: [f32; 2] = [TILE * 0.39, -TILE * 0.41];

/// The upright item badge at the centre of `rect`: the item's icon on a dark disc with a thin ring,
/// and on a machine (a control port is one tile) the swap mark the game shows beside it. None when
/// the game has no icon for the item.
fn badge_el(sprites: &Sprites, item: &str, rarity: Rarity, rect: WorldRect) -> Option<El> {
	let icon = sprites.item_icon(item)?;
	let diameter = BADGE;
	let inner = diameter * 0.7;
	let swap = (rect[2].min(rect[3]) > TILE).then(|| {
		el().absolute(
			(diameter - SWAP) / 2.0 + SWAP_AT[0],
			(diameter - SWAP) / 2.0 + SWAP_AT[1],
		)
		.size(SWAP, SWAP)
		.pixels(sprites.swap_mark())
	});
	Some(
		el().absolute(
			rect[0] + (rect[2] - diameter) / 2.0,
			rect[1] + (rect[3] - diameter) / 2.0,
		)
		.size(diameter, diameter)
		.fill(oklch(0.2, 0.01, 250.0))
		.corners([diameter / 2.0; 4])
		.border(1.0, ui::rarity_color(rarity))
		.child(
			el().absolute((diameter - inner) / 2.0, (diameter - inner) / 2.0)
				.size(inner, inner)
				.pixels(icon),
		)
		.children(swap),
	)
}

/// Where the body image is laid before it is turned about the footprint's centre: a quarter turn
/// swaps its width and height, so the turned image fills `rect`.
pub(super) fn body_rect([x, y, w, h]: WorldRect, rotation: Rotation) -> WorldRect {
	let turned = matches!(rotation, Rotation::Deg90 | Rotation::Deg270);
	let (width, height) = if turned { (h, w) } else { (w, h) };
	[x + (w - width) / 2.0, y + (h - height) / 2.0, width, height]
}
