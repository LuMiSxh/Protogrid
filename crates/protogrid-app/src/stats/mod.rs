// SPDX-License-Identifier: MPL-2.0
//! The Stats tab: what the tick simulation has made, taken and stored since its last Reset.
//! [`Cache`] samples a running [`TickState`] at most once a game second into a full-run history;
//! [`Page`] is the tab's own selection, filter and search, and [`view`] draws both.

mod graph;
mod history;
mod rows;

use protogrid_core::catalog::{ItemId, ItemKind};
use protogrid_core::sim::TICKS_PER_SECOND;
use rune::{Color, El, ScrollSpec, TextEdit, col, oklch, row};

use crate::app::State;
use crate::ui::{self};

use self::graph::graph;
pub use self::history::Cache;
pub use self::history::FacilityStat;
pub use self::history::ItemPoint;
pub use self::history::ItemStat;
use self::rows::{facility_rows, facility_section, item_rows, item_section};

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
