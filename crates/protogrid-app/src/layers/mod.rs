// SPDX-License-Identifier: MPL-2.0
//! The sheet's layers as world-space elements. The grid, coverage, warnings and undergrounds are one
//! `canvas_with` element each, holding every item as an op of a single `Shape`; facilities, belts
//! and pipes are image elements, and the labels are text elements for the facilities in view.
//! Static layers depend only on the scene, so the app memoizes them by blueprint revision.

use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;

use crate::pieces::{Piece, boundary, pieces};
use crate::ui;
use protogrid_core::catalog::{Catalog, Flow, ItemId, Layer, Rarity, Side};
use protogrid_core::sim::TickState;
use protogrid_core::{CommentId, ConduitId, PortPlacement, Rect, Rotation, Tile};
use rune::tok::{motion, type_};
use rune::{
	Color, El, ImageFilter, LineCap, Shape, Spring, TextStyle, Transition, canvas, canvas_with, el, memo,
	oklch, text,
};

use crate::camera::{TILE, WORLD, WorldRect, rect_world, tile_rect};
use crate::editor::{Editor, PairPreview, PortArrow, Verdict};
use crate::flash::{Flash, Pulse};
use crate::input::Overlay;
use crate::scene::{Array, NOTE_PAD, Placed, Scene};
use crate::sim;
use crate::sprites::{Sprites, Tiles};

fn layer(el: El) -> El {
	el.absolute(0.0, 0.0).size(WORLD, WORLD)
}

/// How opaque the tone silhouette over an abnormal facility's sprite is.
const TINT: f32 = 0.45;
/// The largest side of an abnormal facility's status badge in world units, and its inset from the
/// corner. Small units shrink the badge to stay inside their footprint.
const GLYPH: f32 = 14.0;
const GLYPH_INSET: f32 = 2.0;
/// How opaque the flash on an agent's edit is.
const FLASH: f32 = 0.55;
/// Outline width of the power and warning marks, in world units.
const MARK: f32 = 2.0;
/// The item badge is one tile across, as measured on the game's blueprint view (a third of a 3x3
/// machine's edge). Its swap mark is 0.28 tile wide, centred 0.39 tile right of and 0.41 above the badge.
const BADGE: f32 = TILE;
const SWAP: f32 = TILE * 0.28;
const SWAP_AT: [f32; 2] = [TILE * 0.39, -TILE * 0.41];
/// How opaque the placement ghost's image is; its tint shows the verdict over it.
const GHOST_OPACITY: f32 = 0.65;
/// Dash length and period of an underground pair, in world units.
const DASH_ON: f32 = TILE / 3.0;
const DASH_PERIOD: f32 = TILE / 2.0;
/// The opacity of an array's zone art while its forge is stopped.
const ARRAY_STOPPED: f32 = 0.35;
/// The art sits a little inside its five tiles, so the zone is drawn slightly larger to fill them.
const ARRAY_GROWTH: f32 = 1.08;
/// The red-grey of the array badge's rim.
fn array_accent() -> Color {
	oklch(0.58, 0.04, 25.0)
}
/// The brighter red the zone art flashes while a pulse converts what is inside.
fn array_flash_color() -> Color {
	oklch(0.74, 0.05, 25.0)
}
/// The array badge's world size, straddling its zone's top border, and the font that keeps its kind
/// and tier, and the stopped note, inside it.
const ARRAY_BADGE: [f32; 2] = [TILE * 2.2, TILE * 0.5];
const ARRAY_BADGE_FONT: TextStyle = TextStyle::new(4.0, 600.0);
/// How many ticks a converting array's flash takes to fade, and the peak it starts from.
const ARRAY_FLASH_TICKS: u64 = 40;
const ARRAY_FLASH: f32 = 0.55;

/// The world rect the zone art is drawn in: the projected area grown a little so the art reaches
/// the edges of its tiles.
fn zone_rect([x, y, w, h]: WorldRect) -> WorldRect {
	let grow = (ARRAY_GROWTH - 1.0) / 2.0;
	let (dx, dy) = (w * grow, h * grow);
	[x - dx, y - dy, w + 2.0 * dx, h + 2.0 * dy]
}

/// At or below this zoom a 16 pt tile covers about 32 device pixels, so the prefiltered quarter-size
/// tiles draw sharper than the full art does when it is minified.
pub const SMALL_TILES_BELOW: f32 = 1.0;

/// Whether the canvas scale is small enough for the prefiltered conduit tiles.
pub fn small_tiles(scale: f32) -> bool {
	scale <= SMALL_TILES_BELOW
}

