// SPDX-License-Identifier: MPL-2.0
//! The Stats tab: what the tick simulation has made, taken and stored since its last Reset.
//! [`Cache`] samples a running [`TickState`] at most once a game second into a full-run history;
//! [`Page`] is the tab's own selection, filter and search, and [`view`] draws both.

use std::collections::{BTreeMap, BTreeSet};

use protogrid_core::FacilityId;
use protogrid_core::catalog::{Catalog, ItemId, ItemKind};
use protogrid_core::sim::{Status, TICKS_PER_SECOND, TickState};
use rune::{Color, El, LineCap, ScrollSpec, Shape, TextEdit, canvas_with, col, el, oklch, row};

use crate::app::State;
use crate::recipes::{building_name, item_name};
use crate::sim;
use crate::ui::{self, Icon, colors};

/// How many ticks make one history point.
const SAMPLE_TICKS: u64 = TICKS_PER_SECOND as u64;
/// The height of the facility table before it scrolls, in screen points.
const FACILITY_TABLE_H: f32 = 140.0;
/// The height of the item table before it scrolls, in screen points.
const ITEM_TABLE_H: f32 = 160.0;
/// The line chart's height in screen points.
const CHART_H: f32 = 180.0;
/// The chart's horizontal and vertical padding, in screen points.
const CHART_PAD_X: f32 = 4.0;
const CHART_PAD_Y: f32 = 6.0;
/// The time constant of the graph's exponential average, in seconds. A batch machine's one-second
/// samples alternate between zero and a burst, so the trend needs a smoother longer than the sample
/// spacing while staying responsive to a real rate change.
const TREND_SECONDS: f64 = 20.0;
/// How many seconds of history the settled line averages, when the run is that long.
const SETTLE_SECONDS: u64 = 60;
/// A numeric column's width in the tables, in screen points.
const METRIC_W: f32 = 56.0;

/// The material filter over the item table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
	#[default]
	All,
	Solid,
	Liquid,
	Gas,
}

impl Filter {
	fn matches(self, kind: ItemKind) -> bool {
		match self {
			Filter::All => true,
			Filter::Solid => kind == ItemKind::Solid,
			Filter::Liquid => kind == ItemKind::Liquid,
			Filter::Gas => kind == ItemKind::Gas,
		}
	}
}

/// What the Stats tab keeps between frames: the charted item, the material filter, the search and
/// where the pointer is across the chart.
pub struct Page {
	pub(crate) selected: Option<ItemId>,
	pub(crate) filter: Filter,
	pub(crate) query: TextEdit,
	/// The hovered point across the chart, from 0 at its left edge to 1 at its right.
	pub(crate) hover: Option<f32>,
}

impl Default for Page {
	fn default() -> Page {
		Page {
			selected: None,
			filter: Filter::All,
			query: TextEdit::new(""),
			hover: None,
		}
	}
}

/// One item's cumulative totals, current rates and one-second history.
#[derive(Debug, Clone, Default)]
pub struct ItemStat {
	pub produced: u64,
	pub consumed: u64,
	pub peak_produced: f64,
	pub peak_consumed: f64,
	pub produced_rate: f64,
	pub consumed_rate: f64,
	pub surplus: f64,
	pub stock: f64,
	pub history: Vec<ItemPoint>,
}

/// One item at one sampled second: its rates and the depot stock it had then.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemPoint {
	pub tick: u64,
	pub produced: f64,
	pub consumed: f64,
	pub surplus: f64,
	pub stock: f64,
}

/// One facility's cumulative totals, peak rates and current status.
#[derive(Debug, Clone, Default)]
pub struct FacilityStat {
	pub produced: u64,
	pub consumed: u64,
	pub peak_produced: f64,
	pub peak_consumed: f64,
	pub status: Option<Status>,
}

