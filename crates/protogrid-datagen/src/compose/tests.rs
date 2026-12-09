// SPDX-License-Identifier: MPL-2.0

use super::*;
use protogrid_core::catalog::{BuildingId, Category, PortDef, Size};

const FRAME_COLOR: Rgba<u8> = Rgba([10, 20, 200, 255]);
const RED: Rgba<u8> = Rgba([220, 10, 10, 255]);
const GREEN: Rgba<u8> = Rgba([10, 220, 10, 255]);
const BLUE: Rgba<u8> = Rgba([10, 10, 220, 255]);
const YELLOW: Rgba<u8> = Rgba([220, 220, 10, 255]);

fn solid(w: u32, h: u32, color: Rgba<u8>) -> RgbaImage {
	RgbaImage::from_pixel(w, h, color)
}

fn pieces(strips: &[(&str, Rgba<u8>)]) -> Pieces {
	let mut pieces = Pieces::new();
	pieces.insert(FRAME.to_owned(), solid(16, 16, FRAME_COLOR));
	pieces.insert(WAIST.to_owned(), solid(8, 8, Rgba([0, 0, 0, 0])));
	pieces.insert("pipe_port_in_1.png".to_owned(), solid(128, 92, YELLOW));
	for (name, color) in strips {
		pieces.insert((*name).to_owned(), solid(100, 20, *color));
	}
	pieces
}

fn building(w: u8, h: u8, ports: Vec<PortDef>) -> BuildingDef {
	BuildingDef {
		id: BuildingId("test".to_owned()),
		name: "Test".to_owned(),
		item: None,
		size: Size { w, h },
		ports,
		power_draw: 0,
		power_supply: 0,
		power_reach: 0,
		depot: None,
		extraction: None,
		environment: None,
		activation: None,
		passthrough: None,
		cache_slots: None,
		formation_slots: None,
		category: Category::Production,
		sim_only: false,
		outside_only: false,
		logistics: None,
		storage: None,
		rebuilding: None,
	}
}

fn port(side: Side, offset: u8, layer: Layer) -> PortDef {
	PortDef {
		side,
		offset,
		flow: Flow::Input,
		layer,
	}
}

#[test]
fn a_status_mark_becomes_a_centred_white_mask() {
	let mut icon = RgbaImage::from_pixel(10, 6, Rgba([0, 0, 0, 0]));
	for (x, y) in (5..9).flat_map(|x| (1..3).map(move |y| (x, y))) {
		icon.put_pixel(x, y, Rgba([200, 120, 10, 255]));
	}
	let mark = status_mark(&icon).expect("a drawn mark");
	assert_eq!(mark.dimensions(), (32, 32));
	assert_eq!(mark.get_pixel(0, 0), &Rgba([0, 0, 0, 0]));
	assert_eq!(mark.get_pixel(16, 16), &Rgba([255, 255, 255, 255]));
}

#[test]
fn a_blank_status_source_has_no_mark() {
	let icon = RgbaImage::from_pixel(8, 8, Rgba([255, 255, 255, 0]));
	assert!(status_mark(&icon).is_none());
}

#[test]
fn the_strip_follows_the_edge_length_and_the_port_tiles() {
	let exact = |tiles, slots: &[u8]| plan_strip(tiles, slots);
	assert_eq!(exact(3, &[0, 1, 2]), StripPlan::Exact("3"));
	assert_eq!(exact(3, &[0, 2]), StripPlan::Exact("3_2"));
	assert_eq!(exact(5, &[1, 3]), StripPlan::Exact("5_2"));
	assert_eq!(exact(6, &[1, 2, 3, 4]), StripPlan::Exact("6_4"));
	assert_eq!(
		exact(3, &[1]),
		StripPlan::Assembled(vec![
			cell(false, Place::First),
			cell(true, Place::Middle),
			cell(false, Place::Last)
		])
	);
}

#[test]
fn a_three_by_three_with_three_north_inputs_gets_the_three_slot_strip_over_its_edge() {
	let pieces = pieces(&[("port_in_3.png", RED)]);
	let ports = (0..3)
		.map(|offset| port(Side::North, offset, Layer::Belt))
		.collect();
	let image = compose(&building(3, 3, ports), &Body::Frame, &pieces).expect("composed");
	assert_eq!(image.dimensions(), (192, 192));
	assert_eq!(image.get_pixel(0, 0), &RED);
	assert_eq!(image.get_pixel(191, 38), &RED);
	assert_eq!(image.get_pixel(96, 39), &FRAME_COLOR);
	assert_eq!(image.get_pixel(96, 191), &FRAME_COLOR);
}