/// The canvas's static layers in paint order, each memoized by blueprint revision. A layer that
/// `shows` rejects is not built; `small` picks the prefiltered conduit tiles for the 1x view.
pub fn stack(
	scene: &Rc<Scene>,
	sprites: &Rc<Sprites>,
	revision: u64,
	small: bool,
	tick: Option<&TickState>,
	shows: impl Fn(Overlay) -> bool,
) -> Vec<El> {
	let (bounds, aic) = (scene.bounds(), scene.aic());
	let grid_key = (
		bounds.min.x,
		bounds.min.y,
		bounds.w,
		bounds.h,
		aic.min.x,
		aic.min.y,
		aic.w,
		aic.h,
	);
	let mut built = vec![memo("grid", grid_key, move || grid(bounds, aic))];
	if shows(Overlay::Underground) {
		let pairs = Rc::clone(scene);
		built.push(memo("undergrounds", revision, move || undergrounds(pairs)));
		let (units, images) = (Rc::clone(scene), Rc::clone(sprites));
		built.push(memo("underground_units", revision, move || {
			facilities(units, images, Overlay::Underground)
		}));
	}
	if shows(Overlay::Gas) {
		let gas_scene = Rc::clone(scene);
		built.push(memo("gas", revision, move || gas(gas_scene)));
		if let Some(state) = tick {
			built.push(gas_active(Rc::clone(scene), state.clone()));
		}
	}
	if shows(Overlay::Belts) {
		let (belts, belt_tiles) = (Rc::clone(scene), Rc::clone(sprites));
		built.push(memo("belts", (revision, small), move || {
			conduits(belts, belt_tiles, Layer::Belt, small)
		}));
		let (units, images) = (Rc::clone(scene), Rc::clone(sprites));
		built.push(memo("belt_units", revision, move || {
			facilities(units, images, Overlay::Belts)
		}));
	}
	if shows(Overlay::Pipes) {
		let (pipes, pipe_tiles) = (Rc::clone(scene), Rc::clone(sprites));
		built.push(memo("pipes", (revision, small), move || {
			conduits(pipes, pipe_tiles, Layer::Pipe, small)
		}));
		let (units, images) = (Rc::clone(scene), Rc::clone(sprites));
		built.push(memo("pipe_units", revision, move || {
			facilities(units, images, Overlay::Pipes)
		}));
	}
	// The arrays ride above the conduits so a belt crossing a zone never covers its badge.
	if shows(Overlay::Arrays) {
		let array_scene = Rc::clone(scene);
		let array_sprites = Rc::clone(sprites);
		built.push(memo("arrays", revision, move || {
			arrays(array_scene, array_sprites)
		}));
		if let Some(state) = tick {
			built.push(arrays_flash(Rc::clone(scene), Rc::clone(sprites), state.clone()));
		}
	}
	if shows(Overlay::Facilities) {
		let (footprints, images) = (Rc::clone(scene), Rc::clone(sprites));
		built.push(memo("facilities", revision, move || {
			facilities(footprints, images, Overlay::Facilities)
		}));
	}
	if shows(Overlay::Power) {
		let power_scene = Rc::clone(scene);
		built.push(memo("power", revision, move || power(power_scene)));
	}
	// Placement and validation errors stay visible whatever the layer toggles say.
	let invalid_scene = Rc::clone(scene);
	built.push(memo("invalid", revision, move || invalid(invalid_scene)));
	if shows(Overlay::Warnings) {
		let warned = Rc::clone(scene);
		built.push(memo("warnings", revision, move || warnings(warned)));
	}
	built
}

/// The square gas environments, faint under the routes.
fn gas(scene: Rc<Scene>) -> El {
	layer(canvas_with(move |_, _| {
		scene.gas_areas().fold(Shape::new(), |shape, (_, area)| {
			shape.rect(area, ui::gas_cover().alpha(0.10))
		})
	}))
}

/// The environments that are active in the running simulation, over their static areas.
fn gas_active(scene: Rc<Scene>, state: TickState) -> El {
	layer(canvas_with(move |_, _| {
		scene
			.gas_areas()
			.filter(|(id, _)| state.environments.contains_key(id))
			.fold(Shape::new(), |shape, (_, area)| {
				shape.rect(area, ui::gas_cover().alpha(0.22))
			})
	}))
}

/// The array areas projected by the forges of luminance: the game's redrawn zone art, and a badge
/// of the kind and tier straddling the top border; a stopped area is dimmed.
fn arrays(scene: Rc<Scene>, sprites: Rc<Sprites>) -> El {
	let zones = scene.arrays().iter().fold(layer(el()), |world, area| {
		let [x, y, w, h] = zone_rect(area.rect);
		world.child(
			el().absolute(x, y)
				.size(w, h)
				.pixels(sprites.zone(area.kind))
				.opacity(if area.stopped { ARRAY_STOPPED } else { 1.0 })
				.key(format!(
					"array-zone-{}-{}",
					area.rect[0] as i32, area.rect[1] as i32
				)),
		)
	});
	zones.children(scene.arrays().iter().map(array_badge))
}

/// The zone art brightened while a pulse converts what is inside, easing out over
/// [`ARRAY_FLASH_TICKS`]; rebuilt every frame from the running simulation.
fn arrays_flash(scene: Rc<Scene>, sprites: Rc<Sprites>, state: TickState) -> El {
	let flashes = scene.arrays().iter().filter_map(|area| {
		let min = crate::camera::tile_at([area.rect[0], area.rect[1]]);
		let at = state
			.pulses
			.iter()
			.find(|pulse| pulse.area == min)
			.map(|pulse| pulse.at)?;
		let alpha = pulse_alpha(at, state.tick);
		if alpha <= 0.0 {
			return None;
		}
		let [x, y, w, h] = zone_rect(area.rect);
		Some(
			el().absolute(x, y)
				.size(w, h)
				.pixels(sprites.zone(area.kind))
				.pixels_tint(array_flash_color().alpha(alpha))
				.key(format!("array-flash-{}-{}", min.x, min.y)),
		)
	});
	layer(el()).children(flashes)
}

