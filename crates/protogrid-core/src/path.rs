// SPDX-License-Identifier: MPL-2.0
//! A validated tile path and the error an invalid one fails with.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::geometry::Tile;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
	#[error("a path needs at least one tile")]
	Empty,
	#[error("tile {index} is not orthogonally adjacent to the previous tile")]
	NotAdjacent { index: usize },
	#[error("path visits {0:?} twice")]
	Revisit(Tile),
}

/// Tiles of a belt or pipe in flow order: non-empty, each orthogonally adjacent to the last, no
/// tile twice. Deserializing re-checks this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<Tile>", into = "Vec<Tile>")]
pub struct TilePath(Vec<Tile>);

impl TilePath {
	pub fn new(tiles: Vec<Tile>) -> Result<Self, PathError> {
		if tiles.is_empty() {
			return Err(PathError::Empty);
		}
		if let Some(index) = tiles.windows(2).position(|pair| !pair[0].is_adjacent(pair[1])) {
			return Err(PathError::NotAdjacent { index: index + 1 });
		}
		let mut seen = HashSet::new();
		match tiles.iter().find(|tile| !seen.insert(**tile)) {
			Some(tile) => Err(PathError::Revisit(*tile)),
			None => Ok(Self(tiles)),
		}
	}

	pub fn tiles(&self) -> &[Tile] {
		&self.0
	}

	pub fn first(&self) -> Tile {
		self.0[0]
	}

	pub fn last(&self) -> Tile {
		self.0[self.0.len() - 1]
	}

	pub(crate) fn shifted(&self, dx: i32, dy: i32) -> Self {
		Self(self.0.iter().map(|tile| tile.shifted(dx, dy)).collect())
	}
}

impl TryFrom<Vec<Tile>> for TilePath {
	type Error = PathError;

	fn try_from(tiles: Vec<Tile>) -> Result<Self, PathError> {
		Self::new(tiles)
	}
}

impl From<TilePath> for Vec<Tile> {
	fn from(path: TilePath) -> Self {
		path.0
	}
}
