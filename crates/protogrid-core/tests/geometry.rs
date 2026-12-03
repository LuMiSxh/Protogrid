// SPDX-License-Identifier: MPL-2.0
//! Tile adjacency at ordinary and extreme coordinates.

use protogrid_core::Tile;

#[test]
fn adjacency_needs_exactly_one_tile_step() {
	let tile = Tile::new(5, 5);
	assert!(tile.is_adjacent(Tile::new(6, 5)));
	assert!(!tile.is_adjacent(Tile::new(6, 6)));
	assert!(!tile.is_adjacent(tile));
	assert!(!Tile::new(i32::MIN, i32::MIN).is_adjacent(Tile::new(i32::MAX, i32::MAX)));
}