#[test]
fn an_edge_without_a_matching_strip_is_assembled_from_slot_and_filler_tiles() {
	let pieces = pieces(&[
		("port_in_6.png", RED),
		("port_in_6_4.png", BLUE),
		("port_in_5_3.png", GREEN),
	]);
	let image = compose(
		&building(9, 9, vec![port(Side::North, 1, Layer::Belt)]),
		&Body::Frame,
		&pieces,
	)
	.expect("composed");
	let top = |x| image.get_pixel(x, 0);
	assert_eq!(
		(top(32), top(96), top(160), top(544)),
		(&BLUE, &RED, &GREEN, &BLUE)
	);
}

#[test]
fn the_glyph_is_grey_and_centred_on_a_short_edge_square_and_a_hatched_piece_is_filled_inside_its_outline() {
	let pieces = pieces(&[]);
	let glyph = solid(10, 10, Rgba([255, 255, 255, 255]));
	let image = glyph_sprite(&building(3, 5, vec![]), &glyph);
	assert_eq!(image.dimensions(), (192, 192));
	assert_eq!(
		image.get_pixel(96, 96),
		&Rgba([GLYPH_GREY, GLYPH_GREY, GLYPH_GREY, 255])
	);
	assert_eq!(image.get_pixel(96, 30)[3], 0);

	let mut ring = RgbaImage::new(64, 64);
	for i in 4..60 {
		for (x, y) in [(i, 4), (i, 59), (4, i), (59, i)] {
			ring.put_pixel(x, y, RED);
		}
	}
	let image = compose(&building(1, 1, vec![]), &Body::Piece(&ring), &pieces).expect("composed");
	assert_eq!(image.get_pixel(32, 32), &BODY_GROUND);
	assert_eq!(image.get_pixel(1, 1)[3], 0);
	assert_eq!(image.get_pixel(4, 30), &RED);
}

#[test]
fn a_piece_without_inputs_gets_its_west_input_but_keeps_its_east_output() {
	let pieces = pieces(&[]);
	let ports = vec![
		port(Side::West, 1, Layer::Pipe),
		PortDef {
			flow: Flow::Output,
			..port(Side::East, 1, Layer::Pipe)
		},
	];
	let own = solid(8, 8, RED);
	let image = compose(&building(3, 3, ports), &Body::PieceWithoutInputs(&own), &pieces).expect("composed");
	assert_eq!(image.get_pixel(0, 73), &YELLOW);
	assert_eq!(image.get_pixel(191, 100), &RED);
}

#[test]
fn a_west_pipe_port_lies_on_its_tile_and_an_own_piece_draws_no_extra_ports() {
	let pieces = pieces(&[]);
	let ports = vec![port(Side::West, 1, Layer::Pipe)];
	let image = compose(&building(3, 3, ports.clone()), &Body::Frame, &pieces).expect("composed");
	assert_eq!(image.get_pixel(0, 73), &YELLOW);
	assert_eq!(image.get_pixel(24, 117), &YELLOW);
	assert_eq!(image.get_pixel(25, 100), &FRAME_COLOR);
	assert_eq!(image.get_pixel(0, 72), &FRAME_COLOR);
	let own = solid(8, 8, RED);
	let image = compose(&building(3, 3, ports), &Body::Piece(&own), &pieces).expect("composed");
	assert_eq!(image.get_pixel(0, 100), &RED);
}

#[test]
fn a_port_on_a_round_body_sits_on_the_ground_inset_as_far_as_its_housing() {
	let mut pieces = pieces(&[]);
	let mut hollow = RgbaImage::new(128, 92);
	for y in 21..92 {
		for x in [0, 127] {
			hollow.put_pixel(x, y, RED);
		}
	}
	for x in 0..128 {
		hollow.put_pixel(x, 91, RED);
	}
	pieces.insert("pipe_port_in_1.png".to_owned(), hollow);
	let mut own = RgbaImage::new(8, 8);
	for y in 2..6 {
		for x in 2..6 {
			own.put_pixel(x, y, RED);
		}
	}
	let ports = vec![port(Side::West, 1, Layer::Pipe)];
	let image = compose(&building(3, 3, ports), &Body::PieceWithoutInputs(&own), &pieces).expect("composed");
	assert_eq!(image.get_pixel(60, 95), &BODY_GROUND);
}
