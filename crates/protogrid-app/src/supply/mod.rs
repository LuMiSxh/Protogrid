// SPDX-License-Identifier: MPL-2.0
//! The Supply tab: the sheet depot switch, external supply rates, depot outlets, Protocol Stash
//! modes and machine priming. Every change goes back through the editor's ops.

use std::collections::{BTreeMap, BTreeSet};

use protogrid_core::catalog::{BuildingId, Catalog, Depot, Flow, ItemDef, ItemId, ItemKind, Layer, Storage};
use protogrid_core::sim::{DEFAULT_SUPPLY, Prime, Supplies};
use protogrid_core::{Blueprint, FacilityId, SheetId, StorageMode};
use rune::{Color, El, ScrollSpec, TextEdit, col, row, text};

use crate::app::State;
use crate::recipes::{building_name, item_kinds, item_name, kind_name, kind_rank};
use crate::sprites::Sprites;
use crate::ui::{self, Icon, colors};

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

/// One grant of an output port: its index and the item it delivers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutletPort {
	pub port: usize,
	pub item: Option<ItemId>,
}

/// A PAC, Sub-PAC or Depot Unloader and the output ports it owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outlet {
	pub facility: FacilityId,
	pub building: BuildingId,
	pub ports: Vec<OutletPort>,
}

/// One sheet's depot outlets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutletSheet {
	pub sheet: SheetId,
	pub name: String,
	pub outlets: Vec<Outlet>,
}

/// Every PAC, Sub-PAC and Depot Unloader on the blueprint, grouped by sheet, with the item each belt
/// output delivers.
pub fn outlets(blueprint: &Blueprint, catalog: &Catalog) -> Vec<OutletSheet> {
	blueprint
		.sheets()
		.iter()
		.filter_map(|(&sheet_id, sheet)| {
			let outlets: Vec<Outlet> = sheet
				.facilities
				.iter()
				.filter_map(|(&facility, placed)| {
					let def = catalog.building(&placed.building)?;
					if !matches!(def.depot, Some(Depot::Store | Depot::Unloader)) {
						return None;
					}
					let ports: Vec<OutletPort> = def
						.ports
						.iter()
						.enumerate()
						.filter(|(_, port)| port.flow == Flow::Output && port.layer == Layer::Belt)
						.map(|(port, _)| OutletPort {
							port,
							item: placed
								.settings
								.port_items
								.get(&port)
								.cloned()
								.or_else(|| placed.settings.item.clone()),
						})
						.collect();
					(!ports.is_empty()).then(|| Outlet {
						facility,
						building: def.id.clone(),
						ports,
					})
				})
				.collect();
			(!outlets.is_empty()).then(|| OutletSheet {
				sheet: sheet_id,
				name: sheet.name.clone(),
				outlets,
			})
		})
		.collect()
}

/// A Protocol Stash on the blueprint and how it handles its contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
	pub facility: FacilityId,
	pub building: BuildingId,
	pub sheet: SheetId,
	pub sheet_name: String,
	pub mode: StorageMode,
}

pub fn stashes(blueprint: &Blueprint, catalog: &Catalog) -> Vec<Stash> {
	let mut found = Vec::new();
	for (&sheet, placed_sheet) in blueprint.sheets().iter() {
		for (&facility, placed) in &placed_sheet.facilities {
			let Some(def) = catalog.building(&placed.building) else {
				continue;
			};
			if def.storage != Some(Storage::Protocol) {
				continue;
			}
			found.push(Stash {
				facility,
				building: def.id.clone(),
				sheet,
				sheet_name: placed_sheet.name.clone(),
				mode: placed.settings.storage_mode,
			});
		}
	}
	found.sort_by_key(|stash| (stash.sheet, stash.facility));
	found
}

/// A machine with a starting prime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimeRow {
	pub facility: FacilityId,
	pub building: BuildingId,
	pub sheet: SheetId,
	pub sheet_name: String,
	pub item: ItemId,
	pub count: u32,
}

pub fn prime_rows(blueprint: &Blueprint) -> Vec<PrimeRow> {
	let mut rows: Vec<PrimeRow> = blueprint
		.scenario()
		.primes
		.iter()
		.filter_map(|(&facility, prime)| {
			let (sheet, placed) = blueprint.facility(facility)?;
			Some(PrimeRow {
				facility,
				building: placed.building.clone(),
				sheet,
				sheet_name: blueprint.sheet(sheet)?.name.clone(),
				item: prime.item.clone(),
				count: prime.count,
			})
		})
		.collect();
	rows.sort_by_key(|row| (row.sheet, row.facility));
	rows
}