/// How strongly an area that last converted at `at` still flashes at `now`: it starts at
/// [`ARRAY_FLASH`] and eases out quadratically, so the flash settles fast and trails off.
fn pulse_alpha(at: u64, now: u64) -> f32 {
	let age = now.saturating_sub(at);
	if age < ARRAY_FLASH_TICKS {
		let rest = 1.0 - age as f32 / ARRAY_FLASH_TICKS as f32;
		ARRAY_FLASH * rest * rest
	} else {
		0.0
	}
}

/// The near black of an array zone.
fn array_plate() -> Color {
	oklch(0.16, 0.01, 250.0)
}

/// The kind letter and tier as a badge straddling the top border of an array's zone, in white on a
/// dark plate.
fn array_badge(area: &Array) -> El {
	let [x, y, w, _] = zone_rect(area.rect);
	let [width, height] = ARRAY_BADGE;
	let text_color = if area.stopped {
		ui::colors().dim
	} else {
		ui::colors().text
	};
	el().absolute(x + (w - width) / 2.0, y - height / 2.0)
		.size(width, height)
		.radius(3.0)
		.fill(array_plate().alpha(0.85))
		.border(1.0, array_accent())
		.center()
		.opacity(if area.stopped { 0.6 } else { 1.0 })
		.child(
			text(area.badge())
				.key(format!(
					"array-badge-{}-{}",
					area.rect[0] as i32, area.rect[1] as i32
				))
				.font(ARRAY_BADGE_FONT)
				.color(text_color),
		)
}

/// The arrows just outside the ports of the selected facilities, the dragged ones where the drag
/// would put them and the placement ghost; none while the facilities layer is off.
pub fn port_arrows(editor: &Editor, sprites: &Sprites) -> Option<El> {
	let selected = editor
		.port_arrows()
		.into_iter()
		.enumerate()
		.map(|(index, (_, port, wired))| (format!("port-arrow-{index}"), port, wired));
	let ghost_wires = editor.ghost_connection_tiles();
	let ghosts = editor.ghost_ports().into_iter().enumerate().map(|(index, port)| {
		(
			format!("ghost-arrow-{index}"),
			port,
			ghost_wires.contains(&port.tile),
		)
	});
	Some(layer(selected.chain(ghosts).fold(
		el(),
		|layer, (key, port, wired)| {
			layer.child(
				port_arrow(port, wired, sprites)
					.key(key)
					.motion(Spring::NONE)
					.rotate_motion(Spring::NONE),
			)
		},
	)))
}

pub fn grid(bounds: Rect, aic: Rect) -> El {
	layer(canvas_with(move |_, _| {
		let (minor, major) = (oklch(0.34, 0.01, 250.0), oklch(0.42, 0.01, 250.0));
		let sheet = rect_world(bounds);
		let inside = rect_world(aic);
		let mut shape = Shape::new().rect(sheet, oklch(0.22, 0.01, 250.0));
		if aic != bounds {
			let margin = oklch(0.30, 0.03, 95.0).alpha(0.18);
			let [x, y, w, h] = sheet;
			let [ax, ay, aw, ah] = inside;
			for [sx, sy, sw, sh] in [
				[x, y, w, ay - y],
				[x, ay + ah, w, y + h - (ay + ah)],
				[x, ay, ax - x, ah],
				[ax + aw, ay, x + w - (ax + aw), ah],
			] {
				if sw > 0.0 && sh > 0.0 {
					shape = shape.rect([sx, sy, sw, sh], margin);
				}
			}
		}
		let (x0, y0) = (bounds.min.x, bounds.min.y);
		let (x1, y1) = (x0 + bounds.w, y0 + bounds.h);
		for tx in x0..=x1 {
			let at = tx as f32 * TILE;
			let (color, width) = if tx % 8 == 0 { (major, 1.0) } else { (minor, 0.5) };
			shape = shape.line(
				[at, y0 as f32 * TILE],
				[at, y1 as f32 * TILE],
				width,
				LineCap::Butt,
				color,
			);
		}
		for ty in y0..=y1 {
			let at = ty as f32 * TILE;
			let (color, width) = if ty % 8 == 0 { (major, 1.0) } else { (minor, 0.5) };
			shape = shape.line(
				[x0 as f32 * TILE, at],
				[x1 as f32 * TILE, at],
				width,
				LineCap::Butt,
				color,
			);
		}
		if aic != bounds {
			shape = ring(shape, inside, 2.0, oklch(0.88, 0.17, 95.0));
		}
		shape
	}))
}

/// Belts and pipes as image tiles: one tiled element per straight stretch, one element per corner.
fn conduits(scene: Rc<Scene>, sprites: Rc<Sprites>, wanted: Layer, small: bool) -> El {
	let tiles = if small {
		sprites.small_tiles(wanted)
	} else {
		sprites.tiles(wanted)
	};
	let pieces = scene
		.conduits()
		.iter()
		.filter(|run| run.layer == wanted)
		.flat_map(|run| pieces(&run.points));
	pieces.fold(layer(el()).instant_changes(), |world, piece| {
		world.child(piece_el(piece, tiles))
	})
}

