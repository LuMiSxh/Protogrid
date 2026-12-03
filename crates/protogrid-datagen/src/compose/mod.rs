// SPDX-License-Identifier: MPL-2.0
//! Composes the canvas image of one building variant from the game's blueprint pieces, the way the
//! game's own blueprint view draws it. The icon is drawn upright by the app. Pure: pieces in, image out.
//!
//! A building with its own `bg_machine_*` or `bg_logistic_log_*` piece is that piece, scaled to the
//! footprint: the piece already draws the ports of the building (the fluid tank's lacks its input, which is added). Every other building is the default
//! frame (an outline, filled with the body grey) with the two brackets of `deco_waist` on its sides
//! and one strip per edge that has belt ports. Pipe ports are one half-circle piece per port, on the
//! border and centred on the port's tile. The glyph is a separate image the app draws upright.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use image::imageops::{self, FilterType};
use image::{Pixel, Rgba, RgbaImage};
use protogrid_core::catalog::{BuildingDef, Flow, Layer, PortDef, Side};

/// Pixels per tile edge of every composed image.
pub const TILE_PX: u32 = 64;
/// The body grey inside the default frame, as measured in the game's blueprint view; the frame
/// sprite is an outline only.
const FRAME_FILL: Rgba<u8> = Rgba([216, 213, 212, 255]);
/// The white a hatched body piece is drawn on.
const BODY_GROUND: Rgba<u8> = Rgba([240, 240, 240, 255]);
/// Alpha up to which a pixel counts as empty when finding what lies outside a piece.
const EMPTY: u8 = 24;
/// Grey of the glyph, its edge in tiles per tile of the smaller footprint side, and its size limits in
/// tiles: measured on the game's blueprint view (a 3x3 machine carries a glyph about one tile wide).
const GLYPH_GREY: u8 = 150;
const GLYPH_PER_TILE: f32 = 0.45;
const GLYPH_MIN: f32 = 0.8;
const GLYPH_MAX: f32 = 2.5;
/// Edge in pixels of the swap mark and the grey of its arrows.
const MARK_PX: u32 = 48;
const MARK_INK: u8 = 70;
/// Edge in pixels of a status mark written for the app, and the white it is flattened to so the app
/// can tint it.
const STATUS_PX: u32 = 32;
/// Source pixels of the default frame's border kept unscaled when it is stretched.
const FRAME_EDGE: u32 = 4;

const FRAME: &str = "bg_machine_default.png";
const WAIST: &str = "deco_waist.png";

/// The blueprint pieces by file name.
pub type Pieces = BTreeMap<String, RgbaImage>;

/// What a building is drawn on.
pub enum Body<'a> {
	/// The building's own piece, scaled to the footprint; it draws its ports itself.
	Piece(&'a RgbaImage),
	/// Like `Piece`, but the piece draws only the output ports: the input ports are added.
	PieceWithoutInputs(&'a RgbaImage),
	/// The default frame with the belt port strips and the pipe port pieces.
	Frame,
}

/// What the ports of a body are drawn over: the frame's fill, or the ground of a round body, which is
/// see-through outside its outline. The ports of a round body sit `inset` px in from the edge, where its
/// output housing ends.
#[derive(Clone, Copy)]
enum Backdrop {
	Frame,
	Ground { inset: u32 },
}

/// A belt port strip the game ships: its edge length in tiles and the tiles that hold a slot (bit
/// `i` is tile `i`); the other tiles are fillers. The file is `port_<in|out>_<suffix>.png`.
struct Strip {
	suffix: &'static str,
	tiles: u8,
	slots: u16,
}

/// Source pixels of a tile in the pipe port pieces, the transparent rows above the half circle's cap,
/// and the share of a tile that a port's half circle spans in the game's blueprint view (measured on a
/// refining unit: about 0.7 tile wide, with its cap on the facility's border).
const PIPE_TILE_SRC: u32 = 128;
const PIPE_MARGIN_SRC: u32 = 21;
const PIPE_SPAN: f32 = 0.7;

const STRIPS: [Strip; 10] = [
	Strip {
		suffix: "1",
		tiles: 1,
		slots: 0b1,
	},
	Strip {
		suffix: "2",
		tiles: 2,
		slots: 0b11,
	},
	Strip {
		suffix: "3",
		tiles: 3,
		slots: 0b111,
	},
	Strip {
		suffix: "3_2",
		tiles: 3,
		slots: 0b101,
	},
	Strip {
		suffix: "4",
		tiles: 4,
		slots: 0b1111,
	},
	Strip {
		suffix: "5",
		tiles: 5,
		slots: 0b11111,
	},
	Strip {
		suffix: "5_2",
		tiles: 5,
		slots: 0b01010,
	},
	Strip {
		suffix: "5_3",
		tiles: 5,
		slots: 0b10101,
	},
	Strip {
		suffix: "6",
		tiles: 6,
		slots: 0b111111,
	},
	Strip {
		suffix: "6_4",
		tiles: 6,
		slots: 0b011110,
	},
];

/// Where a tile of an assembled strip sits on its edge: the end tiles carry the strip's ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
	First,
	Middle,
	Last,
}

