// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn a_straight_belt_is_a_bright_body_inside_a_translucent_ring() {
	let tile = straight(BELT);
	assert_eq!(tile.dimensions(), (128, 128));
	assert_eq!(tile.get_pixel(16, 64), &Rgba([246, 232, 94, 255]));
	assert_eq!(tile.get_pixel(64, 25), &Rgba([251, 240, 140, 89]));
	assert_eq!(tile.get_pixel(64, 4), &Rgba([0, 0, 0, 0]));
}

#[test]
fn a_straight_pipe_is_a_steel_body_inside_a_pale_ring() {
	let tile = straight(PIPE);
	assert_eq!(tile.get_pixel(16, 64), &Rgba([59, 66, 70, 255]));
	assert_eq!(tile.get_pixel(64, 38), &Rgba([174, 191, 196, 77]));
	assert_eq!(tile.get_pixel(64, 28), &Rgba([0, 0, 0, 0]));
}

#[test]
fn a_corner_body_meets_the_straight_body_at_the_edge_midpoint() {
	let tile = corner(BELT, 0);
	assert_eq!(tile.dimensions(), (128, 128));
	assert_eq!(tile.get_pixel(64, 0), &Rgba([246, 232, 94, 255]));
	assert_eq!(tile.get_pixel(40, 0), &Rgba([246, 232, 94, 255]));
	assert_eq!(tile.get_pixel(24, 0), &Rgba([251, 240, 140, 89]));
	assert_eq!(tile.get_pixel(4, 0), &Rgba([0, 0, 0, 0]));
}

#[test]
fn the_two_corners_share_their_body_and_differ_in_the_arrow() {
	let clockwise = corner(BELT, 0);
	let counterclockwise = corner(BELT, 1);
	let differing = clockwise
		.pixels()
		.zip(counterclockwise.pixels())
		.filter(|(a, b)| a != b)
		.count();
	assert!(differing > 50, "the arrows point opposite ways");
	assert_eq!(clockwise.get_pixel(16, 64), counterclockwise.get_pixel(16, 64));
}

#[test]
fn all_six_conduit_tiles_are_generated() {
	for (name, (x, y), expected) in [
		("icon_belt_grid.png", (16, 64), Rgba([246, 232, 94, 255])),
		("icon_belt_corner_1.png", (64, 0), Rgba([246, 232, 94, 255])),
		("icon_belt_corner_2.png", (64, 0), Rgba([246, 232, 94, 255])),
		("icon_pipe_grid.png", (16, 64), Rgba([59, 66, 70, 255])),
		("icon_pipe_corner_1.png", (64, 0), Rgba([59, 66, 70, 255])),
		("icon_pipe_corner_2.png", (64, 0), Rgba([59, 66, 70, 255])),
	] {
		let tile = named(name).expect(name);
		assert_eq!(tile.dimensions(), (128, 128), "{name}");
		assert_eq!(tile.get_pixel(x, y), &expected, "{name}");
	}
	assert!(named("icon_other.png").is_none());
}
