// SPDX-License-Identifier: MPL-2.0
//! The belt and pipe tiles protogrid draws with, generated rather than copied from the game: a bright
//! body inside a thick, slightly translucent ring. Pure: a name in, an image out.
//!
//! A straight tile is a horizontal lane through the middle of the tile. A corner tile is a quarter
//! annulus around the top-right corner, so its cross-section on the top and right edges matches the
//! straight tile exactly. Rendering happens at [`SUPERSAMPLE`] times the tile and is filtered down,
//! which antialiases every edge without a second pass.

use image::Rgba;
use image::RgbaImage;
use image::imageops::FilterType;

/// Pixels per tile edge.
const TILE: u32 = 128;
/// The drawing is rendered at this multiple of the tile and filtered down.
const SUPERSAMPLE: u32 = 4;
const SIDE: u32 = TILE * SUPERSAMPLE;
const SCALE: f32 = SUPERSAMPLE as f32;
/// The centreline radius of a corner, in tile pixels.
const CORNER_RADIUS: f32 = 64.0;

/// How a lane is coloured and how wide its body and ring are, in tile pixels.
#[derive(Clone, Copy)]
struct Style {
	body: [u8; 3],
	ring: [u8; 3],
	ring_alpha: f32,
	ink: [u8; 3],
	/// Half the body's width.
	body_half: f32,
	/// Half the ring's outer width.
	ring_half: f32,
}

/// The belt's bright yellow body in a dark palette.
const BELT: Style = Style {
	body: [246, 232, 94],
	ring: [251, 240, 140],
	ring_alpha: 0.35,
	ink: [46, 48, 50],
	body_half: 32.0,
	// The ring is two thirds of its former thickness, so the belt stays light on the canvas.
	ring_half: 45.3,
};

/// The pipe's cold steel body and a pale, slightly translucent ring.
const PIPE: Style = Style {
	body: [59, 66, 70],
	ring: [174, 191, 196],
	ring_alpha: 0.30,
	ink: [201, 212, 214],
	body_half: 20.0,
	ring_half: 28.0,
};

/// Arrow length and half width, and the dot's side and distance behind the arrow, in tile pixels.
const ARROW_LENGTH: f32 = 22.0;
const ARROW_HALF_WIDTH: f32 = 9.0;
const DOT_SIDE: f32 = 6.0;
const DOT_BEHIND: f32 = ARROW_LENGTH + 5.0;

/// The straight tile of `style`, its lane across the middle.
fn straight(style: Style) -> RgbaImage {
	let centre = SIDE as f32 / 2.0;
	let mut image = paint(
		style,
		Band::tile(0.0, style.body_half),
		Band::tile(0.0, style.ring_half),
		|_, y| (y + 0.5 - centre).abs(),
	);
	arrow(&mut image, style, [centre, centre], 0.0);
	downsample(image)
}

/// A corner tile of `style`: the lane turns around the top-right corner, connecting the middle of the
/// top edge and the middle of the right edge. `turn` 0 carries the arrow clockwise (top to right), 1
/// the other way (right to top).
fn corner(style: Style, turn: u8) -> RgbaImage {
	let mut image = paint(
		style,
		Band::tile(CORNER_RADIUS - style.body_half, CORNER_RADIUS + style.body_half),
		Band::tile(CORNER_RADIUS - style.ring_half, CORNER_RADIUS + style.ring_half),
		|x, y| (SIDE as f32 - (x + 0.5)).hypot(y + 0.5),
	);
	let diagonal = CORNER_RADIUS * SCALE / std::f32::consts::SQRT_2;
	let centre = [SIDE as f32 - diagonal, diagonal];
	let angle = if turn == 0 {
		std::f32::consts::FRAC_PI_4
	} else {
		std::f32::consts::PI * 1.25
	};
	arrow(&mut image, style, centre, angle);
	downsample(image)
}

/// The tile named `name`, or `None` for a name that is no conduit tile.
pub fn named(name: &str) -> Option<RgbaImage> {
	match name {
		"icon_belt_grid.png" => Some(straight(BELT)),
		"icon_belt_corner_1.png" => Some(corner(BELT, 0)),
		"icon_belt_corner_2.png" => Some(corner(BELT, 1)),
		"icon_pipe_grid.png" => Some(straight(PIPE)),
		"icon_pipe_corner_1.png" => Some(corner(PIPE, 0)),
		"icon_pipe_corner_2.png" => Some(corner(PIPE, 1)),
		_ => None,
	}
}

/// A band of distances from the shape's centre, in supersampled pixels.
#[derive(Clone, Copy)]
struct Band {
	inner: f32,
	outer: f32,
}

impl Band {
	/// A band whose radii are given in tile pixels.
	fn tile(inner: f32, outer: f32) -> Band {
		Band {
			inner: inner * SCALE,
			outer: outer * SCALE,
		}
	}

	fn holds(&self, distance: f32) -> bool {
		(self.inner..=self.outer).contains(&distance)
	}
}

/// The part of a lane a distance falls in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
	Body,
	Ring,
}

impl Part {
	fn colour(self, style: Style) -> Rgba<u8> {
		match self {
			Part::Body => Rgba([style.body[0], style.body[1], style.body[2], 255]),
			Part::Ring => Rgba([
				style.ring[0],
				style.ring[1],
				style.ring[2],
				(style.ring_alpha * 255.0).round() as u8,
			]),
		}
	}
}

/// Paints the body and ring bands, where `distance` gives a pixel's distance from the shape's centre.
fn paint(style: Style, body: Band, ring: Band, distance: impl Fn(f32, f32) -> f32) -> RgbaImage {
	let mut image = RgbaImage::new(SIDE, SIDE);
	for (x, y, pixel) in image.enumerate_pixels_mut() {
		let at = distance(x as f32 + 0.5, y as f32 + 0.5);
		*pixel = if body.holds(at) {
			Part::Body.colour(style)
		} else if ring.holds(at) {
			Part::Ring.colour(style)
		} else {
			Rgba([0, 0, 0, 0])
		};
	}
	image
}

/// Draws the arrow and its dot at `centre`, pointing along `angle` radians.
fn arrow(image: &mut RgbaImage, style: Style, centre: [f32; 2], angle: f32) {
	let (sin, cos) = angle.sin_cos();
	let length = ARROW_LENGTH * SCALE;
	let half = ARROW_HALF_WIDTH * SCALE;
	let dot = DOT_SIDE * SCALE / 2.0;
	let behind = DOT_BEHIND * SCALE;
	for (x, y, pixel) in image.enumerate_pixels_mut() {
		let (dx, dy) = (x as f32 + 0.5 - centre[0], y as f32 + 0.5 - centre[1]);
		let along = dx * cos + dy * sin;
		let across = -dx * sin + dy * cos;
		let in_arrow =
			(-length..=length).contains(&along) && across.abs() <= (length - along) * half / (2.0 * length);
		let in_dot = (along + behind).abs() <= dot && across.abs() <= dot;
		if in_arrow || in_dot {
			*pixel = Rgba([style.ink[0], style.ink[1], style.ink[2], 255]);
		}
	}
}

/// Filters the supersampled drawing down to one tile.
fn downsample(image: RgbaImage) -> RgbaImage {
	image::imageops::resize(&image, TILE, TILE, FilterType::Lanczos3)
}

#[cfg(test)]
mod tests;