fn piece_el(piece: Piece, tiles: &Tiles) -> El {
	match piece {
		Piece::Straight { from, to, heading } => {
			let length = (to[0] - from[0]).abs() + (to[1] - from[1]).abs();
			let lane = tiles.lane();
			let [cx, cy] = [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0];
			el().absolute(cx - length / 2.0, cy - lane / 2.0)
				.size(length, lane)
				.pixels_tile(tiles.straight(), [TILE, lane])
				.image_filter(ImageFilter::Linear)
				.rotate(quarter_turns(heading.quarter_turns()))
		}
		Piece::Corner {
			centre: [cx, cy],
			turn,
			quarter_turns: turns,
		} => el()
			.absolute(cx - TILE / 2.0, cy - TILE / 2.0)
			.size(TILE, TILE)
			.pixels(tiles.corner(turn))
			.image_filter(ImageFilter::Linear)
			.rotate(quarter_turns(turns)),
	}
}

fn quarter_turns(turns: u8) -> f32 {
	f32::from(turns) * FRAC_PI_2
}

/// The layer a facility is drawn and picked on: an underground inlet or outlet goes with the
/// undergrounds; a belt unit sits on the belts, under the pipes, and a pipe unit on the pipes; every
/// other facility goes with the facilities.
pub fn layer_of(placed: &Placed) -> Overlay {
	match placed.unit_layer {
		Some(Layer::Belt) => Overlay::Belts,
		Some(Layer::Pipe) => Overlay::Pipes,
		None if placed.is_underground() => Overlay::Underground,
		None => Overlay::Facilities,
	}
}

/// Building parts keep their place and turn instantly, and fade out when the building is removed.
fn building_el(el: El) -> El {
	el.motion(Spring::NONE).rotate_motion(Spring::NONE).transition(
		Transition::asymmetric(Transition::none(), Transition::opacity()).springs(motion::pair::SNAP),
	)
}

/// Each facility of `wanted` as its composed image turned to its rotation, with its glyph and item badge
/// upright on top. A facility with no image shows as a plain outlined rectangle.
fn facilities(scene: Rc<Scene>, sprites: Rc<Sprites>, wanted: Overlay) -> El {
	let (drawn, bare): (Vec<_>, Vec<_>) = scene
		.facilities()
		.iter()
		.filter(|placed| layer_of(placed) == wanted)
		.partition(|placed| sprites.building(&placed.building).is_some());
	let world = drawn.iter().fold(layer(el()), |world, placed| {
		let rect = rect_world(placed.rect);
		let body = facility_body(&sprites, &placed.building, rect, placed.rotation)
			.map(|body| body.key(format!("facility-{}-body", placed.id.0)))
			.map(building_el);
		let badge = placed
			.badge
			.as_deref()
			.and_then(|item| badge_el(&sprites, item, placed.badge_rarity, rect))
			.map(|badge| badge.key(format!("facility-{}-badge", placed.id.0)))
			.map(building_el);
		let glyph = glyph_el(&sprites, &placed.building, rect)
			.map(|glyph| glyph.key(format!("facility-{}-glyph", placed.id.0)))
			.map(building_el);
		let port_icons = placed.port_icons.iter().filter_map(|icon| {
			badge_el(&sprites, &icon.item, icon.rarity, tile_rect(icon.tile))
				.map(|badge| badge.key(format!("facility-{}-port-{}-icon", placed.id.0, icon.port)))
				.map(building_el)
		});
		body.into_iter()
			.chain(glyph)
			.chain(badge)
			.chain(port_icons)
			.fold(world, El::child)
	});
	let shape = bare.iter().fold(Shape::new(), |shape, placed| {
		let rect = rect_world(placed.rect);
		if placed.sim_only {
			return placeholder(shape, rect, ui::colors().accent);
		}
		ring(
			shape.rect(rect, oklch(0.45, 0.02, 250.0)),
			rect,
			MARK,
			oklch(0.75, 0.02, 250.0),
		)
	});
	let badges = bare.iter().filter(|placed| placed.sim_only).filter_map(|placed| {
		let item = placed.badge.as_deref()?;
		badge_el(&sprites, item, placed.badge_rarity, rect_world(placed.rect))
			.map(|badge| badge.key(format!("facility-{}-badge", placed.id.0)))
			.map(building_el)
	});
	world.child(layer(canvas(shape))).children(badges)
}

/// A building protogrid has and the game does not: an outlined tile with a plus in `color`.
fn placeholder(shape: Shape, rect: WorldRect, color: Color) -> Shape {
	let [x, y, w, h] = rect;
	let (cx, cy, arm) = (x + w / 2.0, y + h / 2.0, w.min(h) * 0.25);
	ring(shape, rect, MARK, color)
		.line([cx - arm, cy], [cx + arm, cy], MARK, LineCap::Butt, color)
		.line([cx, cy - arm], [cx, cy + arm], MARK, LineCap::Butt, color)
}

/// The body image of one facility on `rect`, turned about the centre; none when the building has no
/// image.
fn facility_body(sprites: &Sprites, building: &str, rect: WorldRect, rotation: Rotation) -> Option<El> {
	let pixels = sprites.building(building)?;
	let [x, y, w, h] = body_rect(rect, rotation);
	Some(
		el().absolute(x, y)
			.size(w, h)
			.pixels(pixels)
			.rotate(f32::from(u16::from(rotation)).to_radians()),
	)
}

