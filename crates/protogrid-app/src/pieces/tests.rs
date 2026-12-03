// SPDX-License-Identifier: MPL-2.0
use super::*;

fn centre(x: f32, y: f32) -> [f32; 2] {
	[(x + 0.5) * TILE, (y + 0.5) * TILE]
}

#[test]
fn a_run_with_a_bend_is_two_stretches_around_one_corner() {
	// Three tiles east along y = 1, then two south: the bend is the tile at x = 2.
	let run = [
		centre(0.0, 1.0),
		centre(1.0, 1.0),
		centre(2.0, 1.0),
		centre(2.0, 2.0),
		centre(2.0, 3.0),
	];
	assert_eq!(
		pieces(&run),
		[
			Piece::Straight {
				from: [0.0, 24.0],
				to: [32.5, 24.0],
				heading: Heading::East
			},
			Piece::Corner {
				centre: centre(2.0, 1.0),
				turn: Turn::Clockwise,
				quarter_turns: 2
			},
			Piece::Straight {
				from: [40.0, 31.5],
				to: [40.0, 64.0],
				heading: Heading::South
			},
		]
	);
}

#[test]
fn a_one_tile_run_is_one_straight_tile() {
	assert_eq!(
		pieces(&[centre(2.0, 1.0)]),
		[Piece::Straight {
			from: [32.0, 24.0],
			to: [48.0, 24.0],
			heading: Heading::East
		}]
	);
}

#[test]
fn a_ghost_polyline_reaches_into_both_port_tiles() {
	// A three-tile path between the port tiles at x = 6 and x = 10 on row y = 5.
	let path = [Tile::new(7, 5), Tile::new(8, 5), Tile::new(9, 5)];
	let points = polyline(&path, Some(Tile::new(6, 5)), Some(Tile::new(10, 5)));
	assert_eq!(
		points,
		[
			[104.0, 88.0],
			[120.0, 88.0],
			[136.0, 88.0],
			[152.0, 88.0],
			[168.0, 88.0],
		]
	);
	assert_eq!(
		pieces(&points),
		[Piece::Straight {
			from: [96.0, 88.0],
			to: [176.0, 88.0],
			heading: Heading::East,
		}]
	);
}

#[test]
fn a_left_bend_takes_the_other_corner() {
	// East, then north: the tile drawn for south-then-east, turned three quarters.
	let run = [centre(0.0, 1.0), centre(1.0, 1.0), centre(1.0, 0.0)];
	let kinds: Vec<(Turn, u8)> = pieces(&run)
		.into_iter()
		.filter_map(|piece| match piece {
			Piece::Corner {
				turn, quarter_turns, ..
			} => Some((turn, quarter_turns)),
			Piece::Straight { .. } => None,
		})
		.collect();
	assert_eq!(kinds, [(Turn::Counterclockwise, 3)]);
}

#[test]
fn a_lone_tile_outlines_itself() {
	assert_eq!(
		boundary(&[Tile::new(0, 0)]),
		[vec![
			[0.0, 0.0],
			[16.0, 0.0],
			[16.0, 16.0],
			[0.0, 16.0],
			[0.0, 0.0],
		]]
	);
}

#[test]
fn a_straight_run_outlines_one_stretch() {
	assert_eq!(
		boundary(&[Tile::new(0, 0), Tile::new(1, 0), Tile::new(2, 0)]),
		[vec![
			[0.0, 0.0],
			[48.0, 0.0],
			[48.0, 16.0],
			[0.0, 16.0],
			[0.0, 0.0],
		]]
	);
}

#[test]
fn an_l_owns_its_inner_corner() {
	assert_eq!(
		boundary(&[Tile::new(0, 0), Tile::new(1, 0), Tile::new(1, 1)]),
		[vec![
			[0.0, 0.0],
			[32.0, 0.0],
			[32.0, 32.0],
			[16.0, 32.0],
			[16.0, 16.0],
			[0.0, 16.0],
			[0.0, 0.0],
		]]
	);
}

#[test]
fn tiles_that_touch_at_a_corner_outline_separately() {
	assert_eq!(
		boundary(&[Tile::new(0, 0), Tile::new(1, 1)]),
		[
			vec![[0.0, 0.0], [16.0, 0.0], [16.0, 16.0], [0.0, 16.0], [0.0, 0.0],],
			vec![
				[16.0, 16.0],
				[32.0, 16.0],
				[32.0, 32.0],
				[16.0, 32.0],
				[16.0, 16.0],
			],
		]
	);
}
