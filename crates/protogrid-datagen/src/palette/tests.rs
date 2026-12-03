// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn a_port_chevron_keeps_only_the_chevron_and_gives_it_a_rim() {
	let mut image = RgbaImage::from_pixel(40, 20, Rgba([33, 33, 33, 31]));
	// A chevron drawn at the game's half coverage, away from the border.
	for (x, y) in (12..28).flat_map(|x| (7..12).map(move |y| (x, y))) {
		image.put_pixel(x, y, Rgba([33, 33, 33, 128]));
	}
	// A second half-covered mark touching the left edge, which is not the chevron.
	for y in 0..20 {
		image.put_pixel(0, y, Rgba([33, 33, 33, 128]));
	}
	let fill = [214, 165, 77];
	let rim = [12, 16, 20];
	let out = port_chevron(&image, fill, rim, 64).expect("a chevron");
	assert_eq!(out.dimensions(), (64, 64));
	assert_eq!(out.get_pixel(0, 0), &Rgba([0, 0, 0, 0]));
	assert!(
		out.pixels()
			.any(|pixel| pixel.0 == [fill[0], fill[1], fill[2], 255]),
		"the chevron is filled"
	);
	assert!(
		out.pixels().any(|pixel| pixel.0 == [rim[0], rim[1], rim[2], 255]),
		"the chevron has a dark rim"
	);
}

#[test]
fn an_image_without_a_chevron_has_no_mark() {
	let image = RgbaImage::from_pixel(8, 8, Rgba([33, 33, 33, 255]));
	assert!(port_chevron(&image, [255, 255, 255], [0, 0, 0], 64).is_none());
}

#[test]
fn greys_swap_ends_and_colours_stay() {
	let cases = [
		(Rgba([255, 255, 255, 255]), Rgba([24, 24, 24, 255])),
		(Rgba([40, 40, 40, 255]), Rgba([208, 208, 208, 255])),
		(Rgba([0, 0, 0, 255]), Rgba([208, 208, 208, 255])),
		(Rgba([216, 216, 216, 128]), Rgba([57, 57, 57, 128])),
		(Rgba([240, 220, 0, 255]), Rgba([240, 220, 0, 255])),
	];
	for (game, ours) in cases {
		assert_eq!(dark(game), ours, "{game:?}");
	}
}
