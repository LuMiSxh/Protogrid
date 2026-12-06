// SPDX-License-Identifier: MPL-2.0
//! Machine priming: the primed rows and the candidate picker for each machine.

use protogrid_core::catalog::{BuildingId, Catalog, ItemId};
use protogrid_core::sim::Prime;
use protogrid_core::{Blueprint, FacilityId, SheetId};
use rune::{El, TextEdit, col, row};

use crate::app::State;
use crate::recipes::{building_name, item_name};
use crate::sprites::Sprites;
use crate::ui::{self, Icon, colors};

use super::{MATCHES, error_text, matches_words, words};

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

pub(super) fn priming_section(s: &State, primes: &[PrimeRow], candidates: &[PrimeCandidate]) -> El {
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