/// The glyph of a building, upright at the centre of `rect`; none when the building has none.
fn glyph_el(sprites: &Sprites, building: &str, rect: WorldRect) -> Option<El> {
	let pixels = sprites.glyph(building)?;
	let side = rect[2].min(rect[3]);
	Some(
		el().absolute(rect[0] + (rect[2] - side) / 2.0, rect[1] + (rect[3] - side) / 2.0)
			.size(side, side)
			.pixels(pixels),
	)
}

/// The upright item badge at the centre of `rect`: the item's icon on a dark disc with a thin ring,
/// and on a machine (a control port is one tile) the swap mark the game shows beside it. None when
/// the game has no icon for the item.
fn badge_el(sprites: &Sprites, item: &str, rarity: Rarity, rect: WorldRect) -> Option<El> {
	let icon = sprites.item_icon(item)?;
	let diameter = BADGE;
	let inner = diameter * 0.7;
	let swap = (rect[2].min(rect[3]) > TILE).then(|| {
		el().absolute(
			(diameter - SWAP) / 2.0 + SWAP_AT[0],
			(diameter - SWAP) / 2.0 + SWAP_AT[1],
		)
		.size(SWAP, SWAP)
		.pixels(sprites.swap_mark())
	});
	Some(
		el().absolute(
			rect[0] + (rect[2] - diameter) / 2.0,
			rect[1] + (rect[3] - diameter) / 2.0,
		)
		.size(diameter, diameter)
		.fill(oklch(0.2, 0.01, 250.0))
		.corners([diameter / 2.0; 4])
		.border(1.0, ui::rarity_color(rarity))
		.child(
			el().absolute((diameter - inner) / 2.0, (diameter - inner) / 2.0)
				.size(inner, inner)
				.pixels(icon),
		)
		.children(swap),
	)
}

/// Where the body image is laid before it is turned about the footprint's centre: a quarter turn
/// swaps its width and height, so the turned image fills `rect`.
fn body_rect([x, y, w, h]: WorldRect, rotation: Rotation) -> WorldRect {
	let turned = matches!(rotation, Rotation::Deg90 | Rotation::Deg270);
	let (width, height) = if turned { (h, w) } else { (w, h) };
	[x + (w - width) / 2.0, y + (h - height) / 2.0, width, height]
}

/// The colour and world-unit width of a conduit layer.
fn conduit_style(layer: Layer) -> (Color, f32) {
	match layer {
		Layer::Belt => (layer_color(layer), TILE * 0.5625),
		Layer::Pipe => (layer_color(layer), 5.0),
	}
}

/// The canvas colour of a belt or pipe layer, which the status bar's medium chip shares.
pub(crate) fn layer_color(layer: Layer) -> Color {
	match layer {
		Layer::Belt => oklch(0.917, 0.157, 103.5),
		Layer::Pipe => oklch(0.65, 0.12, 235.0),
	}
}

/// One port's arrow on the tile outside it: the game's chevron in its layer's colour over a dark
/// rim, turned the way the item travels, so an input faces the facility and an output faces away.
fn port_arrow(port: PortPlacement, wired: bool, sprites: &Sprites) -> El {
	let arrow = PortArrow::of(port);
	let [x, y, w, h] = tile_rect(arrow.tile);
	let turns = match port.side {
		Side::North => 0,
		Side::East => 1,
		Side::South => 2,
		Side::West => 3,
	};
	let opacity = match port.flow {
		Flow::Input => 0.72,
		Flow::Output => 1.0,
	};
	let arrow = el()
		.absolute(x, y)
		.size(w, h)
		.pixels(sprites.port_mark(port.layer, port.flow))
		.opacity(opacity)
		.rotate(quarter_turns(turns));
	if wired {
		arrow.pixels_tint(accepted_tint(true))
	} else {
		arrow
	}
}

/// Pylon and relay coverage, faint, and a red outline on each consumer outside it.
fn power(scene: Rc<Scene>) -> El {
	layer(canvas_with(move |_, _| {
		let coverage = scene.coverage().fold(Shape::new(), |shape, area| {
			shape.rect(area, ui::power_cover().alpha(0.12))
		});
		scene.unpowered().fold(coverage, |shape, placed| {
			ring(shape, rect_world(placed.rect), MARK, ui::colors().danger)
		})
	}))
}

/// The tick simulation's status tint: each abnormal facility's own sprite is silhouetted in its tone,
/// and a solid badge carries the game's mark. Statuses change every frame, so the layer is never
/// memoized.
pub fn tick_tint(scene: &Scene, sprites: &Sprites, state: &TickState, shows: impl Fn(Overlay) -> bool) -> El {
	let drawn: Vec<Overlay> = [Overlay::Underground, Overlay::Facilities, Overlay::Pipes]
		.into_iter()
		.filter(|&overlay| shows(overlay))
		.collect();
	let marks = scene.facilities().iter().flat_map(|placed| {
		let mut marks: Vec<El> = Vec::new();
		if !drawn.contains(&layer_of(placed)) {
			return marks;
		}
		let Some(status) = state.facilities.get(&placed.id) else {
			return marks;
		};
		let tone = sim::tone(&status.status);
		// A running or idle unit stays untouched; only an abnormal one is painted.
		let Some(color) = ui::tone_color(tone) else {
			return marks;
		};
		let area = rect_world(placed.rect);
		if let Some(body) = facility_body(sprites, &placed.building, area, placed.rotation) {
			marks.push(
				body.key(format!("sim-tint-{}", placed.id.0))
					.pixels_tint(color.alpha(TINT)),
			);
		}
		marks.push(status_badge(sprites, area, tone, color).key(format!("sim-badge-{}", placed.id.0)));
		marks
	});
	layer(el()).instant_changes().children(marks)
}