/// A placed facility that runs a recipe taking at least one item, with those inputs in recipe order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrimeCandidate {
	pub facility: FacilityId,
	pub building: BuildingId,
	pub sheet: SheetId,
	pub sheet_name: String,
	pub inputs: Vec<ItemId>,
}

pub fn prime_candidates(blueprint: &Blueprint, catalog: &Catalog, sprites: &Sprites) -> Vec<PrimeCandidate> {
	let mut found = Vec::new();
	for (&sheet, placed_sheet) in blueprint.sheets().iter() {
		for (&facility, placed) in &placed_sheet.facilities {
			let mut inputs: Vec<ItemId> = Vec::new();
			for recipe in placed.recipes().filter_map(|id| catalog.recipe(id)) {
				for stack in &recipe.inputs {
					if sprites.has_item_icon(&stack.item.0) && !inputs.contains(&stack.item) {
						inputs.push(stack.item.clone());
					}
				}
			}
			if inputs.is_empty() {
				continue;
			}
			found.push(PrimeCandidate {
				facility,
				building: placed.building.clone(),
				sheet,
				sheet_name: placed_sheet.name.clone(),
				inputs,
			});
		}
	}
	found.sort_by_key(|candidate| (candidate.sheet, candidate.facility));
	found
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

fn rates_section(s: &State, rows: &[SupplyRow]) -> El {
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

fn outlets_section(s: &State, sheets: &[OutletSheet]) -> El {
	let mut section = col()
		.key("supply-outlets")
		.gap(6.0)
		.child(ui::heading("Depot outlets"));
	if sheets.is_empty() {
		return section.child(ui::dim("No PAC, Sub-PAC or Depot Unloader placed."));
	}
	for group in sheets {
		section = section.child(ui::dim(group.name.clone()));
		for outlet in &group.outlets {
			let catalog = s.editor.catalog();
			section = section.child(
				row()
					.key(format!("outlet-{}", outlet.facility.0))
					.h(24.0)
					.gap(8.0)
					.center_y()
					.child(ui::icon(&s.sprites, Icon::Building(&outlet.building)))
					.child(ui::label(building_name(catalog, &outlet.building).to_owned())),
			);
			for port in &outlet.ports {
				section = section.child(outlet_port_row(s, outlet.facility, port));
				if s.shell.supply.outlet_open == Some((outlet.facility, port.port)) {
					section = section.child(outlet_picker(s, outlet.facility, port.port));
				}
			}
		}
	}
	section
}

fn outlet_port_row(s: &State, facility: FacilityId, port: &OutletPort) -> El {
	let catalog = s.editor.catalog();
	let c = colors();
	let open = s.shell.supply.outlet_open == Some((facility, port.port));
	let index = port.port;
	let label = port.item.as_ref().map_or_else(
		|| "No item".to_owned(),
		|item| item_name(catalog, item).to_owned(),
	);
	row()
		.key(format!("outlet-port-{}-{}", facility.0, index))
		.h(24.0)
		.px(6.0)
		.gap(8.0)
		.center_y()
		.fill(if open {
			c.accent.alpha(0.10)
		} else {
			Color::TRANSPARENT
		})
		.hover_fill(c.raised)
		.child(ui::dim(format!("Belt out {}", index + 1)))
		.children(
			port.item
				.as_ref()
				.map(|item| ui::icon(&s.sprites, Icon::Item(item))),
		)
		.child(ui::label(label).grow(1.0))
		.on_press(move |s: &mut State| {
			s.shell.supply.outlet_open = Some((facility, index));
			s.shell.supply.outlet_query = TextEdit::new("");
		})
}

fn outlet_picker(s: &State, facility: FacilityId, port: usize) -> El {
	let catalog = s.editor.catalog();
	let form = &s.shell.supply;
	let defs = port_hits(catalog, &s.sprites, &form.outlet_query.text);
	let kinds = item_kinds(defs.iter().map(|def| &def.id), catalog);
	let grouped = kinds.len() > 1;
	let mut list = col().key("outlet-matches");
	let mut current = None;
	for def in defs {
		if grouped && current != Some(def.kind) {
			list = list.child(ui::dim(kind_name(def.kind)).pl(6.0).py(2.0));
			current = Some(def.kind);
		}
		let item = def.id.clone();
		list = list.child(
			item_row(&format!("outlet-pick-{}", item.0), catalog, &s.sprites, &item).on_press(
				move |s: &mut State| {
					s.editor.set_port_item(facility, port, Some(item.clone()));
					s.shell.supply.outlet_open = None;
					s.shell.supply.outlet_query = TextEdit::new("");
				},
			),
		);
	}
	col()
		.key(format!("outlet-search-{}-{}", facility.0, port))
		.gap(4.0)
		.pl(8.0)
		.child(
			ui::framed(
				ui::input(
					&form.outlet_query,
					"outlet-search",
					"Search item",
					"Assign an item",
				)
				.on_edit(|s: &mut State| &mut s.shell.supply.outlet_query),
			)
			.key("outlet-search-field"),
		)
		.child(ui::scroll_list(list, 160.0))
}

/// The items a depot output port can deliver: belt-borne goods, not buildings.
pub fn port_item_defs(catalog: &Catalog) -> impl Iterator<Item = &ItemDef> {
	catalog
		.items
		.values()
		.filter(|def| Layer::Belt.carries(def.kind) && !def.placeable)
}

fn port_hits<'a>(catalog: &'a Catalog, sprites: &Sprites, query: &str) -> Vec<&'a ItemDef> {
	let words = words(query);
	let mut hits: Vec<&ItemDef> = port_item_defs(catalog)
		.filter(|def| sprites.has_item_icon(&def.id.0))
		.filter(|def| words.is_empty() || matches_words(&format!("{} {}", def.name, def.id.0), &words))
		.collect();
	hits.sort_by(|a, b| (kind_rank(a.kind), &a.name, &a.id).cmp(&(kind_rank(b.kind), &b.name, &b.id)));
	hits.truncate(if words.is_empty() { 40 } else { MATCHES });
	hits
}

