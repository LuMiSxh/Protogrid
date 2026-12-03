// SPDX-License-Identifier: MPL-2.0
//! A belt or pipe run cut into the tiles that draw it: straight stretches and corners. Pure
//! geometry over a run's polyline; the layers turn each piece into an image element.

use std::collections::BTreeSet;

use protogrid_core::Tile;

use crate::camera::TILE;

/// How far, in world units, a straight stretch reaches into the corner tile it meets. Two antialiased
/// edges that only touch leave a faint line of canvas between them; the corner is drawn over the overlap.
const SEAM: f32 = 0.5;

/// A direction of travel on the grid, in clockwise order from east.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading {
	East,
	South,
	West,
	North,
}

impl Heading {
	fn of(from: [f32; 2], to: [f32; 2]) -> Heading {
		let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
		match (dx.abs() >= dy.abs(), dx >= 0.0, dy >= 0.0) {
			(true, true, _) => Heading::East,
			(true, false, _) => Heading::West,
			(false, _, true) => Heading::South,
			(false, _, false) => Heading::North,
		}
	}

	fn unit(self) -> [f32; 2] {
		match self {
			Heading::East => [1.0, 0.0],
			Heading::South => [0.0, 1.0],
			Heading::West => [-1.0, 0.0],
			Heading::North => [0.0, -1.0],
		}
	}

	/// Clockwise quarter turns from east.
	pub fn quarter_turns(self) -> u8 {
		self as u8
	}
}

/// Which way a corner bends, and so which of the two corner tiles it takes. The tiles show the same
/// bend with the flow in opposite directions: `Counterclockwise` is drawn for a run coming from the
/// north and leaving east, `Clockwise` for one coming from the east and leaving north.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
	Counterclockwise = 0,
	Clockwise = 1,
}

impl Turn {
	/// The heading a run has on entering a corner tile as it is drawn.
	fn drawn_heading(self) -> Heading {
		match self {
			Turn::Counterclockwise => Heading::South,
			Turn::Clockwise => Heading::West,
		}
	}
}

/// One tile or stretch of tiles of a conduit, in world units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Piece {
	/// A straight stretch between `from` and `to`: whole tiles, plus a small overlap at an end that meets a corner.
	Straight {
		from: [f32; 2],
		to: [f32; 2],
		heading: Heading,
	},
	/// The tile at `centre` where the run turns, drawn turned clockwise by `quarter_turns`.
	Corner {
		centre: [f32; 2],
		turn: Turn,
		quarter_turns: u8,
	},
}

/// The centre of a tile in world units.
pub fn centre(tile: Tile) -> [f32; 2] {
	[(tile.x as f32 + 0.5) * TILE, (tile.y as f32 + 0.5) * TILE]
}

/// The polyline a run through `tiles` draws: their centres, plus the port tile behind an end that
/// the path does not hold. A port tile already in the path or the other end's is not repeated, and a
/// tile that does not touch the path's end is left out, so the polyline never folds back or jumps.
pub fn polyline(tiles: &[Tile], start: Option<Tile>, finish: Option<Tile>) -> Vec<[f32; 2]> {
	let (&first, &last) = match (tiles.first(), tiles.last()) {
		(Some(first), Some(last)) => (first, last),
		_ => return Vec::new(),
	};
	let behind = |tile: Tile, end: Tile| !tiles.contains(&tile) && tile.is_adjacent(end);
	let mut points = Vec::with_capacity(tiles.len() + 2);
	if let Some(tile) = start.filter(|&tile| behind(tile, first)) {
		points.push(centre(tile));
	}
	points.extend(tiles.iter().copied().map(centre));
	if let Some(tile) = finish.filter(|&tile| behind(tile, last) && Some(tile) != start) {
		points.push(centre(tile));
	}
	points
}

/// One directed side of a tile, oriented so the tile lies to the right of travel.
struct Edge {
	from: [f32; 2],
	to: [f32; 2],
}

