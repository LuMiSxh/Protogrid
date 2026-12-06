// SPDX-License-Identifier: MPL-2.0
//! The toolbar card and picker drawing, in world units so it follows the facility.

mod details;
mod formations;
mod header;
mod outlets;
mod pickers;
mod rates;
mod simulate;

use super::*;

use self::details::details;
use self::formations::{formation_picker, formation_row};
use self::header::strip;
use self::outlets::outlet_rows;
use self::pickers::{item_list, item_search, recipe_picker};
use self::rates::{limits, storage_row};
use self::simulate::{environment_row, sim_section};

/// The card for the facility, placed in world units but scaled back by the camera's `scale` so it keeps
/// its size on screen. `expanded` adds the details.
/// `reserved_top` is the top of the free pane area: the card, when it floats above its facility, keeps
/// below it. Simulate mode raises it to clear the tick controls.
pub fn view(
	bar: &Toolbar,
	catalog: &Catalog,
	sprites: &Sprites,
	camera: Camera,
	expanded: bool,
	query: &TextEdit,
	reserved_top: f32,
) -> El {
	let mut card = ui::glass(ui::radius::MD)
		.key("toolbar")
		.w(WIDTH)
		.transition(ui::presence())
		.child(strip(bar, catalog, sprites, expanded));
	if let Some(storage) = &bar.storage {
		card = card.child(storage_row(bar.facility, storage));
	}
	if let Some(outlets) = bar.outlets.as_ref().filter(|outlets| !outlets.ports.is_empty()) {
		card = card
			.child(ui::separator())
			.child(outlet_rows(bar.facility, outlets, sprites));
	}
	if let Some(card_sim) = &bar.sim {
		card = card
			.child(ui::separator())
			.child(sim_section(bar.facility, card_sim, catalog));
	}
	if let Some(control) = bar.control.as_ref().filter(|control| !control.is_source()) {
		card = card.child(limits(bar.facility, control));
	}
	if let Some(environment) = &bar.environment {
		card = card
			.child(ui::separator())
			.child(
				col()
					.padding(8.0)
					.child(environment_row(bar.facility, environment, catalog)),
			);
	}
	if let Some(formation) = &bar.formation {
		let body = formation.slots.iter().fold(
			col().key("toolbar-formation").padding(8.0).gap(4.0),
			|body, slot| {
				let body = body.child(formation_row(bar.facility, slot));
				if slot.picker_open {
					body.child(formation_picker(bar.facility, slot))
				} else {
					body
				}
			},
		);
		card = card.child(ui::separator()).child(body);
	}
	let list_h = fitted_list_height(bar, list_height(bar, expanded), catalog, sprites);
	if bar.recipe_picker_open {
		card = card.child(recipe_picker(bar, catalog, sprites, list_h));
	}
	if let Some(control) = bar.control.as_ref().filter(|control| control.item_picker_open) {
		let clear = if control.is_source() { "None" } else { "Any" };
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search items"))
			.child(item_list(
				&control.items,
				control.settings.item.as_ref(),
				clear,
				query,
				catalog,
				sprites,
				list_h,
			));
	}
	if let Some(outlets) = &bar.outlets
		&& let Some(open) = bar.open_outlet()
	{
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search items"))
			.child(item_list(
				&outlets.items,
				open.item.as_ref(),
				"Auto",
				query,
				catalog,
				sprites,
				list_h,
			));
	}
	if let Some(sim) = &bar.sim
		&& let Some(prime) = sim.prime.as_ref().filter(|prime| prime.picker_open)
	{
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search items"))
			.child(item_list(
				&prime.items,
				prime.item.as_ref(),
				"Off",
				query,
				catalog,
				sprites,
				list_h,
			));
	}
	if let Some(environment) = bar
		.environment
		.as_ref()
		.filter(|environment| environment.picker_open)
	{
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search gases"))
			.child(item_list(
				&environment.gases,
				environment.gas.as_ref(),
				"None",
				query,
				catalog,
				sprites,
				list_h,
			));
	}
	if expanded {
		card = card.child(ui::separator()).child(details(bar, sprites));
	}
	place(
		card,
		bar.rect,
		bar.pane,
		camera,
		placement(bar, catalog, sprites, camera, expanded, reserved_top),
	)
}

/// The card's left edge in world units: centred over the facility's `rect`, then moved in so it stays `MARGIN`
/// screen points from each side of the `pane`.
pub(crate) fn card_left([x, _, w, _]: WorldRect, camera: Camera, pane: [f32; 2]) -> f32 {
	let centred = camera.pan[0] + camera.scale * x + (camera.scale * w - WIDTH) / 2.0;
	let rightmost = (pane[0] - WIDTH - MARGIN).max(MARGIN);
	let screen = centred.clamp(MARGIN, rightmost);
	(screen - camera.pan[0]) / camera.scale
}

