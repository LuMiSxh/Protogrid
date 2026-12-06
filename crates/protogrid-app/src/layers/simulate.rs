// SPDX-License-Identifier: MPL-2.0
//! The simulation tint, status badges and item tokens drawn over facilities in Simulate mode.

use crate::ui;
use protogrid_core::catalog::{Catalog, ItemId};
use protogrid_core::sim::TickState;
use rune::tok::type_;
use rune::{Color, El, el, oklch, text};

use crate::camera::{TILE, WorldRect, rect_world};
use crate::input::Overlay;
use crate::scene::Scene;
use crate::sim;
use crate::sprites::Sprites;

use super::facilities::{facility_body, layer_of};
use super::layer;
use super::overlay::overlay_of;

/// How opaque the tone silhouette over an abnormal facility's sprite is.
const TINT: f32 = 0.45;

/// The largest side of an abnormal facility's status badge in world units, and its inset from the
/// corner. Small units shrink the badge to stay inside their footprint.
const GLYPH: f32 = 14.0;

const GLYPH_INSET: f32 = 2.0;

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
