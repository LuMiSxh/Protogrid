// SPDX-License-Identifier: MPL-2.0

use super::*;
use image::Rgba;

fn icon(pixels: &[[u8; 4]]) -> RgbaImage {
	RgbaImage::from_fn(pixels.len() as u32, 1, |x, _| Rgba(pixels[x as usize]))
}

#[test]
fn an_opaque_icon_keeps_its_hue_and_is_lifted_for_the_canvas() {
	let colour = from_icon(&icon(&[[200, 40, 40, 255]])).expect("opaque red");
	assert_eq!(colour, "#ff7e73");
}

#[test]
fn transparent_pixels_do_not_tint_the_material() {
	let red = icon(&[[200, 40, 40, 255]]);
	let mixed = icon(&[[200, 40, 40, 255], [0, 255, 0, 0], [255, 255, 255, 127]]);
	assert_eq!(from_icon(&mixed), from_icon(&red));
}

#[test]
fn a_neutral_icon_stays_neutral() {
	let colour = from_icon(&icon(&[[120, 120, 120, 255]])).expect("opaque grey");
	assert_eq!(colour, "#ababab");
}

#[test]
fn an_empty_icon_has_no_colour() {
	assert_eq!(from_icon(&icon(&[[255, 0, 0, 0], [0, 0, 0, 127]])), None);
}