/// A run's cumulative counters at one sampled second.
#[derive(Debug, Clone)]
struct Sample {
	tick: u64,
	produced: BTreeMap<FacilityId, BTreeMap<ItemId, u64>>,
	consumed: BTreeMap<FacilityId, BTreeMap<ItemId, u64>>,
	/// Totals over every facility, by item.
	items: BTreeMap<ItemId, (u64, u64)>,
}

impl Sample {
	fn of(state: &TickState) -> Sample {
		let mut items: BTreeMap<ItemId, (u64, u64)> = BTreeMap::new();
		let mut produced = BTreeMap::new();
		let mut consumed = BTreeMap::new();
		for (&id, facility) in &state.facilities {
			for (item, count) in &facility.produced {
				items.entry(item.clone()).or_default().0 += count;
			}
			for (item, count) in &facility.consumed {
				items.entry(item.clone()).or_default().1 += count;
			}
			produced.insert(id, merged(&facility.produced, &facility.released));
			consumed.insert(id, merged(&facility.consumed, &facility.stored));
		}
		Sample {
			tick: state.tick,
			produced,
			consumed,
			items,
		}
	}
}

/// Adds the storage/depot moves to a facility's process counters, for its in/out table.
fn merged(process: &BTreeMap<ItemId, u64>, storage: &BTreeMap<ItemId, u64>) -> BTreeMap<ItemId, u64> {
	let mut merged = process.clone();
	for (item, count) in storage {
		*merged.entry(item.clone()).or_default() += count;
	}
	merged
}

/// Every sheet's depot stock summed by item, so the table shows the blueprint total.
fn depot_stock(state: &TickState) -> BTreeMap<ItemId, f64> {
	let mut stock: BTreeMap<ItemId, f64> = BTreeMap::new();
	for depot in state.depots.values() {
		for (item, amount) in &depot.stock {
			*stock.entry(item.clone()).or_default() += amount;
		}
	}
	stock
}

/// The whole run since the last Reset, sampled once a game second.
#[derive(Debug, Default)]
pub struct Cache {
	samples: Vec<Sample>,
	facilities: BTreeMap<FacilityId, FacilityStat>,
	items: BTreeMap<ItemId, ItemStat>,
	/// The newest sampled tick, which a lower tick resets.
	last_sample: Option<u64>,
	/// The newest observed tick, so a reset or an unchanged tick is not sampled twice.
	last_seen: Option<u64>,
}

impl Cache {
	/// Samples `state` when a game second passed, or starts over when its tick went backwards.
	/// Returns whether the view changed: a new sample or a reset.
	pub fn observe(&mut self, state: &TickState) -> bool {
		let tick = state.tick;
		if let Some(last) = self.last_sample {
			if tick < last {
				self.clear();
				self.last_seen = Some(tick);
				return true;
			}
			if tick - last < SAMPLE_TICKS {
				self.last_seen = Some(tick);
				self.refresh(state);
				return false;
			}
		} else if self.last_seen == Some(tick) {
			return false;
		}
		self.append(state);
		self.last_seen = Some(tick);
		true
	}

	/// Drops the history and every derived figure, so the next sample starts a new run.
	pub fn clear(&mut self) {
		self.samples.clear();
		self.facilities.clear();
		self.items.clear();
		self.last_sample = None;
		self.last_seen = None;
	}

	fn refresh(&mut self, state: &TickState) {
		for (&id, facility) in &state.facilities {
			self.facilities.entry(id).or_default().status = Some(facility.status.clone());
		}
		for (item, stock) in depot_stock(state) {
			self.items.entry(item).or_default().stock = stock;
		}
	}