/// `card` centred over the facility's `rect` and kept inside the `pane`'s sides, above it and its label, or
/// below it on `side`.
fn place(card: El, rect: WorldRect, pane: [f32; 2], camera: Camera, side: Side) -> El {
	let scale = camera.scale;
	let left = card_left(rect, camera, pane);
	let [_, y, _, h] = rect;
	let card = match side {
		Side::Above => card
			.pin(Some(left), None, None, Some(WORLD - y + GAP / scale))
			.origin(0.0, 1.0),
		Side::Below => card.absolute(left, y + h + GAP / scale).origin(0.0, 0.0),
	};
	card.scale(1.0 / scale)
		.on_hover_change(|s: &mut State, hovered, tx: &mut Tx| s.hover_card(hovered, tx))
}

/// Which side of its facility the card floats on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
	Above,
	Below,
}

/// The side the card floats on: above when the top bar, the card, the gap and the label fit between
/// `top` (the top of the free pane area) and the facility, else below.
pub fn placement(
	bar: &Toolbar,
	catalog: &Catalog,
	sprites: &Sprites,
	camera: Camera,
	expanded: bool,
	top: f32,
) -> Side {
	let facility_top = camera.pan[1] + bar.rect[1] * camera.scale;
	let needed = top + card_height(bar, catalog, sprites, expanded) + GAP;
	if facility_top >= needed {
		Side::Above
	} else {
		Side::Below
	}
}

/// The card's height in screen points in its current state: the compact row, and whichever limits,
/// lists and details are open.
fn card_height(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites, expanded: bool) -> f32 {
	let search = if bar.item_picker_open() {
		SEPARATOR + FIELD_H
	} else {
		0.0
	};
	chrome_height(bar, expanded)
		+ search
		+ fitted_list_height(bar, list_height(bar, expanded), catalog, sprites)
}

/// The height the open list needs for its rows, up to `max`: a short list keeps the card compact.
fn fitted_list_height(bar: &Toolbar, max: f32, catalog: &Catalog, sprites: &Sprites) -> f32 {
	let rows = bar.list_rows(catalog, sprites);
	if rows == 0 {
		0.0
	} else {
		(rows as f32 * LIST_ROW_H + 8.0).min(max)
	}
}

/// What the card takes besides its lists.
fn chrome_height(bar: &Toolbar, expanded: bool) -> f32 {
	let limits = if bar.control.as_ref().is_some_and(|control| !control.is_source()) {
		HEIGHT
	} else {
		0.0
	};
	let rule = if bar.recipe_picker_open { SEPARATOR } else { 0.0 };
	let details = if expanded {
		SEPARATOR + details_height(bar)
	} else {
		0.0
	};
	let environment = if bar.environment.is_some() {
		SEPARATOR + DETAILS_PADDING + ROW
	} else {
		0.0
	};
	let formation = formation_height(bar);
	let storage = if bar.storage.is_some() { ROW } else { 0.0 };
	let outlets = bar.outlets.as_ref().map_or(0.0, |outlets| {
		if outlets.ports.is_empty() {
			0.0
		} else {
			SEPARATOR + DETAILS_PADDING + outlets.ports.len() as f32 * (ROW + 4.0)
		}
	});
	HEIGHT + outlets + limits + environment + formation + storage + rule + details + sim_height(bar)
}

/// The array rows of a forge, and the two choices of each slot whose picker is open.
fn formation_height(bar: &Toolbar) -> f32 {
	let Some(formation) = &bar.formation else {
		return 0.0;
	};
	let rows = formation.slots.len() as f32 * ROW;
	let open = formation.slots.iter().filter(|slot| slot.picker_open).count() as f32;
	SEPARATOR + DETAILS_PADDING + rows + open * 2.0 * LIST_ROW_H
}

/// The Simulate section: a rule, padding, the status line, the primed row and, for a source, its
/// rate row.
fn sim_height(bar: &Toolbar) -> f32 {
	let Some(card) = &bar.sim else {
		return 0.0;
	};
	let rate = if card.delivery.is_some() { ROW } else { 0.0 };
	let prime = if card.prime.is_some() { ROW } else { 0.0 };
	let covered = if card.covered_by.is_some() { LINE } else { 0.0 };
	SEPARATOR + DETAILS_PADDING + LINE * (1 + card.details.len()) as f32 + rate + prime + covered
}

/// The height of an open list: what the card's cap leaves after the rest, within the list's bounds.
fn list_height(bar: &Toolbar, expanded: bool) -> f32 {
	(MAX_H - chrome_height(bar, expanded)).clamp(MIN_LIST_H, LIST_H)
}

/// The details are padding, the size line, then one line per flow; with no flows, "No recipe set".
fn details_height(bar: &Toolbar) -> f32 {
	let flow_lines: usize = [&bar.inputs, &bar.outputs]
		.into_iter()
		.filter(|flows| !flows.is_empty())
		.map(|flows| flows.len() + 1)
		.sum();
	let lines = 1 + flow_lines.max(1);
	DETAILS_PADDING + lines as f32 * LINE
}
