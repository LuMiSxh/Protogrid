// SPDX-License-Identifier: MPL-2.0
//! External supply rates: the rate rows and the editor that sets or resets each rate.

use std::collections::BTreeMap;

use protogrid_core::catalog::{Catalog, ItemId, ItemKind};
use protogrid_core::sim::{DEFAULT_SUPPLY, Supplies};
use rune::{Color, El, TextEdit, col, row};

use crate::app::State;
use crate::recipes::item_name;
use crate::ui::{self, Icon, colors};

use super::{TABLE_H, add_matches, error_text, name_of};

/// One item with a supply and whether its rate is an explicit override.
#[derive(Debug, Clone, PartialEq)]
pub struct SupplyRow {
	pub item: ItemId,
	pub rate: f64,
	pub custom: bool,
}

/// The items with a supply, by name: every extracted solid at the default when defaults apply, plus
/// every explicit rate.
pub fn rate_rows(catalog: &Catalog, supplies: &Supplies) -> Vec<SupplyRow> {
	let mut items: BTreeMap<ItemId, bool> = BTreeMap::new();
	if supplies.defaults {
		for def in catalog.items.values() {
			if def.extracted && def.kind == ItemKind::Solid {
				items.insert(def.id.clone(), false);
			}
		}
	}
	for item in supplies.rates.keys() {
		items.insert(item.clone(), true);
	}
	let mut rows: Vec<SupplyRow> = items
		.into_iter()
		.map(|(item, custom)| SupplyRow {
			rate: supplies.rate(catalog, &item),
			item,
			custom,
		})
		.collect();
	rows.sort_by_key(|row| name_of(catalog, &row.item));
	rows
}

/// The rate a freshly added item starts with: [`DEFAULT_SUPPLY`] for an extracted solid, else zero.
pub fn default_rate(catalog: &Catalog, item: &ItemId) -> f64 {
	match catalog.item(item) {
		Some(def) if def.extracted && def.kind == ItemKind::Solid => DEFAULT_SUPPLY,
		_ => 0.0,
	}
}

pub(super) fn rates_section(s: &State, rows: &[SupplyRow]) -> El {
	let form = &s.shell.supply;
	let table = rows
		.iter()
		.fold(col().key("supply-rate-list").gap(2.0), |list, row| {
			list.child(rate_row(s, row, form.selected.as_ref() == Some(&row.item)))
		});
	let mut section = col()
		.key("supply-rates")
		.gap(6.0)
		.child(ui::heading("Supply rates"))
		.child(
			ui::framed(
				ui::input(
					&form.supply_query,
					"supply-add-search",
					"Search item",
					"Add an item",
				)
				.on_edit(|s: &mut State| &mut s.shell.supply.supply_query),
			)
			.key("supply-add-field"),
		)
		.child(add_matches(s, rows, &form.supply_query.text))
		.child(ui::scroll_list(table, TABLE_H).key("supply-rate-table"));
	if let Some(row) = rows.iter().find(|row| form.selected.as_ref() == Some(&row.item)) {
		section = section.child(selected_editor(s, row));
	}
	section
}

fn rate_row(s: &State, entry: &SupplyRow, selected: bool) -> El {
	let catalog = s.editor.catalog();
	let c = colors();
	let item = entry.item.clone();
	let rate = entry.rate;
	let custom = entry.custom;
	row()
		.key(format!("supply-rate-row-{}", entry.item.0))
		.h(26.0)
		.px(6.0)
		.gap(8.0)
		.center_y()
		.fill(if selected {
			c.accent.alpha(0.10)
		} else {
			Color::TRANSPARENT
		})
		.hover_fill(c.raised)
		.child(ui::icon(&s.sprites, Icon::Item(&entry.item)))
		.child(ui::label(item_name(catalog, &entry.item).to_owned()).grow(1.0))
		.child(ui::number(format!("{}/min", rate_text(rate))))
		.child(ui::dim(if custom { "Custom" } else { "Default" }))
		.on_press(move |s: &mut State| {
			s.shell.supply.selected = Some(item.clone());
			s.shell.supply.rate = TextEdit::new(rate_text(rate));
			s.shell.supply.rate_error = None;
		})
}

fn selected_editor(s: &State, entry: &SupplyRow) -> El {
	let catalog = s.editor.catalog();
	let form = &s.shell.supply;
	let apply_item = entry.item.clone();
	let reset_item = entry.item.clone();
	let mut block = col()
		.key("supply-selected")
		.gap(6.0)
		.child(
			row()
				.gap(8.0)
				.center_y()
				.child(ui::icon(&s.sprites, Icon::Item(&entry.item)))
				.child(ui::label(item_name(catalog, &entry.item).to_owned()).grow(1.0))
				.child(ui::dim(if entry.custom { "Custom" } else { "Default" })),
		)
		.child(
			row()
				.gap(6.0)
				.center_y()
				.child(
					ui::framed(
						ui::input(
							&form.rate,
							"supply-rate-input",
							"Items per minute",
							&rate_text(entry.rate),
						)
						.on_edit(|s: &mut State| &mut s.shell.supply.rate),
					)
					.w(120.0),
				)
				.child(ui::dim("per minute"))
				.child(
					ui::button("supply-rate-apply", "Apply")
						.on_press(move |s: &mut State| apply_rate(s, &apply_item)),
				)
				.child(
					ui::button("supply-rate-reset", "Reset to default")
						.on_press(move |s: &mut State| reset_rate(s, &reset_item)),
				),
		);
	if let Some(error) = &form.rate_error {
		block = block.child(error_text(error));
	}
	block
}

fn apply_rate(s: &mut State, item: &ItemId) {
	let typed = s.shell.supply.rate.text.trim().to_owned();
	match typed.parse::<f64>() {
		Ok(rate) if rate.is_finite() && rate >= 0.0 => {
			s.shell.supply.rate_error = None;
			s.editor.set_supply(item.clone(), Some(rate));
		}
		_ => s.shell.supply.rate_error = Some("Enter a finite, non-negative rate.".to_owned()),
	}
}

fn reset_rate(s: &mut State, item: &ItemId) {
	s.shell.supply.rate_error = None;
	s.editor.set_supply(item.clone(), None);
}

pub(super) fn rate_text(rate: f64) -> String {
	if rate.fract().abs() < f64::EPSILON {
		format!("{rate:.0}")
	} else {
		format!("{rate:.2}")
	}
}
