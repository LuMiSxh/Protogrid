// SPDX-License-Identifier: MPL-2.0
//! The sheet's layers as world-space elements. The grid, coverage, warnings and undergrounds are one
//! `canvas_with` element each, holding every item as an op of a single `Shape`; facilities, belts
//! and pipes are image elements, and the labels are text elements for the facilities in view.
//! Static layers depend only on the scene, so the app memoizes them by blueprint revision.

mod arrays;
mod facilities;
mod flash;
mod gas;
mod grid;
mod notes;
mod overlay;
mod ports;
mod simulate;

use std::rc::Rc;

use crate::ui;
use protogrid_core::catalog::Layer;
use protogrid_core::sim::TickState;
use rune::{Color, El, LineCap, Shape, memo, oklch};

use crate::camera::{WORLD, WorldRect};
use crate::input::Overlay;
use crate::scene::Scene;
use crate::sprites::Sprites;

use self::arrays::{ARRAY_GROWTH, arrays, arrays_flash};
use self::facilities::facilities;
pub use self::facilities::layer_of;
pub use self::flash::flash;
use self::gas::{gas, gas_active};
use self::grid::conduits;
pub use self::grid::grid;
pub use self::notes::notes;
pub use self::overlay::overlay;
use self::overlay::{invalid, power, undergrounds, warnings};
pub use self::ports::port_arrows;
pub use self::simulate::item_color;
pub use self::simulate::tick_flow;
pub use self::simulate::tick_tint;

fn layer(el: El) -> El {
	el.absolute(0.0, 0.0).size(WORLD, WORLD)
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

/// Outline width of the power and warning marks, in world units.
const MARK: f32 = 2.0;

/// The canvas colour of a belt or pipe layer, which the status bar's medium chip shares.
pub(crate) fn layer_color(layer: Layer) -> Color {
	match layer {
		Layer::Belt => oklch(0.917, 0.157, 103.5),
		Layer::Pipe => oklch(0.65, 0.12, 235.0),
	}
}

/// The accent: selection, the active tool and keyboard focus.
pub fn accent() -> Color {
	ui::colors().accent
}

fn ring(shape: Shape, [x, y, w, h]: WorldRect, width: f32, color: Color) -> Shape {
	let corners = vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
	shape.stroke_with(corners, true, width, LineCap::Butt, color)
}

#[cfg(test)]
mod tests;
