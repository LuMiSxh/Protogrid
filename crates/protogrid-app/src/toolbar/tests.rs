// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn the_card_is_centred_over_the_facility_and_kept_inside_both_pane_sides() {
	let pane = [1000.0, 800.0];
	let camera = Camera {
		scale: 2.0,
		pan: [30.0, 0.0],
	};
	// 50-unit facilities at the pane's left edge, in the middle and at its right edge.
	for (x, left) in [(0.0, -9.0), (200.0, 115.0), (435.0, 259.0)] {
		assert_eq!(
			card_left([x, 0.0, 50.0, 50.0], camera, pane),
			left,
			"facility at x {x}"
		);
	}
}