/// One tile of an assembled strip, cut from a shipped strip that has the same kind of tile there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
	/// File name of the shipped strip this tile is cut from.
	suffix: &'static str,
	/// Tile of that strip, counted from its start.
	tile: u8,
}

/// How the strip of one edge is drawn.
#[derive(Debug, PartialEq, Eq)]
enum StripPlan {
	/// A strip the game ships, scaled to the edge.
	Exact(&'static str),
	/// No shipped strip has this layout: one cell per tile, side by side.
	Assembled(Vec<Cell>),
}

/// The strip for an edge of `tiles` tiles whose ports are on the tiles `slots`.
fn plan_strip(tiles: u8, slots: &[u8]) -> StripPlan {
	let mask = slot_mask(slots);
	if let Some(strip) = STRIPS.iter().find(|s| s.tiles == tiles && s.slots == mask) {
		return StripPlan::Exact(strip.suffix);
	}
	StripPlan::Assembled(
		(0..tiles)
			.map(|tile| {
				let place = match tile {
					0 => Place::First,
					last if last + 1 == tiles => Place::Last,
					_ => Place::Middle,
				};
				cell(mask >> tile & 1 == 1, place)
			})
			.collect(),
	)
}

/// A slot or a filler: the ends come from the strips that have the same end, the middle from a
/// strip whose neighbours are the same kind of tile too.
fn cell(slot: bool, place: Place) -> Cell {
	match (slot, place) {
		(true, Place::First) => Cell { suffix: "6", tile: 0 },
		(true, Place::Middle) => Cell { suffix: "6", tile: 2 },
		(true, Place::Last) => Cell { suffix: "6", tile: 5 },
		(false, Place::First) => Cell {
			suffix: "6_4",
			tile: 0,
		},
		(false, Place::Middle) => Cell {
			suffix: "5_3",
			tile: 1,
		},
		(false, Place::Last) => Cell {
			suffix: "6_4",
			tile: 5,
		},
	}
}

/// The footprint of `def` at `TILE_PX` per tile, without its glyph.
pub fn compose(def: &BuildingDef, body: &Body, pieces: &Pieces) -> Result<RgbaImage> {
	let (w, h) = (u32::from(def.size.w) * TILE_PX, u32::from(def.size.h) * TILE_PX);
	Ok(match body {
		Body::Piece(piece) => filled(&imageops::resize(*piece, w, h, FilterType::Lanczos3)),
		Body::PieceWithoutInputs(piece) => {
			let scaled = imageops::resize(*piece, w, h, FilterType::Lanczos3);
			let inset = housing_inset(&scaled);
			let mut canvas = filled(&scaled);
			put_ports(
				&mut canvas,
				def,
				pieces,
				&[Flow::Input],
				Backdrop::Ground { inset },
			)?;
			canvas
		}
		Body::Frame => framed(def, pieces, w, h)?,
	})
}

/// The default frame with the waist brackets, the belt port strips and the pipe port pieces.
fn framed(def: &BuildingDef, pieces: &Pieces, w: u32, h: u32) -> Result<RgbaImage> {
	let mut canvas = stretched_frame(get(pieces, FRAME)?, w, h);
	put_waist(&mut canvas, get(pieces, WAIST)?);
	put_ports(
		&mut canvas,
		def,
		pieces,
		&[Flow::Input, Flow::Output],
		Backdrop::Frame,
	)?;
	Ok(canvas)
}

/// Draws the belt strips and pipe port pieces of the ports of `def` that flow in one of `flows`, over
/// `backdrop`.
fn put_ports(
	canvas: &mut RgbaImage,
	def: &BuildingDef,
	pieces: &Pieces,
	flows: &[Flow],
	backdrop: Backdrop,
) -> Result<()> {
	for side in [Side::North, Side::East, Side::South, Side::West] {
		for &flow in flows {
			let tiles = edge_tiles(def, side);
			let belts = edge_ports(def, side, flow, Layer::Belt);
			if let Some(strip) = belt_strip(pieces, tiles, flow, &belts)? {
				place_on_edge(canvas, &oriented(&strip, side), side, 0);
			}
			let pipes = edge_ports(def, side, flow, Layer::Pipe);
			for (port, along) in pipe_ports(pieces, flow, &pipes)? {
				let port = match backdrop {
					Backdrop::Frame => port,
					Backdrop::Ground { inset } => moved_in(&over_ground(&port), inset),
				};
				place_on_edge(canvas, &oriented(&port, side), side, along);
			}
		}
	}
	Ok(())
}

/// The north-facing pipe port piece of each slot of an edge with where it starts along the edge: the
/// half circle at its span of a tile, cap on the border, centred on the slot's tile.
fn pipe_ports(pieces: &Pieces, flow: Flow, slots: &[u8]) -> Result<Vec<(RgbaImage, u32)>> {
	if slots.is_empty() {
		return Ok(Vec::new());
	}
	let source = get(pieces, &format!("pipe_port_{}_1.png", flow_name(flow)))?;
	let scale = TILE_PX as f32 * PIPE_SPAN / PIPE_TILE_SRC as f32;
	let drawn = imageops::crop_imm(
		source,
		0,
		PIPE_MARGIN_SRC,
		source.width(),
		source.height() - PIPE_MARGIN_SRC,
	);
	let port = imageops::resize(
		&drawn.to_image(),
		(source.width() as f32 * scale).round() as u32,
		((source.height() - PIPE_MARGIN_SRC) as f32 * scale).round() as u32,
		FilterType::Lanczos3,
	);
	let centred = (TILE_PX - port.width()) / 2;
	Ok(slots
		.iter()
		.map(|&slot| (port.clone(), u32::from(slot) * TILE_PX + centred))
		.collect())
}

/// Bit `i` set for each slot on tile `i`.
fn slot_mask(slots: &[u8]) -> u16 {
	slots.iter().fold(0u16, |mask, slot| mask | 1 << slot)
}

/// The piece over an opaque ground: the game draws the hatched bodies (the round pylons) on white,
/// and a hole in the piece's outline must stay see-through.
fn filled(piece: &RgbaImage) -> RgbaImage {
	let outside = outside_mask(piece);
	let mut out = piece.clone();
	for (pixel, outside) in out.pixels_mut().zip(&outside) {
		if !outside {
			let mut ground = BODY_GROUND;
			ground.blend(pixel);
			*pixel = ground;
		}
	}
	out
}

/// The north-facing port piece on an opaque ground: its half circle is open on the cap, the top row, so
/// each column is filled from the cap down to the piece's outer edge.
fn over_ground(port: &RgbaImage) -> RgbaImage {
	let mut out = port.clone();
	for x in 0..port.width() {
		let Some(bottom) = (0..port.height())
			.rev()
			.find(|&y| port.get_pixel(x, y)[3] > EMPTY)
		else {
			continue;
		};
		for y in 0..=bottom {
			let mut pixel = BODY_GROUND;
			pixel.blend(port.get_pixel(x, y));
			out.put_pixel(x, y, pixel);
		}
	}
	out
}

/// The distance from the east edge of a scaled round body to its outermost drawn pixel: its output
/// housing, which the input port mirrors on the west.
fn housing_inset(scaled: &RgbaImage) -> u32 {
	let (x, _, drawn, _) = opaque_bounds(scaled);
	scaled.width() - (x + drawn)
}

/// The north-facing port piece with `inset` transparent rows above it, so that its cap lies `inset` px
/// in from the edge it is placed on.
fn moved_in(port: &RgbaImage, inset: u32) -> RgbaImage {
	let mut out = RgbaImage::new(port.width(), port.height() + inset);
	imageops::replace(&mut out, port, 0, i64::from(inset));
	out
}

/// Which pixels are reachable from the image border over nearly transparent pixels, row-major.
fn outside_mask(image: &RgbaImage) -> Vec<bool> {
	let (w, h) = image.dimensions();
	let mut outside = vec![false; (w * h) as usize];
	let index = |x: u32, y: u32| (y * w + x) as usize;
	let border = (0..w)
		.flat_map(|x| [(x, 0), (x, h - 1)])
		.chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]));
	let mut open: Vec<(u32, u32)> = border.collect();
	while let Some((x, y)) = open.pop() {
		if outside[index(x, y)] || image.get_pixel(x, y)[3] > EMPTY {
			continue;
		}
		outside[index(x, y)] = true;
		let neighbours = [
			(x.wrapping_sub(1), y),
			(x + 1, y),
			(x, y.wrapping_sub(1)),
			(x, y + 1),
		];
		open.extend(neighbours.into_iter().filter(|&(nx, ny)| nx < w && ny < h));
	}
	outside
}