/// The corner badge an abnormal facility carries: the game's mark for its tone in dark ink on a solid
/// tone-coloured card, which reads over the tinted sprite at every zoom.
fn status_badge(sprites: &Sprites, [x, y, w, h]: WorldRect, tone: sim::Tone, color: Color) -> El {
	let side = GLYPH.min(w.min(h) * 0.35).max(8.0);
	let ink = oklch(0.16, 0.01, 250.0);
	let mark = match status_role(tone).and_then(|role| sprites.status_mark(role)) {
		Some(pixels) => el().size(side - 4.0, side - 4.0).pixels(pixels).pixels_tint(ink),
		None => text("!").font(type_::LABEL).color(ink),
	};
	el().absolute(x + w - side - GLYPH_INSET, y + GLYPH_INSET)
		.size(side, side)
		.radius(3.0)
		.fill(color)
		.border(1.0, oklch(0.12, 0.01, 250.0).alpha(0.6))
		.center()
		.child(mark)
}

/// The game mark a tone uses: a cut power feed, a missing feed, a blocked output, or a warning.
fn status_role(tone: sim::Tone) -> Option<&'static str> {
	Some(match tone {
		sim::Tone::Unpowered => "unpowered",
		sim::Tone::Starved => "starved",
		sim::Tone::Clogged | sim::Tone::Overfed => "blocked",
		sim::Tone::BackedUp | sim::Tone::Refusing => "warning",
		sim::Tone::Running | sim::Tone::Idle => return None,
	})
}

/// The items of the tick simulation on every belt and pipe on a shown layer, each where it really is.
pub fn tick_flow(
	scene: &Scene,
	state: &TickState,
	catalog: &Catalog,
	sprites: &Sprites,
	shows: impl Fn(Overlay) -> bool,
) -> El {
	let mut flow = layer(el()).instant_changes();
	for run in scene.conduits().iter().filter(|run| shows(overlay_of(run.layer))) {
		let Some(carried) = state.conduits.get(&run.id) else {
			continue;
		};
		let tokens: Vec<El> = sim::tick_markers(&run.points, run.tiles.len(), carried)
			.into_iter()
			.map(|(marker, item)| item_token(sprites, catalog, item, marker.at))
			.collect();
		if !tokens.is_empty() {
			// Keyed per run: an item that leaves at a bridge must not be reused for the item that
			// enters on another run, or it slides across the bridge instead of despawning.
			flow = flow.child(layer(el()).key(format!("sim-run-{}", run.id.0)).children(tokens));
		}
	}
	flow
}

/// One item on a run: its game icon on a dark disc, or a coloured bead when it has no icon.
fn item_token(sprites: &Sprites, catalog: &Catalog, item: &ItemId, at: [f32; 2]) -> El {
	const DIAMETER: f32 = TILE * 0.55;
	const INSET: f32 = TILE * 0.075;
	let color = item_color(catalog, item);
	let [x, y] = at;
	let token = el()
		.absolute(x - DIAMETER / 2.0, y - DIAMETER / 2.0)
		.size(DIAMETER, DIAMETER)
		.fill(oklch(0.15, 0.01, 250.0))
		.corners([DIAMETER / 2.0; 4])
		.border(1.0, color.alpha(0.9));
	match sprites.item_icon(&item.0) {
		Some(icon) => token.child(
			el().absolute(INSET, INSET)
				.size(DIAMETER - 2.0 * INSET, DIAMETER - 2.0 * INSET)
				.pixels(icon),
		),
		None => token.child(
			el().absolute(DIAMETER * 0.2, DIAMETER * 0.2)
				.size(DIAMETER * 0.6, DIAMETER * 0.6)
				.corners([DIAMETER * 0.3; 4])
				.fill(color),
		),
	}
}

/// The colour of an item's dot: its catalogue colour, or white when the item has none.
pub fn item_color(catalog: &Catalog, item: &ItemId) -> Color {
	catalog
		.item(item)
		.and_then(|def| def.color.as_deref())
		.and_then(rune::color::hex)
		.unwrap_or(Color::WHITE)
}

fn overlay_of(layer: Layer) -> Overlay {
	match layer {
		Layer::Belt => Overlay::Belts,
		Layer::Pipe => Overlay::Pipes,
	}
}

/// The accent flash on what an agent just edited, drawn while the pulse is lit; `None` while dark or over.
pub fn flash(scene: &Scene, flash: &Flash) -> Option<El> {
	(flash.pulse()? == Pulse::Lit).then(|| {
		let accent = ui::colors().accent;
		let facilities =
			flash
				.facilities()
				.iter()
				.filter_map(|&id| scene.get(id))
				.fold(Shape::new(), |shape, placed| {
					let area = rect_world(placed.rect);
					ring(shape.rect(area, accent.alpha(FLASH)), area, MARK, accent)
				});
		layer(canvas(
			flash
				.conduits()
				.iter()
				.filter_map(|&id| scene.conduit(id))
				.fold(facilities, |shape, run| {
					let (_, width) = conduit_style(run.layer);
					shape.stroke(run.points.clone(), width + 2.0 * MARK, accent.alpha(0.8))
				}),
		))
	})
}