	fn append(&mut self, state: &TickState) {
		let sample = Sample::of(state);
		let ticks = self
			.samples
			.last()
			.map_or(0, |previous| sample.tick - previous.tick);
		let per_minute = |delta: u64| {
			if ticks == 0 {
				0.0
			} else {
				delta as f64 * f64::from(TICKS_PER_SECOND) * 60.0 / ticks as f64
			}
		};
		let first = self.samples.is_empty();
		for (&id, facility) in &state.facilities {
			// The facility table shows every move in and out, storage included, so a depot loader
			// reads as taking items in and a stash as holding or releasing them.
			let produced: u64 = sample.produced[&id].values().sum();
			let consumed: u64 = sample.consumed[&id].values().sum();
			let previous = self.samples.last().and_then(|sample| {
				sample
					.produced
					.get(&id)
					.zip(sample.consumed.get(&id))
					.map(|(produced, consumed)| {
						(produced.values().sum::<u64>(), consumed.values().sum::<u64>())
					})
			});
			let (old_produced, old_consumed) = previous.unwrap_or_default();
			let stat = self.facilities.entry(id).or_default();
			stat.status = Some(facility.status.clone());
			stat.produced = produced;
			stat.consumed = consumed;
			if !first && ticks > 0 {
				stat.peak_produced = stat
					.peak_produced
					.max(per_minute(produced.saturating_sub(old_produced)));
				stat.peak_consumed = stat
					.peak_consumed
					.max(per_minute(consumed.saturating_sub(old_consumed)));
			}
		}

		let mut items: BTreeSet<ItemId> = self.items.keys().cloned().collect();
		items.extend(sample.items.keys().cloned());
		items.extend(depot_stock(state).into_keys());
		for item in items {
			let (produced, consumed) = sample.items.get(&item).copied().unwrap_or_default();
			let (old_produced, old_consumed) = self
				.samples
				.last()
				.and_then(|sample| sample.items.get(&item))
				.copied()
				.unwrap_or_default();
			let produced_rate = per_minute(produced.saturating_sub(old_produced));
			let consumed_rate = per_minute(consumed.saturating_sub(old_consumed));
			let stock = depot_stock(state).get(&item).copied().unwrap_or(0.0);
			let stat = self.items.entry(item).or_default();
			stat.produced = produced;
			stat.consumed = consumed;
			stat.produced_rate = produced_rate;
			stat.consumed_rate = consumed_rate;
			stat.surplus = produced_rate - consumed_rate;
			stat.stock = stock;
			if !first && ticks > 0 {
				stat.peak_produced = stat.peak_produced.max(produced_rate);
				stat.peak_consumed = stat.peak_consumed.max(consumed_rate);
			}
			stat.history.push(ItemPoint {
				tick: sample.tick,
				produced: produced_rate,
				consumed: consumed_rate,
				surplus: produced_rate - consumed_rate,
				stock,
			});
		}
		self.samples.push(sample);
		self.last_sample = Some(state.tick);
	}

	/// How many one-second points the run holds.
	pub fn sample_count(&self) -> usize {
		self.samples.len()
	}

	/// The newest sampled tick, or zero before the first sample.
	pub fn latest_tick(&self) -> u64 {
		self.samples.last().map_or(0, |sample| sample.tick)
	}

	pub fn facilities(&self) -> impl Iterator<Item = (&FacilityId, &FacilityStat)> {
		self.facilities.iter()
	}

	pub fn items(&self) -> impl Iterator<Item = (&ItemId, &ItemStat)> {
		self.items.iter()
	}

	pub fn item(&self, item: &ItemId) -> Option<&ItemStat> {
		self.items.get(item)
	}
}

/// The total per minute a cumulative `total` makes over `ticks` of game time.
fn average(total: u64, ticks: u64) -> f64 {
	if ticks == 0 {
		0.0
	} else {
		total as f64 * f64::from(TICKS_PER_SECOND) * 60.0 / ticks as f64
	}
}

/// The rates of one item as a row keeps them.
struct ItemRow {
	item: ItemId,
	name: String,
	produced_rate: f64,
	consumed_rate: f64,
	surplus: f64,
	stock: f64,
}

/// The figures of one placed facility as a row keeps them.
struct FacilityRow {
	id: FacilityId,
	building: protogrid_core::catalog::BuildingId,
	name: String,
	status: Option<Status>,
	produced: u64,
	consumed: u64,
	peak_produced: f64,
	peak_consumed: f64,
}

