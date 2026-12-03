// SPDX-License-Identifier: MPL-2.0
//! The sheet's world space (one tile is `TILE` units) and the camera that maps it to the pane.

use protogrid_core::{Rect, Tile};

/// World units per tile edge.
pub const TILE: f32 = 16.0;
/// Tiles per sheet edge.
pub const GRID: i32 = 80;
/// World units per sheet edge.
pub const WORLD: f32 = TILE * GRID as f32;

/// A world-space rectangle `[x, y, w, h]`.
pub type WorldRect = [f32; 4];

/// The tile under a world point; it may lie off the sheet.
pub fn tile_at(world: [f32; 2]) -> Tile {
	Tile::new((world[0] / TILE).floor() as i32, (world[1] / TILE).floor() as i32)
}

pub fn on_sheet(tile: Tile) -> bool {
	(0..GRID).contains(&tile.x) && (0..GRID).contains(&tile.y)
}

pub fn tile_rect(tile: Tile) -> WorldRect {
	[tile.x as f32 * TILE, tile.y as f32 * TILE, TILE, TILE]
}

pub fn rect_world(rect: Rect) -> WorldRect {
	[
		rect.min.x as f32 * TILE,
		rect.min.y as f32 * TILE,
		rect.w as f32 * TILE,
		rect.h as f32 * TILE,
	]
}

/// The smallest rectangle holding every one of `rects`; `None` for none.
pub fn bounds(rects: impl IntoIterator<Item = WorldRect>) -> Option<WorldRect> {
	rects
		.into_iter()
		.map(|[x, y, w, h]| [x, y, x + w, y + h])
		.reduce(|[x0, y0, x1, y1], [a0, b0, a1, b1]| [x0.min(a0), y0.min(b0), x1.max(a1), y1.max(b1)])
		.map(|[x0, y0, x1, y1]| [x0, y0, x1 - x0, y1 - y0])
}

/// The scale a zoom is easing towards and the pane point it keeps still.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomGoal {
	pub scale: f32,
	pub at: [f32; 2],
}

/// Seconds for a zoom to close about 63% of the remaining distance in log scale.
const ZOOM_EASE: f32 = 0.07;
/// How close (as a log ratio) a zoom must be to its goal to land on it.
const ZOOM_SETTLED: f32 = 1e-3;

/// Where the world sits in the pane: `screen = pan + scale * world`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
	pub scale: f32,
	pub pan: [f32; 2],
}

impl Camera {
	pub const MIN_SCALE: f32 = 0.2;
	pub const MAX_SCALE: f32 = 8.0;

	/// The whole sheet centred in a pane of `viewport` points.
	pub fn fitted(viewport: [f32; 2]) -> Camera {
		let scale = (viewport[0].min(viewport[1]) / WORLD).clamp(Self::MIN_SCALE, Self::MAX_SCALE);
		Camera {
			scale,
			pan: [
				(viewport[0] - WORLD * scale) / 2.0,
				(viewport[1] - WORLD * scale) / 2.0,
			],
		}
	}

	/// The camera that shows `target` centred in a pane of `viewport` points with `margin` points to
	/// spare on every side, as large as fits but never beyond `max_scale`.
	pub fn framing(target: WorldRect, viewport: [f32; 2], margin: f32, max_scale: f32) -> Camera {
		let [x, y, w, h] = target;
		let fit =
			((viewport[0] - 2.0 * margin) / w.max(TILE)).min((viewport[1] - 2.0 * margin) / h.max(TILE));
		let camera = Camera {
			scale: fit.clamp(Self::MIN_SCALE, max_scale.min(Self::MAX_SCALE)),
			pan: [0.0; 2],
		};
		camera.centered_on([x + w / 2.0, y + h / 2.0], viewport)
	}

	/// Scaled by `factor` (clamped) keeping the world point under `at` (pane points) where it is.
	pub fn zoomed_at(self, factor: f32, at: [f32; 2]) -> Camera {
		self.scaled_at((self.scale * factor).clamp(Self::MIN_SCALE, Self::MAX_SCALE), at)
	}

	/// At exactly `scale`, keeping the world point under `at` where it is.
	fn scaled_at(self, scale: f32, at: [f32; 2]) -> Camera {
		let ratio = scale / self.scale;
		Camera {
			scale,
			pan: [
				at[0] - (at[0] - self.pan[0]) * ratio,
				at[1] - (at[1] - self.pan[1]) * ratio,
			],
		}
	}

	/// This camera `dt` seconds further along an exponential ease to `goal`, and whether it arrived.
	/// Ease in log scale, so zooming in and out feel alike, about the goal's anchor.
	pub fn eased_to(self, goal: ZoomGoal, dt: f32) -> (Camera, bool) {
		let remaining = (goal.scale / self.scale).ln();
		if remaining.abs() < ZOOM_SETTLED {
			return (self.scaled_at(goal.scale, goal.at), true);
		}
		let progress = 1.0 - (-dt / ZOOM_EASE).exp();
		(self.zoomed_at((remaining * progress).exp(), goal.at), false)
	}

	pub fn panned(self, delta: [f32; 2]) -> Camera {
		Camera {
			pan: [self.pan[0] + delta[0], self.pan[1] + delta[1]],
			..self
		}
	}

	/// This camera moved so the world point `world` sits at the middle of a pane of `viewport` points.
	pub fn centered_on(self, world: [f32; 2], viewport: [f32; 2]) -> Camera {
		Camera {
			pan: [
				viewport[0] / 2.0 - world[0] * self.scale,
				viewport[1] / 2.0 - world[1] * self.scale,
			],
			..self
		}
	}

	pub fn to_world(self, screen: [f32; 2]) -> [f32; 2] {
		[
			(screen[0] - self.pan[0]) / self.scale,
			(screen[1] - self.pan[1]) / self.scale,
		]
	}

	/// The world rectangle a pane of `viewport` points shows, grown by `margin` pane points.
	pub fn visible(self, viewport: [f32; 2], margin: f32) -> WorldRect {
		let [x, y] = self.to_world([-margin, -margin]);
		[
			x,
			y,
			(viewport[0] + 2.0 * margin) / self.scale,
			(viewport[1] + 2.0 * margin) / self.scale,
		]
	}
}

#[cfg(test)]
mod tests;
