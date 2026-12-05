// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn zoom_keeps_the_point_under_the_cursor() {
	let cam = Camera {
		scale: 1.0,
		pan: [10.0, 20.0],
	};
	let zoomed = cam.zoomed_at(2.0, [110.0, 220.0]);
	assert_eq!(
		zoomed,
		Camera {
			scale: 2.0,
			pan: [-90.0, -180.0]
		}
	);
	assert_eq!(zoomed.to_world([110.0, 220.0]), cam.to_world([110.0, 220.0]));
}

#[test]
fn bounds_span_every_rect_and_framing_centres_them_with_the_margin() {
	assert_eq!(bounds([]), None);
	let hull = bounds([[160.0, 160.0, 32.0, 32.0], [448.0, 240.0, 32.0, 80.0]]).expect("two rects");
	assert_eq!(hull, [160.0, 160.0, 320.0, 160.0]);
	// 900 / 320 = 2.8125 wide, 400 / 160 = 2.5 tall: the height limits.
	let cam = Camera::framing(hull, [1000.0, 500.0], 50.0, 8.0);
	assert_eq!(
		cam,
		Camera {
			scale: 2.5,
			pan: [-300.0, -350.0]
		}
	);
	assert_eq!(Camera::framing(hull, [1000.0, 500.0], 50.0, 1.5).scale, 1.5);
}

#[test]
fn zoom_clamps_to_the_limits() {
	let cam = Camera {
		scale: 1.0,
		pan: [0.0; 2],
	};
	assert_eq!(cam.zoomed_at(100.0, [0.0; 2]).scale, Camera::MAX_SCALE);
	assert_eq!(cam.zoomed_at(0.001, [0.0; 2]).scale, Camera::MIN_SCALE);
}

#[test]
fn tiles_floor_towards_negative() {
	assert_eq!(tile_at([17.0, 33.0]), Tile::new(1, 2));
	assert_eq!(tile_at([-0.5, 0.0]), Tile::new(-1, 0));
}

#[test]
fn fitting_frames_a_small_sheet_at_the_origin() {
	assert_eq!(
		Camera::fitted_to([0.0, 0.0, 160.0, 160.0], [320.0, 320.0]),
		Camera {
			scale: 2.0,
			pan: [0.0, 0.0]
		}
	);
}

#[test]
fn fitting_frames_a_sheet_off_the_origin() {
	assert_eq!(
		Camera::fitted_to([160.0, 160.0, 160.0, 160.0], [320.0, 320.0]),
		Camera {
			scale: 2.0,
			pan: [-320.0, -320.0]
		}
	);
}
