// SPDX-License-Identifier: MPL-2.0
//! Overlay marks: warnings, invalid placements, undergrounds, power coverage and pair marks.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::pieces::{boundary, pieces};
use crate::ui;
use protogrid_core::catalog::Layer;
use protogrid_core::{ConduitId, Rotation, Tile};
use rune::{Color, El, LineCap, Shape, canvas, canvas_with, el, oklch};

use crate::camera::{TILE, WorldRect, rect_world, tile_rect};
use crate::editor::{Editor, PairPreview, Verdict};
use crate::input::Overlay;
use crate::scene::Scene;
use crate::sprites::Sprites;

use super::facilities::{facility_body, glyph_el};
use super::grid::{conduit_style, piece_el};
use super::{MARK, accent, layer, ring, small_tiles};

/// How opaque the placement ghost's image is; its tint shows the verdict over it.
const GHOST_OPACITY: f32 = 0.65;

/// Dash length and period of an underground pair, in world units.
const DASH_ON: f32 = TILE / 3.0;

const DASH_PERIOD: f32 = TILE / 2.0;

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

pub(super) fn overlay_of(layer: Layer) -> Overlay {
	match layer {
		Layer::Belt => Overlay::Belts,
		Layer::Pipe => Overlay::Pipes,
	}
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

/// An amber outline on each facility a warning names, and a halo on each conduit one names.
pub(super) fn warnings(scene: Rc<Scene>) -> El {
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
pub(super) fn invalid(scene: Rc<Scene>) -> El {
	layer(canvas_with(move |_, _| {
		scene.invalid().fold(Shape::new(), |shape, placed| {
			ring(shape, rect_world(placed.rect), MARK, ui::colors().danger)
		})
	}))
}

/// Each underground pair as a dashed pipe line between its two ports.
pub(super) fn undergrounds(scene: Rc<Scene>) -> El {
	let (color, _) = conduit_style(Layer::Pipe);
	layer(canvas_with(move |_, _| {
		scene
			.undergrounds()
			.iter()
			.fold(Shape::new(), |shape, &[from, to]| dashed(shape, from, to, color))
	}))
}

/// Pylon and relay coverage, faint, and a red outline on each consumer outside it.
pub(super) fn power(scene: Rc<Scene>) -> El {
	layer(canvas_with(move |_, _| {
		let coverage = scene.coverage().fold(Shape::new(), |shape, area| {
			shape.rect(area, ui::power_cover().alpha(0.12))
		});
		scene.unpowered().fold(coverage, |shape, placed| {
			ring(shape, rect_world(placed.rect), MARK, ui::colors().danger)
		})
	}))
}

fn verdict_tint(verdict: &Verdict) -> Color {
	match verdict {
		Verdict::Open => oklch(0.85, 0.05, 250.0),
		Verdict::Valid => accepted_tint(true),
		Verdict::Invalid(_) => accepted_tint(false),
	}
}

/// Green for what the session would take, red for what it would refuse.
pub(super) fn accepted_tint(accepted: bool) -> Color {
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