/// The outlines of a tile set as closed world-point polylines, collinear sides merged: every side
/// whose far side leaves the set, so a selected run reads as one cohesive piece the way a facility's
/// footprint does. Tiles that touch only at a corner outline separately.
pub fn boundary(tiles: &[Tile]) -> Vec<Vec<[f32; 2]>> {
	let set: BTreeSet<Tile> = tiles.iter().copied().collect();
	let corner = |x: i32, y: i32| [x as f32 * TILE, y as f32 * TILE];
	let mut edges = Vec::new();
	for &tile in &set {
		let (x, y) = (tile.x, tile.y);
		let outside = |dx: i32, dy: i32| !set.contains(&Tile::new(x + dx, y + dy));
		let mut side = |from: [f32; 2], to: [f32; 2]| edges.push(Edge { from, to });
		if outside(0, -1) {
			side(corner(x, y), corner(x + 1, y));
		}
		if outside(1, 0) {
			side(corner(x + 1, y), corner(x + 1, y + 1));
		}
		if outside(0, 1) {
			side(corner(x + 1, y + 1), corner(x, y + 1));
		}
		if outside(-1, 0) {
			side(corner(x, y + 1), corner(x, y));
		}
	}

	let mut used = vec![false; edges.len()];
	let mut outlines = Vec::new();
	while let Some(first) = (0..edges.len()).find(|&i| !used[i]) {
		used[first] = true;
		let mut path = vec![edges[first].from, edges[first].to];
		loop {
			let end = path[path.len() - 1];
			if end == path[0] {
				break;
			}
			let Some(next) = (0..edges.len()).position(|i| !used[i] && edges[i].from == end) else {
				break;
			};
			used[next] = true;
			let to = edges[next].to;
			let before = path[path.len() - 2];
			let straight =
				(before[0] == end[0] && end[0] == to[0]) || (before[1] == end[1] && end[1] == to[1]);
			if straight {
				path.pop();
			}
			path.push(to);
		}
		outlines.push(path);
	}
	outlines
}

/// A stretch of one heading between two tile centres.
struct Leg {
	from: [f32; 2],
	to: [f32; 2],
	heading: Heading,
}

/// The pieces of the run through `points`, tile centres in order. Every tile is covered once: a
/// corner tile by its corner, every other tile by a straight stretch. `points` is a simple polyline
/// (`Run::points` adds a port tile only once and only when the path does not hold it), so a run never
/// turns back on itself and two legs are never opposite headings.
pub fn pieces(points: &[[f32; 2]]) -> Vec<Piece> {
	let Some((&only, rest)) = points.split_first() else {
		return Vec::new();
	};
	// A lone tile has no direction of its own; it still gets drawn, east like the sprites' base
	// rotation, so a pasted single tile is not invisible.
	if rest.is_empty() {
		return vec![Piece::Straight {
			from: [only[0] - TILE / 2.0, only[1]],
			to: [only[0] + TILE / 2.0, only[1]],
			heading: Heading::East,
		}];
	}
	let legs = legs(points);
	let mut pieces = Vec::new();
	for (i, leg) in legs.iter().enumerate() {
		let unit = leg.heading.unit();
		let at = |centre: [f32; 2], tiles: f32| {
			[
				centre[0] + unit[0] * tiles * TILE,
				centre[1] + unit[1] * tiles * TILE,
			]
		};
		let next = legs.get(i + 1);
		let from = at(leg.from, if i == 0 { -0.5 } else { 0.5 });
		let to = at(leg.to, if next.is_none() { 0.5 } else { -0.5 });
		let length = (to[0] - from[0]) * unit[0] + (to[1] - from[1]) * unit[1];
		if length > 0.0 {
			let reach = |meets_corner: bool| if meets_corner { SEAM / TILE } else { 0.0 };
			pieces.push(Piece::Straight {
				from: at(from, -reach(i > 0)),
				to: at(to, reach(next.is_some())),
				heading: leg.heading,
			});
		}
		if let Some(next) = next {
			let turn = match (next.heading as i8 - leg.heading as i8).rem_euclid(4) {
				1 => Turn::Clockwise,
				3 => Turn::Counterclockwise,
				_ => continue,
			};
			let quarter_turns = (leg.heading.quarter_turns() + 4 - turn.drawn_heading().quarter_turns()) % 4;
			pieces.push(Piece::Corner {
				centre: leg.to,
				turn,
				quarter_turns,
			});
		}
	}
	pieces
}

/// The polyline as legs, consecutive segments of one heading joined.
fn legs(points: &[[f32; 2]]) -> Vec<Leg> {
	let mut legs: Vec<Leg> = Vec::new();
	for pair in points.windows(2) {
		if pair[0] == pair[1] {
			continue;
		}
		let heading = Heading::of(pair[0], pair[1]);
		match legs.last_mut() {
			Some(last) if last.heading == heading => last.to = pair[1],
			_ => legs.push(Leg {
				from: pair[0],
				to: pair[1],
				heading,
			}),
		}
	}
	legs
}

#[cfg(test)]
mod tests;
