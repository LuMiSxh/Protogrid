// SPDX-License-Identifier: MPL-2.0
//! The grid, conduits and belt or pipe pieces of the sheet.

use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use crate::pieces::{Piece, pieces};
use protogrid_core::Rect;
use protogrid_core::catalog::Layer;
use rune::{Color, El, ImageFilter, LineCap, Shape, canvas_with, el, oklch};

use crate::camera::{TILE, rect_world};
use crate::scene::Scene;
use crate::sprites::{Sprites, Tiles};

use super::{layer, layer_color, ring};

pub fn grid(bounds: Rect, aic: Rect) -> El {
	layer(canvas_with(move |_, _| {
		let (minor, major) = (oklch(0.34, 0.01, 250.0), oklch(0.42, 0.01, 250.0));
		let sheet = rect_world(bounds);
		let inside = rect_world(aic);
		let mut shape = Shape::new().rect(sheet, oklch(0.22, 0.01, 250.0));
		if aic != bounds {
			let margin = oklch(0.30, 0.03, 95.0).alpha(0.18);
			let [x, y, w, h] = sheet;
			let [ax, ay, aw, ah] = inside;
			for [sx, sy, sw, sh] in [
				[x, y, w, ay - y],
				[x, ay + ah, w, y + h - (ay + ah)],
				[x, ay, ax - x, ah],
				[ax + aw, ay, x + w - (ax + aw), ah],
			] {
				if sw > 0.0 && sh > 0.0 {
					shape = shape.rect([sx, sy, sw, sh], margin);
				}
			}
		}
		let (x0, y0) = (bounds.min.x, bounds.min.y);
		let (x1, y1) = (x0 + bounds.w, y0 + bounds.h);
		for tx in x0..=x1 {
			let at = tx as f32 * TILE;
			let (color, width) = if tx % 8 == 0 { (major, 1.0) } else { (minor, 0.5) };
			shape = shape.line(
				[at, y0 as f32 * TILE],
				[at, y1 as f32 * TILE],
				width,
				LineCap::Butt,
				color,
			);
		}
		for ty in y0..=y1 {
			let at = ty as f32 * TILE;
			let (color, width) = if ty % 8 == 0 { (major, 1.0) } else { (minor, 0.5) };
			shape = shape.line(
				[x0 as f32 * TILE, at],
				[x1 as f32 * TILE, at],
				width,
				LineCap::Butt,
				color,
			);
		}
		if aic != bounds {
			shape = ring(shape, inside, 2.0, oklch(0.88, 0.17, 95.0));
		}
		shape
	}))
}

/// Belts and pipes as image tiles: one tiled element per straight stretch, one element per corner.
pub(super) fn conduits(scene: Rc<Scene>, sprites: Rc<Sprites>, wanted: Layer, small: bool) -> El {
	let tiles = if small {
		sprites.small_tiles(wanted)
	} else {
		sprites.tiles(wanted)
	};
	let pieces = scene
		.conduits()
		.iter()
		.filter(|run| run.layer == wanted)
		.flat_map(|run| pieces(&run.points));
	pieces.fold(layer(el()).instant_changes(), |world, piece| {
		world.child(piece_el(piece, tiles))
	})
}

pub(super) fn piece_el(piece: Piece, tiles: &Tiles) -> El {
	match piece {
		Piece::Straight { from, to, heading } => {
			let length = (to[0] - from[0]).abs() + (to[1] - from[1]).abs();
			let lane = tiles.lane();
			let [cx, cy] = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
			el().absolute(cx - length / 2.0, cy - lane / 2.0)
				.size(length, lane)
				.pixels_tile(tiles.straight(), [TILE, lane])
				.image_filter(ImageFilter::Linear)
				.rotate(quarter_turns(heading.quarter_turns()))
		}
		Piece::Corner {
			centre: [cx, cy],
			turn,
			quarter_turns: turns,
		} => el()
			.absolute(cx - TILE / 2.0, cy - TILE / 2.0)
			.size(TILE, TILE)
			.pixels(tiles.corner(turn))
			.image_filter(ImageFilter::Linear)
			.rotate(quarter_turns(turns)),
	}
}

pub(super) fn quarter_turns(turns: u8) -> f32 {
	f32::from(turns) * FRAC_PI_2
}

/// The colour and world-unit width of a conduit layer.
pub(super) fn conduit_style(layer: Layer) -> (Color, f32) {
	match layer {
		Layer::Belt => (layer_color(layer), TILE * 0.5625),
		Layer::Pipe => (layer_color(layer), 5.0),
	}
}
