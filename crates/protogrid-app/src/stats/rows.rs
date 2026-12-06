// SPDX-License-Identifier: MPL-2.0
//! Table rows: the facility and item tables with their metric columns.

use std::rc::Rc;

use protogrid_core::FacilityId;
use protogrid_core::catalog::{Catalog, ItemId};
use protogrid_core::sim::{Status, per_minute};
use rune::{Color, El, GrowthSpec, col, row};

use crate::app::State;
use crate::recipes::building_name;
use crate::sim;
use crate::ui::{self, Icon, colors};

use super::{green, matches_words, signed, stock_text, words};

/// The height of the facility table before it scrolls, in screen points.
const FACILITY_TABLE_H: f32 = 140.0;

/// One facility row with the 1 pt gap under it, in screen points: a virtual list takes padding, not gaps.
const FACILITY_ROW_H: f32 = 35.0;

/// The height of the item table before it scrolls, in screen points.
const ITEM_TABLE_H: f32 = 160.0;

/// A numeric column's width in the tables, in screen points.
const METRIC_W: f32 = 56.0;

/// The rates of one item as a row keeps them.
pub(super) struct ItemRow {
	item: ItemId,
	name: String,
	produced_rate: f64,
	consumed_rate: f64,
	surplus: f64,
	stock: f64,
}

/// The figures of one placed facility as a row keeps them.
pub(super) struct FacilityRow {
	id: FacilityId,
	building: protogrid_core::catalog::BuildingId,
	name: String,
	status: Option<Status>,
	produced: u64,
	consumed: u64,
	peak_produced: f64,
	peak_consumed: f64,
}

pub(super) fn facility_rows(s: &State, catalog: &Catalog) -> Rc<[FacilityRow]> {
	let session = s.editor.session();
	let blueprint = session.blueprint();
	let mut rows: Vec<FacilityRow> = s
		.stats
		.facilities()
		.filter_map(|(id, stat)| {
			let (_, placed) = blueprint.facility(*id)?;
			Some(FacilityRow {
				id: *id,
				building: placed.building.clone(),
				name: building_name(catalog, &placed.building).to_owned(),
				status: stat.status.clone(),
				produced: stat.produced,
				consumed: stat.consumed,
				peak_produced: stat.peak_produced,
				peak_consumed: stat.peak_consumed,
			})
		})
		.collect();
	rows.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
	rows.into()
}

pub(super) fn item_rows(s: &State, catalog: &Catalog) -> Vec<ItemRow> {
	let page = &s.shell.stats;
	let words = words(&page.query.text);
	let mut rows: Vec<ItemRow> = s
		.stats
		.items()
		.filter_map(|(item, stat)| {
			let def = catalog.item(item)?;
			if !page.filter.matches(def.kind) {
				return None;
			}
			if !words.is_empty() && !matches_words(&format!("{} {}", def.name, item.0), &words) {
				return None;
			}
			Some(ItemRow {
				item: item.clone(),
				name: def.name.clone(),
				produced_rate: stat.produced_rate,
				consumed_rate: stat.consumed_rate,
				surplus: stat.surplus,
				stock: stat.stock,
			})
		})
		.collect();
	rows.sort_by(|a, b| a.name.cmp(&b.name).then(a.item.0.cmp(&b.item.0)));
	rows
}

pub(super) fn facility_section(rows: Rc<[FacilityRow]>, ticks: u64) -> El {
	let mut table = col().key("stats-facility-list").gap(1.0);
	table = table.child(
		row()
			.key("stats-facility-head")
			.h(18.0)
			.px(6.0)
			.gap(6.0)
			.center_y()
			.child(ui::dim("Facility").grow(1.0))
			.child(metric_head("Peak in"))
			.child(metric_head("Peak out"))
			.child(metric_head("Avg in"))
			.child(metric_head("Avg out")),
	);
	if rows.is_empty() {
		table = table.child(ui::dim("No facilities in the simulation."));
	}
	let count = rows.len();
	let keys = Rc::clone(&rows);
	table = table.child(
		col()
			.key("stats-facility-rows")
			.growth(GrowthSpec::default())
			.virtual_overscan(0.5, 0.25)
			.virtual_rows(
				count,
				FACILITY_ROW_H,
				move |_: &State, i| format!("stats-facility-{}", keys[i].id.0).into(),
				move |s: &State, i| facility_row(s, &rows[i], ticks),
			),
	);
	let mut section = col()
		.key("stats-facilities")
		.gap(4.0)
		.child(ui::heading("Facilities"))
		.child(ui::scroll_list(table, FACILITY_TABLE_H));
	if count == 0 {
		section = section.child(ui::dim("Nothing has run yet."));
	}
	section
}

