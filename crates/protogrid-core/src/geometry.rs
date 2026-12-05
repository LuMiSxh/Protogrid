// SPDX-License-Identifier: MPL-2.0
//! Rotated footprints and ports.
//!
//! Rotation is clockwise. A facility's `at` is the top-left tile of its rotated footprint.

use crate::catalog::{BuildingDef, Flow, Layer, PortDef, Side, Size};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Tile {
	pub x: i32,
	pub y: i32,
}

impl Tile {
	pub const fn new(x: i32, y: i32) -> Self {
		Self { x, y }
	}

	/// Saturates instead of overflowing, so a huge offset lands out of every sheet.
	pub const fn shifted(self, dx: i32, dy: i32) -> Self {
		Self {
			x: self.x.saturating_add(dx),
			y: self.y.saturating_add(dy),
		}
	}

	pub const fn neighbor(self, side: Side) -> Self {
		match side {
			Side::North => self.shifted(0, -1),
			Side::East => self.shifted(1, 0),
			Side::South => self.shifted(0, 1),
			Side::West => self.shifted(-1, 0),
		}
	}

	pub fn is_adjacent(self, other: Self) -> bool {
		let (dx, dy) = (self.x.abs_diff(other.x), self.y.abs_diff(other.y));
		u64::from(dx) + u64::from(dy) == 1
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub enum Rotation {
	#[default]
	Deg0,
	Deg90,
	Deg180,
	Deg270,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("rotation must be 0, 90, 180 or 270 degrees, got {0}")]
pub struct InvalidRotation(pub u16);

impl From<Rotation> for u16 {
	fn from(rotation: Rotation) -> Self {
		match rotation {
			Rotation::Deg0 => 0,
			Rotation::Deg90 => 90,
			Rotation::Deg180 => 180,
			Rotation::Deg270 => 270,
		}
	}
}

impl TryFrom<u16> for Rotation {
	type Error = InvalidRotation;

	fn try_from(degrees: u16) -> Result<Self, InvalidRotation> {
		match degrees {
			0 => Ok(Self::Deg0),
			90 => Ok(Self::Deg90),
			180 => Ok(Self::Deg180),
			270 => Ok(Self::Deg270),
			other => Err(InvalidRotation(other)),
		}
	}
}

impl Rotation {
	pub const ALL: [Self; 4] = [Self::Deg0, Self::Deg90, Self::Deg180, Self::Deg270];

	const fn quarter_turns(self) -> u8 {
		match self {
			Self::Deg0 => 0,
			Self::Deg90 => 1,
			Self::Deg180 => 2,
			Self::Deg270 => 3,
		}
	}

	pub fn side(self, side: Side) -> Side {
		(0..self.quarter_turns()).fold(side, |side, _| turn_clockwise(side))
	}

	/// This rotation turned `quarter_turns` more quarter turns clockwise.
	pub fn turned(self, quarter_turns: u8) -> Self {
		Self::ALL[usize::from((self.quarter_turns() + quarter_turns) % 4)]
	}

	/// Maps a tile of an unrotated `size` footprint to its tile in the rotated footprint, relative
	/// to the rotated footprint's top-left corner.
	fn local_tile(self, size: Size, x: i32, y: i32) -> (i32, i32) {
		let (w, h) = (i32::from(size.w), i32::from(size.h));
		match self {
			Self::Deg0 => (x, y),
			Self::Deg90 => (h - 1 - y, x),
			Self::Deg180 => (w - 1 - x, h - 1 - y),
			Self::Deg270 => (y, w - 1 - x),
		}
	}

	/// The footprint's `(width, height)` after this rotation: the two swap on a quarter turn.
	pub fn extent(self, size: Size) -> (i32, i32) {
		let (w, h) = (i32::from(size.w), i32::from(size.h));
		match self {
			Self::Deg0 | Self::Deg180 => (w, h),
			Self::Deg90 | Self::Deg270 => (h, w),
		}
	}
}

const fn turn_clockwise(side: Side) -> Side {
	match side {
		Side::North => Side::East,
		Side::East => Side::South,
		Side::South => Side::West,
		Side::West => Side::North,
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Rect {
	pub min: Tile,
	pub w: i32,
	pub h: i32,
}

impl Rect {
	pub fn tiles(self) -> impl Iterator<Item = Tile> {
		(0..self.h).flat_map(move |dy| (0..self.w).map(move |dx| self.min.shifted(dx, dy)))
	}

	/// The rectangle grown by `by` tiles on every side.
	pub fn grown(self, by: i32) -> Rect {
		Rect {
			min: self.min.shifted(-by, -by),
			w: self.w + 2 * by,
			h: self.h + 2 * by,
		}
	}

	/// Whether `other` lies completely inside this rectangle.
	pub fn contains_rect(self, other: Rect) -> bool {
		other.min.x >= self.min.x
			&& other.min.y >= self.min.y
			&& other.min.x + other.w <= self.min.x + self.w
			&& other.min.y + other.h <= self.min.y + self.h
	}

	/// Whether the two rectangles share a tile.
	pub fn overlaps(self, other: Rect) -> bool {
		self.min.x < other.min.x + other.w
			&& other.min.x < self.min.x + self.w
			&& self.min.y < other.min.y + other.h
			&& other.min.y < self.min.y + self.h
	}

	/// Whether `tile` lies inside the rectangle.
	pub fn contains(self, tile: Tile) -> bool {
		tile.x >= self.min.x
			&& tile.x < self.min.x + self.w
			&& tile.y >= self.min.y
			&& tile.y < self.min.y + self.h
	}

	/// The tiles the two rectangles share, or `None` when they do not meet.
	pub fn intersection(self, other: Rect) -> Option<Rect> {
		let min = Tile::new(self.min.x.max(other.min.x), self.min.y.max(other.min.y));
		let max = Tile::new(
			(self.min.x + self.w).min(other.min.x + other.w),
			(self.min.y + self.h).min(other.min.y + other.h),
		);
		(min.x < max.x && min.y < max.y).then_some(Rect {
			min,
			w: max.x - min.x,
			h: max.y - min.y,
		})
	}
}

/// A port in world coordinates. `tile` is inside the footprint; a conduit starts or ends on
/// [`PortPlacement::outside`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortPlacement {
	pub tile: Tile,
	pub side: Side,
	pub flow: Flow,
	pub layer: Layer,
}

impl PortPlacement {
	pub const fn outside(&self) -> Tile {
		self.tile.neighbor(self.side)
	}

	/// Whether `other` faces this port across their shared edge on the same layer. A support unit or
	/// underground end may own that shared tile and join directly; two production ports may not.
	pub fn faces(&self, other: &Self) -> bool {
		self.layer == other.layer
			&& self.flow != other.flow
			&& self.outside() == other.tile
			&& other.outside() == self.tile
	}
}

/// A building definition put on the grid.
#[derive(Debug, Clone, Copy)]
pub struct Placement<'a> {
	pub def: &'a BuildingDef,
	pub at: Tile,
	pub rotation: Rotation,
}

impl Placement<'_> {
	pub fn footprint(&self) -> Rect {
		let (w, h) = self.rotation.extent(self.def.size);
		Rect { min: self.at, w, h }
	}

	/// The area this facility's environment covers, if it projects one.
	pub fn environment_area(&self) -> Option<Rect> {
		let environment = self.def.environment.as_ref()?;
		Some(self.footprint().grown(i32::from(environment.radius)))
	}

	/// The ports in catalog order; the index is what a [`crate::PortRef`] names.
	pub fn ports(&self) -> impl Iterator<Item = PortPlacement> {
		self.def.ports.iter().map(|port| self.place_port(port))
	}

	pub fn port(&self, index: usize) -> Option<PortPlacement> {
		self.def.ports.get(index).map(|port| self.place_port(port))
	}

	fn place_port(&self, port: &PortDef) -> PortPlacement {
		let size = self.def.size;
		let offset = i32::from(port.offset);
		let (x, y) = match port.side {
			Side::North => (offset, 0),
			Side::South => (offset, i32::from(size.h) - 1),
			Side::West => (0, offset),
			Side::East => (i32::from(size.w) - 1, offset),
		};
		let (dx, dy) = self.rotation.local_tile(size, x, y);
		PortPlacement {
			tile: self.at.shifted(dx, dy),
			side: self.rotation.side(port.side),
			flow: port.flow,
			layer: port.layer,
		}
	}
}