fn stashes_section(s: &State, stashes: &[Stash]) -> El {
	let mut section = col()
		.key("supply-stashes")
		.gap(6.0)
		.child(ui::heading("Protocol Stashes"));
	if stashes.is_empty() {
		return section.child(ui::dim("No Protocol Stash placed."));
	}
	let catalog = s.editor.catalog();
	for stash in stashes {
		let facility = stash.facility;
		let remote = stash.mode.is_remote();
		let note = if remote {
			"6 slots · flushes every 15 s"
		} else {
			"6 slots · local only"
		};
		let mode_key = format!("stash-mode-{}", facility.0);
		let remote_key = format!("stash-remote-{}", facility.0);
		let local_key = format!("stash-local-{}", facility.0);
		section = section.child(
			col()
				.key(format!("stash-{}", facility.0))
				.gap(3.0)
				.child(
					row()
						.gap(8.0)
						.center_y()
						.child(ui::icon(&s.sprites, Icon::Building(&stash.building)))
						.child(ui::label(building_name(catalog, &stash.building).to_owned()))
						.child(ui::spacer())
						.child(ui::dim(stash.sheet_name.clone())),
				)
				.child(ui::segmented(
					&mode_key,
					[
						ui::chip(&remote_key, "Remote", remote).on_press(move |s: &mut State| {
							s.editor.set_storage_mode(facility, StorageMode::Remote);
						}),
						ui::chip(&local_key, "Local", !remote).on_press(move |s: &mut State| {
							s.editor.set_storage_mode(facility, StorageMode::Local);
						}),
					],
				))
				.child(ui::dim(note)),
		);
	}
	section
}

fn priming_section(s: &State, primes: &[PrimeRow], candidates: &[PrimeCandidate]) -> El {
	let catalog = s.editor.catalog();
	let mut section = col().key("supply-priming").gap(6.0).child(ui::heading("Priming"));
	if primes.is_empty() {
		section = section.child(ui::dim("No machines are primed."));
	}
	for prime in primes {
		let facility = prime.facility;
		let remove_key = format!("prime-remove-{}", facility.0);
		section = section.child(
			row()
				.key(format!("prime-{}", facility.0))
				.h(24.0)
				.gap(8.0)
				.center_y()
				.child(ui::icon(&s.sprites, Icon::Item(&prime.item)))
				.child(ui::label(item_name(catalog, &prime.item).to_owned()))
				.child(ui::number(format!("{}x", prime.count)))
				.child(ui::spacer())
				.child(ui::dim(prime.sheet_name.clone()))
				.child(
					ui::button(&remove_key, "Remove")
						.on_press(move |s: &mut State| s.editor.set_prime(facility, None)),
				),
		);
	}
	section = section.child(
		ui::framed(
			ui::input(
				&s.shell.supply.prime_query,
				"prime-search",
				"Search facilities",
				"Add a machine to prime",
			)
			.on_edit(|s: &mut State| &mut s.shell.supply.prime_query),
		)
		.key("prime-search-field"),
	);
	section = section.child(prime_matches(s, candidates, &s.shell.supply.prime_query.text));
	if let Some(candidate) = s
		.shell
		.supply
		.prime_facility
		.and_then(|facility| candidates.iter().find(|candidate| candidate.facility == facility))
	{
		section = section.child(prime_editor(s, candidate));
	}
	section
}

