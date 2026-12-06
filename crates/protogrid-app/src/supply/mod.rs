// SPDX-License-Identifier: MPL-2.0
//! The Supply tab: the sheet depot switch, external supply rates, depot outlets, Protocol Stash
//! modes and machine priming. Every change goes back through the editor's ops.

mod outlets;
mod priming;
mod rates;
mod stashes;

use std::collections::BTreeSet;

use protogrid_core::FacilityId;
use protogrid_core::catalog::{Catalog, ItemDef, ItemId};
use rune::{El, ScrollSpec, TextEdit, col, row, text};

use crate::app::State;
use crate::recipes::{item_kinds, item_name, kind_name, kind_rank};
use crate::sprites::Sprites;
use crate::ui::{self, Icon, colors};

pub use self::outlets::Outlet;
pub use self::outlets::OutletPort;
pub use self::outlets::OutletSheet;
pub use self::outlets::outlets;
use self::outlets::outlets_section;
pub use self::outlets::port_item_defs;
pub use self::priming::PrimeCandidate;
pub use self::priming::PrimeRow;
pub use self::priming::prime_candidates;
pub use self::priming::prime_rows;
use self::priming::priming_section;
pub use self::rates::SupplyRow;
pub use self::rates::default_rate;
pub use self::rates::rate_rows;
use self::rates::{rate_text, rates_section};
pub use self::stashes::Stash;
pub use self::stashes::stashes;
use self::stashes::stashes_section;

/// The most item or facility matches listed under a search field.
const MATCHES: usize = 6;

/// How tall the supply-rate table is before it scrolls.
const TABLE_H: f32 = 168.0;

/// What the Supply tab keeps between frames: the selected rate row, its field, the open outlet
/// search and the priming editor.
pub struct Form {
	pub(crate) selected: Option<ItemId>,
	pub(crate) rate: TextEdit,
	pub(crate) rate_error: Option<String>,
	pub(crate) supply_query: TextEdit,
	pub(crate) outlet_open: Option<(FacilityId, usize)>,
	pub(crate) outlet_query: TextEdit,
	pub(crate) prime_query: TextEdit,
	pub(crate) prime_facility: Option<FacilityId>,
	pub(crate) prime_item: Option<ItemId>,
	pub(crate) prime_count: TextEdit,
	pub(crate) prime_error: Option<String>,
}

impl Default for Form {
	fn default() -> Form {
		Form {
			selected: None,
			rate: TextEdit::new(""),
			rate_error: None,
			supply_query: TextEdit::new(""),
			outlet_open: None,
			outlet_query: TextEdit::new(""),
			prime_query: TextEdit::new(""),
			prime_facility: None,
			prime_item: None,
			prime_count: TextEdit::new("1"),
			prime_error: None,
		}
	}
}

pub fn view(s: &State) -> El {
	let catalog = s.editor.catalog();
	let sheet_id = s.editor.sheet();
	let (depot, rows, outlet_sheets, stash_list, prime_list, candidates) = {
		let session = s.editor.session();
		let blueprint = session.blueprint();
		(
			blueprint.sheet(sheet_id).is_none_or(|sheet| sheet.depot),
			rate_rows(catalog, &blueprint.scenario().supplies),
			outlets(blueprint, catalog),
			stashes(blueprint, catalog),
			prime_rows(blueprint),
			prime_candidates(blueprint, catalog, &s.sprites),
		)
	};
	col()
		.key("supply-tab")
		.gap(10.0)
		.grow(1.0)
		.min_h(0.0)
		.child(depot_section(depot))
		.child(rates_section(s, &rows))
		.child(outlets_section(s, &outlet_sheets))
		.child(stashes_section(s, &stash_list))
		.child(priming_section(s, &prime_list, &candidates))
		.scroll(ScrollSpec::default())
}

fn depot_section(on: bool) -> El {
	col()
		.key("supply-depot")
		.gap(4.0)
		.child(ui::heading("Sheet depot"))
		.child(
			ui::toggle(
				"supply-sheet-depot",
				if on { "Sheet depot on" } else { "Sheet depot off" },
				on,
			)
			.on_press(move |s: &mut State| s.editor.set_sheet_depot(!on)),
		)
		.child(ui::dim("Read and write this sheet's own depot pool.").wrap_anywhere())
}

fn add_matches(s: &State, rows: &[SupplyRow], query: &str) -> El {
	let catalog = s.editor.catalog();
	let defs = add_hits(catalog, &s.sprites, rows, query);
	let kinds = item_kinds(defs.iter().map(|def| &def.id), catalog);
	let grouped = kinds.len() > 1;
	let mut list = col().key("supply-add-matches");
	let mut current = None;
	for def in defs {
		if grouped && current != Some(def.kind) {
			list = list.child(ui::dim(kind_name(def.kind)).pl(6.0).py(2.0));
			current = Some(def.kind);
		}
		let item = def.id.clone();
		let rate = default_rate(catalog, &item);
		list = list.child(
			item_row(&format!("supply-add-{}", item.0), catalog, &s.sprites, &item).on_press(
				move |s: &mut State| {
					s.editor.set_supply(item.clone(), Some(rate));
					s.shell.supply.selected = Some(item.clone());
					s.shell.supply.rate = TextEdit::new(rate_text(rate));
					s.shell.supply.rate_error = None;
					s.shell.supply.supply_query = TextEdit::new("");
				},
			),
		);
	}
	list
}

fn add_hits<'a>(
	catalog: &'a Catalog,
	sprites: &Sprites,
	rows: &[SupplyRow],
	query: &str,
) -> Vec<&'a ItemDef> {
	let words = words(query);
	if words.is_empty() {
		return Vec::new();
	}
	let existing: BTreeSet<&ItemId> = rows.iter().map(|row| &row.item).collect();
	let mut hits: Vec<&ItemDef> = catalog
		.items
		.values()
		.filter(|def| !existing.contains(&def.id))
		.filter(|def| sprites.has_item_icon(&def.id.0))
		.filter(|def| matches_words(&format!("{} {}", def.name, def.id.0), &words))
		.collect();
	hits.sort_by(|a, b| (kind_rank(a.kind), &a.name, &a.id).cmp(&(kind_rank(b.kind), &b.name, &b.id)));
	hits.truncate(MATCHES);
	hits
}

fn item_row(key: &str, catalog: &Catalog, sprites: &Sprites, item: &ItemId) -> El {
	row()
		.key(key)
		.h(24.0)
		.px(8.0)
		.gap(8.0)
		.center_y()
		.hover_fill(colors().raised)
		.child(ui::icon(sprites, Icon::Item(item)))
		.child(ui::label(item_name(catalog, item).to_owned()).grow(1.0))
}

fn error_text(message: &str) -> El {
	text(message.to_owned())
		.font(ui::LABEL)
		.color(colors().danger)
		.wrap_anywhere()
}

fn name_of(catalog: &Catalog, item: &ItemId) -> String {
	catalog
		.item(item)
		.map_or_else(|| item.0.clone(), |def| def.name.clone())
		.to_lowercase()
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