/// An amber outline on each facility a warning names, and a halo on each conduit one names.
fn warnings(scene: Rc<Scene>) -> El {
	layer(canvas_with(move |_, _| {
		let amber = ui::warning();
		let outlined = scene.warned_facilities().fold(Shape::new(), |shape, placed| {
			ring(shape, rect_world(placed.rect), MARK, amber)
		});
		scene.warned_conduits().fold(outlined, |shape, run| {
			let (_, width) = conduit_style(run.layer);
			shape.stroke(run.points.clone(), width + 2.0 * MARK, amber.alpha(0.45))
		})
	}))
}

/// A red outline on each facility a validation error names.
fn invalid(scene: Rc<Scene>) -> El {
	layer(canvas_with(move |_, _| {
		scene.invalid().fold(Shape::new(), |shape, placed| {
			ring(shape, rect_world(placed.rect), MARK, ui::colors().danger)
		})
	}))
}

/// Each underground pair as a dashed pipe line between its two ports.
fn undergrounds(scene: Rc<Scene>) -> El {
	let (color, _) = conduit_style(Layer::Pipe);
	layer(canvas_with(move |_, _| {
		scene
			.undergrounds()
			.iter()
			.fold(Shape::new(), |shape, &[from, to]| dashed(shape, from, to, color))
	}))
}

/// Dashes from `from` to `to`: a dash of `DASH_ON` every `DASH_PERIOD`, cut at the far end.
fn dashed(shape: Shape, from: [f32; 2], to: [f32; 2], color: Color) -> Shape {
	dashed_line(shape, from, to, MARK, color)
}

/// Dashes from `from` to `to` at `width`, so an outline can keep its screen thickness.
fn dashed_line(shape: Shape, from: [f32; 2], to: [f32; 2], width: f32, color: Color) -> Shape {
	let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
	let length = dx.hypot(dy);
	let at = |along: f32| [from[0] + dx * along / length, from[1] + dy * along / length];
	let dashes = (length / DASH_PERIOD).ceil() as usize;
	(0..dashes).fold(shape, |shape, i| {
		let start = i as f32 * DASH_PERIOD;
		let end = (start + DASH_ON).min(length);
		shape.line(at(start), at(end), width, LineCap::Butt, color)
	})
}

fn dashed_ring(shape: Shape, [x, y, w, h]: WorldRect, width: f32, color: Color) -> Shape {
	let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
	(0..4).fold(shape, |shape, i| {
		dashed_line(shape, corners[i], corners[(i + 1) % 4], width, color)
	})
}

/// The accent: selection, the active tool and keyboard focus.
pub fn accent() -> Color {
	ui::colors().accent
}

/// Every comment as a plate with its text, except `editing`, whose text field stands in its place.
pub fn notes(scene: &Scene, editing: Option<CommentId>) -> El {
	let shown: Vec<_> = scene
		.notes()
		.iter()
		.filter(|note| Some(note.id) != editing)
		.collect();
	let plates = shown.iter().fold(Shape::new(), |shape, note| {
		shape.rounded_rect(note.rect, 2.0, oklch(0.32, 0.06, 95.0))
	});
	shown
		.iter()
		.fold(layer(el()).child(layer(canvas(plates))), |layer_el, note| {
			layer_el.child(
				text(note.text.clone())
					.font(type_::LABEL)
					.color(Color::WHITE)
					.absolute(note.rect[0] + NOTE_PAD, note.rect[1] + NOTE_PAD),
			)
		})
}

