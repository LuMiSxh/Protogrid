// SPDX-License-Identifier: MPL-2.0
//! Arrays: the plate under each array, its badge, and the stopped, growth and flash accents.

use std::rc::Rc;

use crate::ui;
use protogrid_core::sim::TickState;
use rune::{Color, El, TextStyle, el, oklch, text};

use crate::camera::TILE;
use crate::scene::{Array, Scene};
use crate::sprites::Sprites;

use super::{layer, zone_rect};

/// The opacity of an array's zone art while its forge is stopped.
const ARRAY_STOPPED: f32 = 0.35;

/// The art sits a little inside its five tiles, so the zone is drawn slightly larger to fill them.
pub(super) const ARRAY_GROWTH: f32 = 1.08;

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
pub(super) const ARRAY_FLASH_TICKS: u64 = 40;

pub(super) const ARRAY_FLASH: f32 = 0.55;

/// The array areas projected by the forges of luminance: the game's redrawn zone art, and a badge
/// of the kind and tier straddling the top border; a stopped area is dimmed.
pub(super) fn arrays(scene: Rc<Scene>, sprites: Rc<Sprites>) -> El {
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
pub(super) fn arrays_flash(scene: Rc<Scene>, sprites: Rc<Sprites>, state: TickState) -> El {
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
pub(super) fn pulse_alpha(at: u64, now: u64) -> f32 {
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