/// The building's glyph (a white silhouette) in grey, centred on a square of the footprint's short
/// edge, at a size that grows with the building: a pylon carries a small one, a large machine a big
/// one. The square keeps the image valid at every rotation of the facility.
pub fn glyph_sprite(def: &BuildingDef, glyph: &RgbaImage) -> RgbaImage {
	let short = f32::from(def.size.w.min(def.size.h));
	let tiles = (short * GLYPH_PER_TILE).clamp(GLYPH_MIN, GLYPH_MAX);
	let edge = (tiles * TILE_PX as f32).round() as u32;
	let (x, y, w, h) = opaque_bounds(glyph);
	let drawn = imageops::crop_imm(glyph, x, y, w, h).to_image();
	let mut glyph = imageops::resize(
		&drawn,
		(w * edge).div_ceil(w.max(h)),
		(h * edge).div_ceil(w.max(h)),
		FilterType::Lanczos3,
	);
	for pixel in glyph.pixels_mut() {
		pixel.0 = [GLYPH_GREY, GLYPH_GREY, GLYPH_GREY, pixel[3]];
	}
	let side = u32::from(def.size.w.min(def.size.h)) * TILE_PX;
	let mut canvas = RgbaImage::new(side, side);
	let at = |glyph: u32| i64::from((side - glyph.min(side)) / 2);
	imageops::overlay(&mut canvas, &glyph, at(glyph.width()), at(glyph.height()));
	canvas
}

