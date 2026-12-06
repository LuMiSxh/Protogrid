// SPDX-License-Identifier: MPL-2.0

use protogrid_core::Rotation;
use protogrid_core::catalog::{Catalog, ItemId};

use super::arrays::{ARRAY_FLASH, ARRAY_FLASH_TICKS, pulse_alpha};
use super::facilities::body_rect;
use super::simulate::item_color;

fn item_catalog(color: Option<&str>) -> Catalog {
	let color = color.map_or_else(String::new, |color| format!(r#","color":"{color}""#));
	Catalog::from_json(&format!(
		r#"{{"version":"test","buildings":{{}},"items":{{"item_x":{{"id":"item_x","name":"X","kind":"Solid"{color}}}}},"recipes":{{}}}}"#
	))
	.expect("catalog")
}

#[test]
fn a_dot_takes_the_items_catalogue_colour() {
	let catalog = item_catalog(Some("#d6a54d"));
	let color = rune::color::hex("#d6a54d").expect("valid colour");
	assert_eq!(item_color(&catalog, &ItemId("item_x".into())), color);
}

#[test]
fn a_quarter_turn_lays_the_body_with_its_sides_swapped_about_the_centre() {
	let footprint = [32.0, 16.0, 96.0, 32.0];
	assert_eq!(body_rect(footprint, Rotation::Deg0), footprint);
	assert_eq!(body_rect(footprint, Rotation::Deg180), footprint);
	assert_eq!(body_rect(footprint, Rotation::Deg90), [64.0, -16.0, 32.0, 96.0]);
	assert_eq!(body_rect(footprint, Rotation::Deg270), [64.0, -16.0, 32.0, 96.0]);
}

#[test]
fn an_arrays_flash_peaks_at_its_pulse_and_eases_out_to_nothing() {
	assert_eq!(pulse_alpha(1000, 1000), ARRAY_FLASH);
	// The ease is quadratic: a quarter of the peak at half the window.
	assert_eq!(
		pulse_alpha(1000, 1000 + ARRAY_FLASH_TICKS / 2),
		ARRAY_FLASH * 0.25
	);
	assert_eq!(pulse_alpha(1000, 1000 + ARRAY_FLASH_TICKS), 0.0);
	// A pulse older than the window is long gone.
	assert_eq!(pulse_alpha(1000, 1000 + ARRAY_FLASH_TICKS + 1), 0.0);
}