/// Hover tile, selection, the selection box and the ghost, redrawn whenever they change. Outlines
/// are `2 / scale` wide so they keep their screen thickness.
pub fn overlay(editor: &Editor, sprites: &Sprites) -> El {
	let outline = 2.0 / editor.camera().scale;
	let small = small_tiles(editor.camera().scale);
	let mut shape = Shape::new();
	if let Some(tile) = editor.hover().filter(|&tile| editor.contains(tile)) {
		shape = shape.rect(tile_rect(tile), oklch(0.9, 0.0, 0.0).alpha(0.18));
	}
	let selected = ui::colors().accent;
	for rect in editor.selected_rects() {
		shape = ring(shape, rect_world(rect), outline, selected);
	}
	// A selected run reads as one cohesive piece whichever way it was selected: a tile, a box or
	// the whole line by double-click, its outline traced once instead of ringed per tile.
	let mut selected_tiles: BTreeMap<ConduitId, Vec<Tile>> = BTreeMap::new();
	for (id, tile) in editor.selection().segments() {
		selected_tiles.entry(id).or_default().push(tile);
	}
	for run in editor.selected_conduits() {
		selected_tiles
			.entry(run.id)
			.or_default()
			.extend(run.tiles.iter().copied());
	}
	for tiles in selected_tiles.values() {
		for path in boundary(tiles) {
			shape = shape.stroke(path, outline, selected);
		}
	}
	for (layer, tile) in editor.dragged_tiles() {
		let (colour, _) = conduit_style(layer);
		shape = ring(shape, tile_rect(tile), outline, colour);
	}
	for rect in editor.selected_notes() {
		shape = ring(shape, rect, outline, selected);
	}
	if let Some(rect) = editor.moving_note() {
		shape = ring(shape, rect, outline, accent());
	}
	if let Some(area) = editor.focus_area() {
		shape = dashed_ring(shape, rect_world(area), outline, accent());
	}
	if let Some(rect) = editor.box_rect().filter(|r| r[2] > 0.0 && r[3] > 0.0) {
		let blue = oklch(0.8, 0.12, 250.0);
		shape = ring(shape.rect(rect, blue.alpha(0.15)), rect, outline, blue);
	}
	let green = accepted_tint(true);
	if let Some(ghost) = editor.ghost() {
		let tint = accepted_tint(ghost.valid);
		for facility in &ghost.shown {
			let world = rect_world(facility.rect);
			shape = ring(shape.rect(world, tint.alpha(0.35)), world, outline, tint);
		}
		for tile in editor.ghost_connection_tiles() {
			shape = shape.rect(tile_rect(tile), green.alpha(0.55));
		}
	}
	if editor.connection_flash_active() {
		let alpha = 0.55 * editor.connection_fraction();
		for &tile in editor.connection_tiles() {
			shape = shape.rect(tile_rect(tile), green.alpha(alpha));
		}
	}
	if let Some(preview) = editor.preview() {
		let tint = verdict_tint(&preview.verdict);
		match &preview.verdict {
			Verdict::Open => {}
			Verdict::Valid => {
				// Only the tile where the run joins the port stays green, not the whole route.
				if let Some(&tile) = preview.tiles.last() {
					shape = shape.rect(tile_rect(tile), tint.alpha(0.55));
				}
			}
			Verdict::Invalid(_) => {
				// The refused tiles stay solid markers over the ghost, so the reason reads.
				for &tile in &preview.tiles {
					shape = shape.rect(tile_rect(tile), tint.alpha(0.55));
				}
			}
		}
		for &tile in &preview.bridges {
			shape = ring(shape, tile_rect(tile), 1.5 * outline, selected);
		}
	}
	if let Some(pair) = editor.pair() {
		shape = pair_marks(shape, pair, outline);
	}
	let bridge = editor.preview().map(|preview| preview.layer.bridge_building());
	let bridges = editor.preview().into_iter().flat_map(|preview| {
		preview.bridges.iter().filter_map(|&tile| {
			let building = bridge.as_ref()?.0.as_str();
			facility_body(sprites, building, tile_rect(tile), Rotation::default())
		})
	});
	let bridges = bridges.map(|image| image.opacity(1.0));
	let ghosts = editor
		.ghost()
		.into_iter()
		.flat_map(|ghost| &ghost.shown)
		.flat_map(|facility| {
			let (rect, building) = (rect_world(facility.rect), facility.building.0.as_str());
			let glyph = glyph_el(sprites, building, rect);
			facility_body(sprites, building, rect, facility.rotation)
				.into_iter()
				.chain(glyph)
		})
		.chain(bridges);
	let world = ghosts.fold(layer(el()).instant_changes(), |world, image| {
		world.child(image.opacity(GHOST_OPACITY))
	});
	let world = match editor.preview() {
		Some(preview) => pieces(editor.preview_points())
			.into_iter()
			.fold(world, |world, piece| {
				let tiles = if small {
					sprites.small_tiles(preview.layer)
				} else {
					sprites.tiles(preview.layer)
				};
				world.child(piece_el(piece, tiles).opacity(GHOST_OPACITY))
			}),
		None => world,
	};
	let world = match editor.ghost() {
		Some(ghost) => ghost.conduits.iter().fold(world, |world, conduit| {
			let tiles = if small {
				sprites.small_tiles(conduit.layer)
			} else {
				sprites.tiles(conduit.layer)
			};
			pieces(&conduit.points).into_iter().fold(world, |world, piece| {
				world.child(piece_el(piece, tiles).opacity(GHOST_OPACITY))
			})
		}),
		None => world,
	};
	world.child(layer(canvas(shape)))
}

fn verdict_tint(verdict: &Verdict) -> Color {
	match verdict {
		Verdict::Open => oklch(0.85, 0.05, 250.0),
		Verdict::Valid => accepted_tint(true),
		Verdict::Invalid(_) => accepted_tint(false),
	}
}

/// Green for what the session would take, red for what it would refuse.
fn accepted_tint(accepted: bool) -> Color {
	if accepted {
		oklch(0.8, 0.16, 150.0)
	} else {
		oklch(0.65, 0.22, 25.0)
	}
}

/// The unit a link starts at, each unit it could end at (green when the core takes it, red when it
/// refuses), and a dashed line to the pointer tinted by how releasing would end.
fn pair_marks(shape: Shape, pair: &PairPreview, outline: f32) -> Shape {
	let source = rect_world(pair.source);
	let shape = ring(shape, source, outline, accent());
	let shape = pair.targets.iter().fold(shape, |shape, target| {
		let tint = accepted_tint(target.rejected.is_none());
		let world = rect_world(target.rect);
		ring(shape.rect(world, tint.alpha(0.25)), world, outline, tint)
	});
	let [from, to] = pair.line;
	dashed(shape, from, to, verdict_tint(&pair.verdict))
}

fn ring(shape: Shape, [x, y, w, h]: WorldRect, width: f32, color: Color) -> Shape {
	let corners = vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
	shape.stroke_with(corners, true, width, LineCap::Butt, color)
}

#[cfg(test)]
mod tests;