/// A game status icon (a white or coloured silhouette) as a white mask on a transparent square
/// `side` pixels wide, cropped to its drawn pixels and centred. The app tints it per status.
/// `None` when the icon has nothing drawn.
pub fn status_mark(icon: &RgbaImage) -> Option<RgbaImage> {
	if !icon.pixels().any(|pixel| pixel[3] > OPAQUE) {
		return None;
	}
	let (x, y, w, h) = opaque_bounds(icon);
	let drawn = imageops::crop_imm(icon, x, y, w, h).to_image();
	let (fit_w, fit_h) = fit_within(w, h, STATUS_PX);
	let mut mark = imageops::resize(&drawn, fit_w, fit_h, FilterType::Lanczos3);
	for pixel in mark.pixels_mut() {
		pixel.0 = [255, 255, 255, pixel[3]];
	}
	let mut square = RgbaImage::new(STATUS_PX, STATUS_PX);
	let at = |side: u32| i64::from((STATUS_PX - side.min(STATUS_PX)) / 2);
	imageops::overlay(&mut square, &mark, at(fit_w), at(fit_h));
	Some(square)
}

/// The largest `w` by `h` box fitting in a `side` square, with the same aspect.
fn fit_within(w: u32, h: u32, side: u32) -> (u32, u32) {
	if w >= h {
		(side, (h * side).div_ceil(w).max(1))
	} else {
		((w * side).div_ceil(h).max(1), side)
	}
}