pub fn view(s: &State) -> El {
	if s.stats.sample_count() == 0 {
		return empty();
	}
	let ticks = s.stats.latest_tick();
	let catalog = s.editor.catalog();
	let facilities = facility_rows(s, catalog);
	let items = item_rows(s, catalog);
	col()
		.key("stats-tab")
		.gap(10.0)
		.grow(1.0)
		.min_h(0.0)
		.child(header(ticks, s.stats.sample_count()))
		.child(filter_row(s))
		.child(facility_section(s, &facilities, ticks))
		.child(item_section(s, &items))
		.child(graph(s))
		.scroll(ScrollSpec::default())
}

fn empty() -> El {
	col()
		.key("stats-tab")
		.gap(8.0)
		.grow(1.0)
		.min_h(0.0)
		.child(ui::heading("Statistics"))
		.child(
			ui::label("Run the simulation to collect stats.")
				.key("stats-empty")
				.wrap_anywhere(),
		)
		.child(
			ui::dim("Press Play in the transport bar under the top bar, or press V to turn Simulate on.")
				.wrap_anywhere(),
		)
}

fn header(ticks: u64, samples: usize) -> El {
	let seconds = ticks as f64 / f64::from(TICKS_PER_SECOND);
	row()
		.key("stats-header")
		.gap(16.0)
		.center_y()
		.child(header_metric("Game time", clock(ticks)))
		.child(header_metric("Elapsed", format!("{seconds:.0} s")))
		.child(header_metric("Samples", samples.to_string()))
}

fn header_metric(name: &str, value: String) -> El {
	col().gap(1.0).child(ui::dim(name)).child(ui::number(value))
}

