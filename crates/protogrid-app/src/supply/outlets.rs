// SPDX-License-Identifier: MPL-2.0
//! Depot outlets: the outlet sheet, its ports and the item picker for each port.

use protogrid_core::catalog::{BuildingId, Catalog, Depot, Flow, ItemDef, ItemId, Layer};
use protogrid_core::{Blueprint, FacilityId, SheetId};
use rune::{Color, El, TextEdit, col, row};

use crate::app::State;
use crate::recipes::{building_name, item_kinds, item_name, kind_name, kind_rank};
use crate::sprites::Sprites;
use crate::ui::{self, Icon, colors};

use super::{MATCHES, item_row, matches_words, words};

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

pub(super) fn outlets_section(s: &State, sheets: &[OutletSheet]) -> El {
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

pub(super) fn port_hits<'a>(catalog: &'a Catalog, sprites: &Sprites, query: &str) -> Vec<&'a ItemDef> {
	let words = words(query);
	let mut hits: Vec<&ItemDef> = port_item_defs(catalog)
		.filter(|def| sprites.has_item_icon(&def.id.0))
		.filter(|def| words.is_empty() || matches_words(&format!("{} {}", def.name, def.id.0), &words))
		.collect();
	hits.sort_by(|a, b| (kind_rank(a.kind), &a.name, &a.id).cmp(&(kind_rank(b.kind), &b.name, &b.id)));
	hits.truncate(if words.is_empty() { 40 } else { MATCHES });
	hits
}