/// The mark the game puts on a machine's item badge: the swap icon (a white silhouette) as dark arrows
/// on a white rounded square, `MARK_PX` wide.
pub fn swap_mark(icon: &RgbaImage) -> RgbaImage {
	let (x, y, w, h) = opaque_bounds(icon);
	let arrows = imageops::crop_imm(icon, x, y, w, h).to_image();
	let inner = MARK_PX * 3 / 4;
	let mut arrows = imageops::resize(&arrows, inner, (h * inner).div_ceil(w), FilterType::Lanczos3);
	for pixel in arrows.pixels_mut() {
		pixel.0 = [MARK_INK, MARK_INK, MARK_INK, pixel[3]];
	}
	let radius = MARK_PX as f32 / 4.0;
	let mut mark = RgbaImage::from_fn(MARK_PX, MARK_PX, |px, py| {
		let corner = |p: u32| (p as f32 + 0.5).clamp(radius, MARK_PX as f32 - radius);
		let inside = (px as f32 + 0.5 - corner(px)).hypot(py as f32 + 0.5 - corner(py)) <= radius;
		Rgba([255, 255, 255, if inside { 255 } else { 0 }])
	});
	let at = |side: u32| i64::from((MARK_PX - side.min(MARK_PX)) / 2);
	imageops::overlay(&mut mark, &arrows, at(arrows.width()), at(arrows.height()));
	mark
}

fn get<'a>(pieces: &'a Pieces, name: &str) -> Result<&'a RgbaImage> {
	pieces
		.get(name)
		.with_context(|| format!("blueprint piece {name} is missing"))
}

fn flow_name(flow: Flow) -> &'static str {
	match flow {
		Flow::Input => "in",
		Flow::Output => "out",
	}
}

fn edge_tiles(def: &BuildingDef, side: Side) -> u8 {
	match side {
		Side::North | Side::South => def.size.w,
		Side::East | Side::West => def.size.h,
	}
}

/// The tiles along the edge `side` that hold a port of `layer` and `flow`, ascending.
fn edge_ports(def: &BuildingDef, side: Side, flow: Flow, layer: Layer) -> Vec<u8> {
	let mut slots: Vec<u8> = def
		.ports
		.iter()
		.filter(|port: &&PortDef| port.layer == layer && port.side == side && port.flow == flow)
		.map(|port| port.offset)
		.collect();
	slots.sort_unstable();
	slots
}

/// The north-facing strip of an edge, `tiles` * `TILE_PX` wide; `None` without belt ports.
fn belt_strip(pieces: &Pieces, tiles: u8, flow: Flow, slots: &[u8]) -> Result<Option<RgbaImage>> {
	if slots.is_empty() {
		return Ok(None);
	}
	let name = |suffix: &str| format!("port_{}_{suffix}.png", flow_name(flow));
	let strip = match plan_strip(tiles, slots) {
		StripPlan::Exact(suffix) => scaled_to_width(get(pieces, &name(suffix))?, u32::from(tiles)),
		StripPlan::Assembled(cells) => {
			let mut tiles = Vec::new();
			for cell in cells {
				let strip = get(pieces, &name(cell.suffix))?;
				let count = STRIPS
					.iter()
					.find(|s| s.suffix == cell.suffix)
					.map_or(1, |s| s.tiles);
				let strip = scaled_to_width(strip, u32::from(count));
				tiles.push(
					imageops::crop_imm(&strip, u32::from(cell.tile) * TILE_PX, 0, TILE_PX, strip.height())
						.to_image(),
				);
			}
			side_by_side(&tiles)
		}
	};
	Ok(Some(strip))
}

/// The drawn part of the strip, without the transparent margin, scaled by one factor to `tiles` tile
/// widths: its bar then lies on the edge and spans it.
fn scaled_to_width(strip: &RgbaImage, tiles: u32) -> RgbaImage {
	let (x, y, w, h) = opaque_bounds(strip);
	let strip = &imageops::crop_imm(strip, x, y, w, h).to_image();
	let width = tiles * TILE_PX;
	let height = (strip.height() * width).div_ceil(strip.width());
	imageops::resize(strip, width, height, FilterType::Lanczos3)
}