fn prime_matches(s: &State, candidates: &[PrimeCandidate], query: &str) -> El {
	let catalog = s.editor.catalog();
	prime_hits(candidates, catalog, query)
		.into_iter()
		.fold(col().key("prime-matches"), |list, candidate| {
			let facility = candidate.facility;
			let first = candidate.inputs.first().cloned();
			list.child(
				row()
					.key(format!("prime-add-{}", facility.0))
					.h(24.0)
					.px(6.0)
					.gap(8.0)
					.center_y()
					.hover_fill(colors().raised)
					.child(ui::icon(&s.sprites, Icon::Building(&candidate.building)))
					.child(ui::label(building_name(catalog, &candidate.building).to_owned()).grow(1.0))
					.child(ui::dim(candidate.sheet_name.clone()))
					.on_press(move |s: &mut State| {
						s.shell.supply.prime_facility = Some(facility);
						s.shell.supply.prime_item = first.clone();
						s.shell.supply.prime_count = TextEdit::new("1");
						s.shell.supply.prime_query = TextEdit::new("");
						s.shell.supply.prime_error = None;
					}),
			)
		})
}

fn prime_hits<'a>(
	candidates: &'a [PrimeCandidate],
	catalog: &Catalog,
	query: &str,
) -> Vec<&'a PrimeCandidate> {
	let words = words(query);
	if words.is_empty() {
		return Vec::new();
	}
	let mut hits: Vec<&PrimeCandidate> = candidates
		.iter()
		.filter(|candidate| {
			let inputs: Vec<&str> = candidate
				.inputs
				.iter()
				.map(|item| item_name(catalog, item))
				.collect();
			let haystack = format!(
				"{} {} {}",
				building_name(catalog, &candidate.building),
				candidate.sheet_name,
				inputs.join(" ")
			);
			matches_words(&haystack, &words)
		})
		.collect();
	hits.truncate(MATCHES);
	hits
}

fn prime_editor(s: &State, candidate: &PrimeCandidate) -> El {
	let catalog = s.editor.catalog();
	let form = &s.shell.supply;
	let chips = candidate
		.inputs
		.iter()
		.fold(row().gap(4.0).flex_wrap(), |chips, item| {
			let chosen = form.prime_item.as_ref() == Some(item);
			let picked = item.clone();
			chips.child(
				ui::chip(
					&format!("prime-item-{}", item.0),
					item_name(catalog, item),
					chosen,
				)
				.on_press(move |s: &mut State| s.shell.supply.prime_item = Some(picked.clone())),
			)
		});
	let mut block = col()
		.key("prime-editor")
		.gap(4.0)
		.child(
			ui::dim(format!(
				"Prime {} on {}",
				building_name(catalog, &candidate.building),
				candidate.sheet_name
			))
			.wrap_anywhere(),
		)
		.child(chips)
		.child(
			row()
				.gap(6.0)
				.center_y()
				.child(
					ui::framed(
						ui::input(&form.prime_count, "prime-count", "Count", "1")
							.on_edit(|s: &mut State| &mut s.shell.supply.prime_count),
					)
					.w(88.0),
				)
				.child(ui::dim("items"))
				.child(ui::button("prime-apply", "Apply").on_press(apply_prime)),
		);
	if let Some(error) = &form.prime_error {
		block = block.child(error_text(error));
	}
	block
}

fn apply_prime(s: &mut State) {
	let Some(facility) = s.shell.supply.prime_facility else {
		return;
	};
	let Some(item) = s.shell.supply.prime_item.clone() else {
		s.shell.supply.prime_error = Some("Pick an input item.".to_owned());
		return;
	};
	let typed = s.shell.supply.prime_count.text.trim().to_owned();
	match typed.parse::<u32>() {
		Ok(count) if count > 0 => {
			s.shell.supply.prime_error = None;
			s.editor.set_prime(facility, Some(Prime { item, count }));
			s.shell.supply.prime_facility = None;
		}
		_ => {
			s.shell.supply.prime_error = Some("Enter a whole count above zero.".to_owned());
		}
	}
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

fn rate_text(rate: f64) -> String {
	if rate.fract().abs() < f64::EPSILON {
		format!("{rate:.0}")
	} else {
		format!("{rate:.2}")
	}
}

#[cfg(test)]
mod tests;