fn metric_head(name: &str) -> El {
	ui::dim(name).w(METRIC_W)
}

fn facility_row(s: &State, data: &FacilityRow, ticks: u64) -> El {
	let catalog = s.editor.catalog();
	let c = colors();
	let status = data.status.as_ref().map_or_else(
		|| "No status".to_owned(),
		|status| sim::tick_status_line(catalog, status, &|_: FacilityId| String::new()),
	);
	let color = data
		.status
		.as_ref()
		.and_then(|status| ui::tone_color(sim::tone(status)))
		.unwrap_or(c.dim);
	let in_avg = per_minute(data.consumed, ticks);
	let out_avg = per_minute(data.produced, ticks);
	row()
		.key(format!("stats-facility-{}", data.id.0))
		.h(FACILITY_ROW_H)
		.pb(1.0)
		.px(6.0)
		.gap(6.0)
		.center_y()
		.hover_fill(c.raised)
		.child(ui::icon(&s.sprites, Icon::Building(&data.building)))
		.child(
			col()
				.gap(1.0)
				.grow(1.0)
				.child(ui::label(data.name.clone()))
				.child(ui::dim(status).color(color).wrap_anywhere()),
		)
		.child(metric(data.peak_consumed))
		.child(metric(data.peak_produced))
		.child(metric(in_avg))
		.child(metric(out_avg))
}

fn metric(value: f64) -> El {
	ui::number(format!("{value:.1}")).w(METRIC_W)
}

pub(super) fn item_section(s: &State, rows: &[ItemRow]) -> El {
	let mut table = col().key("stats-item-list").gap(1.0);
	table = table.child(
		row()
			.key("stats-item-head")
			.h(18.0)
			.px(6.0)
			.gap(6.0)
			.center_y()
			.child(ui::dim("Item").grow(1.0))
			.child(metric_head("Stock"))
			.child(metric_head("Prod"))
			.child(metric_head("Cons"))
			.child(metric_head("Surplus")),
	);
	if rows.is_empty() {
		table = table.child(ui::dim("No items match the filter."));
	}
	for row_data in rows {
		table = table.child(item_row(s, row_data));
	}
	col()
		.key("stats-items")
		.gap(4.0)
		.child(ui::heading("Items"))
		.child(ui::scroll_list(table, ITEM_TABLE_H))
}

fn item_row(s: &State, data: &ItemRow) -> El {
	let c = colors();
	let selected = s.shell.stats.selected.as_ref() == Some(&data.item);
	let surplus_color = if data.surplus > 0.0 {
		green()
	} else if data.surplus < 0.0 {
		c.danger
	} else {
		c.dim
	};
	let item = data.item.clone();
	row()
		.key(format!("stats-item-{}", data.item.0))
		.h(26.0)
		.px(6.0)
		.gap(6.0)
		.center_y()
		.fill(if selected {
			c.accent.alpha(0.10)
		} else {
			Color::TRANSPARENT
		})
		.hover_fill(c.raised)
		.child(ui::icon(&s.sprites, Icon::Item(&data.item)))
		.child(ui::label(data.name.clone()).grow(1.0))
		.child(ui::number(stock_text(data.stock)).w(METRIC_W))
		.child(ui::number(format!("{:.1}", data.produced_rate)).w(METRIC_W))
		.child(ui::number(format!("{:.1}", data.consumed_rate)).w(METRIC_W))
		.child(ui::number(signed(data.surplus)).color(surplus_color).w(METRIC_W))
		.on_press(move |s: &mut State| s.shell.stats.selected = Some(item.clone()))
}