fn clock(tick: u64) -> String {
	let seconds = tick / u64::from(TICKS_PER_SECOND);
	format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn filter_row(s: &State) -> El {
	let page = &s.shell.stats;
	let chips = [
		(Filter::All, "All", "stats-filter-all"),
		(Filter::Solid, "Solid", "stats-filter-solid"),
		(Filter::Liquid, "Liquid", "stats-filter-liquid"),
		(Filter::Gas, "Gas", "stats-filter-gas"),
	];
	let mut row = row().key("stats-filters").gap(4.0).center_y();
	for (filter, label, key) in chips {
		row = row.child(
			ui::chip(key, label, page.filter == filter)
				.on_press(move |s: &mut State| s.shell.stats.filter = filter),
		);
	}
	let mut row = row.child(ui::spacer());
	if page.query.text.is_empty() {
		row = row.child(ui::dim("All items"));
	}
	row.child(
		ui::framed(
			ui::input(&page.query, "stats-search", "Search items", "Filter items")
				.on_edit(|s: &mut State| &mut s.shell.stats.query),
		)
		.w(180.0)
		.key("stats-search-field"),
	)
}

fn facility_rows(s: &State, catalog: &Catalog) -> Vec<FacilityRow> {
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
	rows
}

fn item_rows(s: &State, catalog: &Catalog) -> Vec<ItemRow> {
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

fn facility_section(s: &State, rows: &[FacilityRow], ticks: u64) -> El {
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
	for row_data in rows {
		table = table.child(facility_row(s, row_data, ticks));
	}
	let mut section = col()
		.key("stats-facilities")
		.gap(4.0)
		.child(ui::heading("Facilities"))
		.child(ui::scroll_list(table, FACILITY_TABLE_H));
	if rows.is_empty() {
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
	let in_avg = average(data.consumed, ticks);
	let out_avg = average(data.produced, ticks);
	row()
		.key(format!("stats-facility-{}", data.id.0))
		.h(34.0)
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

fn item_section(s: &State, rows: &[ItemRow]) -> El {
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

fn graph(s: &State) -> El {
	let Some(item) = s.shell.stats.selected.as_ref() else {
		return col()
			.key("stats-chart-panel")
			.gap(4.0)
			.child(ui::heading("Item over time"))
			.child(ui::dim(
				"Select an item to chart its produced, consumed and surplus rates.",
			));
	};
	let catalog = s.editor.catalog();
	let name = item_name(catalog, item);
	let Some(stat) = s.stats.item(item) else {
		return col()
			.key("stats-chart-panel")
			.gap(4.0)
			.child(ui::heading(name))
			.child(ui::dim("This item has no samples yet."));
	};
	let mut section = col().key("stats-chart-panel").gap(4.0).child(
		row()
			.gap(8.0)
			.center_y()
			.child(ui::heading(name))
			.child(ui::spacer())
			.child(ui::dim(format!("{} samples", stat.history.len()))),
	);
	if stat.history.len() < 2 {
		return section.child(
			ui::dim("Need at least two samples to draw a line; let the simulation run on.")
				.key("stats-chart-empty")
				.wrap_anywhere(),
		);
	}
	let history = stat.history.clone();
	let produced_color = colors().accent;
	let consumed_color = ui::warning();
	let surplus_color = green();
	let produced_values = exponential_average(&history, |point| point.produced, TREND_SECONDS);
	let consumed_values = exponential_average(&history, |point| point.consumed, TREND_SECONDS);
	let surplus_values = exponential_average(&history, |point| point.surplus, TREND_SECONDS);
	let settled_produced = windowed_rate(&history, |point| point.produced, SETTLE_SECONDS);
	let settled_consumed = windowed_rate(&history, |point| point.consumed, SETTLE_SECONDS);
	let settled_surplus = settled_produced - settled_consumed;
	let first = history.first().map_or(0, |point| point.tick);
	let last = history.last().map_or(first, |point| point.tick);
	let span = last.saturating_sub(first).max(1);
	let settled_window = if last / u64::from(TICKS_PER_SECOND) >= SETTLE_SECONDS {
		format!("last {SETTLE_SECONDS} s")
	} else {
		"since Reset".to_owned()
	};
	let hovered = s
		.shell
		.stats
		.hover
		.and_then(|fraction| nearest_index(&history, first, span, fraction));
	let mut low = 0.0_f64;
	let mut high = 0.0_f64;
	for value in produced_values
		.iter()
		.chain(&consumed_values)
		.chain(&surplus_values)
	{
		low = low.min(*value);
		high = high.max(*value);
	}
	low = low.min(settled_surplus);
	high = high.max(settled_surplus);
	if (high - low).abs() < f64::EPSILON {
		high = low + 1.0;
	}
	let zero = colors().line;
	let crosshair = colors().dim.alpha(0.6);
	let readout = match hovered {
		Some(index) => hover_row(
			&history[index],
			&produced_values,
			&consumed_values,
			&surplus_values,
			index,
		),
		None => range_row(low, high),
	};
	section = section
		.child(legend(produced_color, consumed_color, surplus_color))
		.child(settled_row(
			settled_produced,
			settled_consumed,
			settled_surplus,
			&settled_window,
		))
		.child(readout)
		.child(
			canvas_with(move |[w, h], _| {
				let (w, h) = (w.max(1.0), h.max(1.0));
				let width = (w - 2.0 * CHART_PAD_X).max(1.0);
				let height = (h - 2.0 * CHART_PAD_Y).max(1.0);
				let x = |tick: u64| CHART_PAD_X + (tick.saturating_sub(first) as f32 / span as f32) * width;
				let y = |value: f64| CHART_PAD_Y + (1.0 - ((value - low) / (high - low)) as f32) * height;
				let line = |values: &[f64]| -> Vec<[f32; 2]> {
					history
						.iter()
						.zip(values)
						.map(|(point, value)| [x(point.tick), y(*value)])
						.collect()
				};
				let produced = line(&produced_values);
				let consumed = line(&consumed_values);
				let surplus = line(&surplus_values);
				let mut shape = Shape::new();
				let settled_y = y(settled_surplus);
				let settled_color = surplus_color.alpha(0.55);
				let mut dash = CHART_PAD_X;
				while dash < w - CHART_PAD_X {
					let end = (dash + 4.0).min(w - CHART_PAD_X);
					shape = shape.line(
						[dash, settled_y],
						[end, settled_y],
						1.0,
						LineCap::Round,
						settled_color,
					);
					dash += 8.0;
				}
				if low < 0.0 && high > 0.0 {
					shape = shape.line(
						[CHART_PAD_X, y(0.0)],
						[w - CHART_PAD_X, y(0.0)],
						1.0,
						LineCap::Round,
						zero,
					);
				}
				shape = shape
					.stroke(produced, 1.3, produced_color)
					.stroke(consumed, 1.3, consumed_color)
					.stroke(surplus, 1.3, surplus_color);
				if let Some(index) = hovered {
					let hx = x(history[index].tick);
					shape = shape.line(
						[hx, CHART_PAD_Y],
						[hx, h - CHART_PAD_Y],
						1.0,
						LineCap::Round,
						crosshair,
					);
					for (values, color) in [
						(&produced_values, produced_color),
						(&consumed_values, consumed_color),
						(&surplus_values, surplus_color),
					] {
						let hy = y(values[index]);
						shape = shape.rounded_rect([hx - 2.0, hy - 2.0, 4.0, 4.0], 2.0, color);
					}
				}
				shape
			})
			.key("stats-chart")
			.w_full()
			.h(CHART_H)
			.on_pointer_move_local(|s: &mut State, p, _| {
				let width = (p.w - 2.0 * CHART_PAD_X).max(1.0);
				s.shell.stats.hover = Some(((p.x - CHART_PAD_X) / width).clamp(0.0, 1.0));
			})
			.on_hover_change(|s: &mut State, inside, _| {
				if !inside {
					s.shell.stats.hover = None;
				}
			}),
		);
	section
}

/// The average rate per minute over the last `seconds` of sampled history. The rate at a sample
/// describes the interval that ended there, so the run's first sample, always zero, does not drag
/// the estimate down.
fn windowed_rate(history: &[ItemPoint], value: fn(&ItemPoint) -> f64, seconds: u64) -> f64 {
	let Some(last) = history.last() else {
		return 0.0;
	};
	let start = last.tick.saturating_sub(seconds * u64::from(TICKS_PER_SECOND));
	let mut weighted = 0.0;
	let mut elapsed = 0.0;
	for pair in history.windows(2) {
		let (point, next) = (&pair[0], &pair[1]);
		if next.tick <= start {
			continue;
		}
		let from = point.tick.max(start);
		let dt = next.tick.saturating_sub(from) as f64 / f64::from(TICKS_PER_SECOND);
		weighted += value(next) * dt;
		elapsed += dt;
	}
	if elapsed == 0.0 {
		value(last)
	} else {
		weighted / elapsed
	}
}

/// The recent surplus and the two averages it comes from, with a plain reading of it.
fn settled_row(produced: f64, consumed: f64, surplus: f64, window: &str) -> El {
	let color = if surplus > 0.05 {
		green()
	} else if surplus < -0.05 {
		colors().danger
	} else {
		colors().dim
	};
	let reading = if surplus > 0.05 {
		format!("Makes {surplus:.1} more than it uses")
	} else if surplus < -0.05 {
		format!("Uses {:.1} more than it makes", surplus.abs())
	} else {
		"Production matches use".to_owned()
	};
	col()
		.key("stats-chart-settled")
		.gap(1.0)
		.child(
			row()
				.gap(4.0)
				.center_y()
				.child(ui::dim("Settles at"))
				.child(ui::number(signed(surplus)).color(color))
				.child(ui::dim(format!("surplus/min ({window})"))),
		)
		.child(
			ui::dim(format!(
				"{reading} · {produced:.1} made, {consumed:.1} used per minute on average"
			))
			.wrap_anywhere(),
		)
}

fn hover_row(point: &ItemPoint, produced: &[f64], consumed: &[f64], surplus: &[f64], index: usize) -> El {
	let color = if surplus[index] > 0.05 {
		green()
	} else if surplus[index] < -0.05 {
		colors().danger
	} else {
		colors().dim
	};
	row()
		.key("stats-chart-readout")
		.h(16.0)
		.gap(4.0)
		.center_y()
		.child(ui::dim(format!(
			"{} · {:.1} produced · {:.1} consumed ·",
			clock(point.tick),
			produced[index],
			consumed[index]
		)))
		.child(ui::number(signed(surplus[index])).color(color))
		.child(ui::dim(format!("surplus · stock {}", stock_text(point.stock))))
}

fn range_row(low: f64, high: f64) -> El {
	row()
		.key("stats-chart-range")
		.h(16.0)
		.gap(8.0)
		.child(ui::dim(format!("min {low:.1}")))
		.child(ui::spacer())
		.child(ui::dim(format!("max {high:.1}")))
}

/// The sample nearest the chart fraction `fraction` of the way from the first tick to the last.
fn nearest_index(history: &[ItemPoint], first: u64, span: u64, fraction: f32) -> Option<usize> {
	if history.is_empty() {
		return None;
	}
	if history.len() == 1 {
		return Some(0);
	}
	let tick = first + (f64::from(fraction.clamp(0.0, 1.0)) * span as f64).round() as u64;
	let after = history.partition_point(|point| point.tick < tick);
	Some(if after >= history.len() {
		history.len() - 1
	} else if after == 0 {
		0
	} else if history[after].tick - tick < tick - history[after - 1].tick {
		after
	} else {
		after - 1
	})
}

/// Smooths one history value with an exponential average: recent samples weigh most and older ones
/// progressively less. The time constant in seconds keeps the same smoothing when samples are not
/// evenly spaced.
fn exponential_average(history: &[ItemPoint], value: fn(&ItemPoint) -> f64, seconds: f64) -> Vec<f64> {
	let mut smoothed = Vec::with_capacity(history.len());
	let mut previous: Option<(u64, f64)> = None;
	for point in history {
		let current = value(point);
		let estimate = match previous {
			Some((tick, previous)) => {
				let elapsed = point.tick.saturating_sub(tick) as f64 / f64::from(TICKS_PER_SECOND);
				let alpha = 1.0 - (-elapsed / seconds).exp();
				previous + alpha * (current - previous)
			}
			None => current,
		};
		smoothed.push(estimate);
		previous = Some((point.tick, estimate));
	}
	smoothed
}

fn legend(produced: Color, consumed: Color, surplus: Color) -> El {
	row()
		.key("stats-chart-legend")
		.gap(12.0)
		.center_y()
		.child(legend_item("stats-legend-produced", "Produced", produced))
		.child(legend_item("stats-legend-consumed", "Consumed", consumed))
		.child(legend_item("stats-legend-surplus", "Surplus", surplus))
		.child(ui::dim(format!("{TREND_SECONDS:.0} s exponential average")))
}

fn legend_item(key: &str, name: &str, color: Color) -> El {
	row()
		.key(key)
		.gap(4.0)
		.center_y()
		.child(el().w(8.0).h(8.0).radius(2.0).fill(color))
		.child(ui::dim(name))
}

fn green() -> Color {
	oklch(0.74, 0.17, 145.0)
}

fn signed(value: f64) -> String {
	if value.abs() < 0.05 {
		"0.0".to_owned()
	} else if value > 0.0 {
		format!("+{value:.1}")
	} else {
		format!("{value:.1}")
	}
}

fn stock_text(value: f64) -> String {
	if value.fract().abs() < 0.05 {
		format!("{value:.0}")
	} else {
		format!("{value:.1}")
	}
}

fn words(query: &str) -> Vec<String> {
	query.split_whitespace().map(str::to_lowercase).collect()
}

fn matches_words(haystack: &str, words: &[String]) -> bool {
	let haystack = haystack.to_lowercase();
	words.iter().all(|word| haystack.contains(word))
}

#[cfg(test)]
mod tests;