/// The images in a row, tops aligned.
fn side_by_side(images: &[RgbaImage]) -> RgbaImage {
	let height = images.iter().map(RgbaImage::height).max().unwrap_or(0);
	let mut row = RgbaImage::new(images.iter().map(RgbaImage::width).sum(), height);
	let mut x = 0;
	for image in images {
		imageops::replace(&mut row, image, i64::from(x), 0);
		x += image.width();
	}
	row
}

/// The north-facing piece turned so its outer edge lies on `side`.
fn oriented(piece: &RgbaImage, side: Side) -> RgbaImage {
	match side {
		Side::North => piece.clone(),
		Side::East => imageops::rotate90(piece),
		Side::South => imageops::rotate180(piece),
		Side::West => imageops::rotate270(piece),
	}
}

/// Lays `piece` flush on the outer edge `side` of the canvas, `along` pixels from the edge's start.
fn place_on_edge(canvas: &mut RgbaImage, piece: &RgbaImage, side: Side, along: u32) {
	let (x, y) = match side {
		Side::North => (along, 0),
		Side::South => (along, canvas.height() - piece.height()),
		Side::West => (0, along),
		Side::East => (canvas.width() - piece.width(), along),
	};
	imageops::overlay(canvas, piece, i64::from(x), i64::from(y));
}

/// The two brackets of the waist piece, one on each side at mid height; the piece is one tile tall.
fn put_waist(canvas: &mut RgbaImage, waist: &RgbaImage) {
	let waist = imageops::resize(
		waist,
		(waist.width() * TILE_PX).div_ceil(waist.height()),
		TILE_PX,
		FilterType::Lanczos3,
	);
	let half = waist.width() / 2;
	let y = i64::from((canvas.height() - waist.height()) / 2);
	let left = imageops::crop_imm(&waist, 0, 0, half, waist.height()).to_image();
	let right = imageops::crop_imm(&waist, half, 0, waist.width() - half, waist.height()).to_image();
	imageops::overlay(canvas, &left, 0, y);
	imageops::overlay(canvas, &right, i64::from(canvas.width() - right.width()), y);
}

/// The square of `frame` that is drawn, stretched to `w` x `h`: the four corners and the border
/// stay as drawn. The sprite has a transparent margin of uneven width around it.
fn stretched_frame(frame: &RgbaImage, w: u32, h: u32) -> RgbaImage {
	let (x, y, fw, fh) = opaque_bounds(frame);
	let frame = &imageops::crop_imm(frame, x, y, fw, fh).to_image();
	let mut out = RgbaImage::from_pixel(w, h, FRAME_FILL);
	for (sy, sh, dy, dh) in spans(frame.height(), h) {
		for (sx, sw, dx, dw) in spans(frame.width(), w) {
			let cell = imageops::crop_imm(frame, sx, sy, sw, sh).to_image();
			let cell = imageops::resize(&cell, dw, dh, FilterType::Nearest);
			imageops::overlay(&mut out, &cell, i64::from(dx), i64::from(dy));
		}
	}
	out
}

/// Alpha above which a pixel counts as drawn; the sprite has a few stray faint pixels far outside.
const OPAQUE: u8 = 127;

/// Left, top, width and height of the pixels that are drawn.
fn opaque_bounds(image: &RgbaImage) -> (u32, u32, u32, u32) {
	let drawn = || image.enumerate_pixels().filter(|(_, _, pixel)| pixel[3] > OPAQUE);
	let (min_x, max_x) = drawn().fold((u32::MAX, 0), |(lo, hi), (x, ..)| (lo.min(x), hi.max(x)));
	let (min_y, max_y) = drawn().fold((u32::MAX, 0), |(lo, hi), (_, y, _)| (lo.min(y), hi.max(y)));
	(min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
}

/// Start and length in the source and in the target of the two edges and the middle.
fn spans(source: u32, target: u32) -> [(u32, u32, u32, u32); 3] {
	let edge = FRAME_EDGE;
	[
		(0, edge, 0, edge),
		(edge, source - 2 * edge, edge, target - 2 * edge),
		(source - edge, edge, target - edge, edge),
	]
}

#[cfg(test)]
mod tests;
