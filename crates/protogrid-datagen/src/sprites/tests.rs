// SPDX-License-Identifier: MPL-2.0

use super::{small_name, small_tile, webp_name};
use image::{Rgba, RgbaImage};

#[test]
fn the_power_pole_glyph_has_a_nub_a_crossbar_a_post_and_a_foot() {
	let glyph = super::power_pole_glyph();
	let width = |y| {
		(0..glyph.width())
			.filter(|&x| glyph.get_pixel(x, y)[3] > 0)
			.count()
	};
	assert_eq!((width(30), width(50), width(120), width(210)), (16, 96, 32, 48));
}

#[test]
fn a_small_tile_is_a_quarter_size_copy() {
	let image = RgbaImage::from_pixel(128, 92, Rgba([10, 20, 30, 255]));
	let small = small_tile(&image);
	assert_eq!((small.width(), small.height()), (32, 23));
}

#[test]
fn a_game_name_becomes_a_webp_output_name() {
	assert_eq!(webp_name("icon_belt_grid.png"), "icon_belt_grid.webp");
}

#[test]
fn the_small_name_marks_the_same_tile_apart() {
	assert_eq!(small_name("icon_belt_grid.png"), "icon_belt_grid_small.webp");
	assert_eq!(
		small_name("icon_pipe_corner_2.png"),
		"icon_pipe_corner_2_small.webp"
	);
}

#[test]
fn a_transparent_edge_does_not_darken_the_colour_beside_it() {
	let mut image = RgbaImage::from_pixel(16, 8, Rgba([255, 0, 0, 255]));
	for x in 10..16 {
		for y in 0..8 {
			image.put_pixel(x, y, Rgba([0, 0, 0, 0]));
		}
	}
	let small = small_tile(&image);
	let edge = *small.get_pixel(2, 0);
	assert!(edge[0] > 200, "red stays red at the transparent edge: {edge:?}");
	assert!(
		edge[3] > 0 && edge[3] < 255,
		"the edge is partly covered: {edge:?}"
	);
}
