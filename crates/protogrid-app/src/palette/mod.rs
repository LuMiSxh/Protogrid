// SPDX-License-Identifier: MPL-2.0
//! The palette: the buildings it lists for a search string, grouped by category, and its window.

use std::collections::BTreeMap;

use protogrid_core::catalog::{BuildingDef, BuildingId, Catalog, Category};
use rune::{Drag, El, Tx, col, row};

use crate::app::State;
use crate::input::{Command, Event};
use crate::sprites::Sprites;
use crate::ui::{self, Icon, colors};

pub(crate) const SEARCH: &str = "search";
const ROW_H: f32 = 36.0;
/// The building image in a row, large enough to read the sprite at 2x.
const ROW_ICON: f32 = 24.0;
/// A category heading keeps its own compact height so the rows read as the list's items.
const HEADING_H: f32 = 28.0;

/// The building each digit key arms, from key 1: production first, then the logistics and the
/// power pylon around it. A facility with variants is named by its smallest one.
pub const HOTKEYS: [&str; 9] = [
	"electric_mining_rig",
	"refining_unit_solid",
	"shredding_unit",
	"fitting_unit",
	"moulding_unit",
	"splitter",
	"belt_bridge",
	"converger",
	"electric_pylon",
];

/// The building digit key `slot` (1 to 9) arms.
pub fn hotkey_building(slot: u8) -> Option<BuildingId> {
	let at = usize::from(slot).checked_sub(1)?;
	HOTKEYS.get(at).map(|id| BuildingId((*id).to_owned()))
}

/// The slot of the digit key that arms `building`, from 1.
pub fn slot(building: &BuildingId) -> Option<u8> {
	let at = HOTKEYS.iter().position(|id| *id == building.0)?;
	u8::try_from(at + 1).ok()
}

/// The buildings in the order the palette lists them, grouped by [`Category`]. A facility is named
/// by its canonical id; a variant collapses to the facility's smallest one.
const ORDER: [&str; 60] = [
	"portable_originium_rig",
	"electric_mining_rig",
	"electric_mining_rig_mk_ii",
	"hydro_mining_rig",
	"fluid_pump",
	"acid_resistant_pump_mk_ii",
	"gas_extractor",
	"converger",
	"splitter",
	"belt_bridge",
	"item_control_port",
	"pipe_converger",
	"pipe_splitter",
	"pipe_bridge",
	"pipe_control_port",
	"conduit_inlet",
	"conduit_outlet",
	"conduit_inlet_manifold",
	"conduit_outlet_manifold",
	"depot_loader",
	"depot_unloader",
	"protocol_stash",
	"fluid_tank",
	"gas_tank",
	"rebuilding_supply_port",
	"shredding_unit",
	"refining_unit_solid",
	"moulding_unit",
	"fitting_unit",
	"gearing_unit",
	"packaging_unit",
	"filling_unit",
	"separating_unit",
	"grinding_unit",
	"reactor_crucible",
	"expanded_crucible",
	"purification_unit",
	"waste_treatment_unit",
	"fluid_supply_unit",
	"fluid_gas_transmuting_unit",
	"solid_gas_transmuting_unit",
	"gas_reactor_globe",
	"forge_of_the_sky",
	"gas_dispersing_unit",
	"seed_picking_unit",
	"planting_unit",
	"sprinkler",
	"forge_of_luminance",
	"bipolar_forge_of_luminance",
	"forge_of_equilibrium",
	"electric_pylon",
	"xiranite_pylon",
	"thermal_bank",
	"relay_tower",
	"xiranite_relay",
	"automation_core",
	"sub_pac",
	"depot_bus_port",
	"depot_bus_section",
	"spawner",
];

/// The palette position of a canonical facility id; unknown buildings sort last.
fn rank(id: &BuildingId) -> usize {
	ORDER
		.iter()
		.position(|ordered| *ordered == id.0)
		.unwrap_or(ORDER.len())
}

/// The heading a [`Category`] is listed under.
const fn title(category: Category) -> &'static str {
	match category {
		Category::Production => "Production",
		Category::Extraction => "Extraction",
		Category::Logistics => "Logistics",
		Category::Storage => "Storage",
		Category::Power => "Power",
		Category::Infrastructure => "Infrastructure",
		Category::Simulation => "Simulation",
	}
}

/// The buildings of [`search`] under their categories, which come in display order.
pub fn grouped<'a>(catalog: &'a Catalog, query: &str) -> BTreeMap<Category, Vec<&'a BuildingDef>> {
	search(catalog, query)
		.into_iter()
		.fold(BTreeMap::new(), |mut groups, def| {
			groups.entry(def.category).or_default().push(def);
			groups
		})
}

/// The building the first row of the palette is.
pub fn first_match<'a>(catalog: &'a Catalog, query: &str) -> Option<&'a BuildingDef> {
	grouped(catalog, query).into_values().next()?.into_iter().next()
}

/// One building per facility whose name or id, or any variant's id, contains every word of `query`
/// (any case), in the fixed [`ORDER`]. A facility with variants shows as its smallest variant;
/// buildings the game places only outside a facility are left out.
pub fn search<'a>(catalog: &'a Catalog, query: &str) -> Vec<&'a BuildingDef> {
	let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
	let mut hits: Vec<&BuildingDef> = catalog
		.facilities()
		.filter(|def| !def.outside_only)
		.filter(|def| {
			let ids: Vec<&str> = catalog
				.variants(&def.id)
				.iter()
				.map(|variant| variant.id.0.as_str())
				.collect();
			let haystack = format!("{} {}", def.name, ids.join(" ")).to_lowercase();
			words.iter().all(|word| haystack.contains(word))
		})
		.collect();
	hits.sort_by(|a, b| (rank(&a.id), &a.name, &a.id).cmp(&(rank(&b.id), &b.name, &b.id)));
	hits
}

/// The palette window: the search field, the tool buttons, and the buildings under their categories.
/// The list fills the window, which the shell pins between the top bar and the dock, so no height
/// has to be computed here.
pub fn view(s: &State) -> El {
	let search = ui::framed(
		ui::input(&s.search, SEARCH, "Search buildings", "Search buildings")
			.on_edit(|s: &mut State| &mut s.search)
			.on_submit(|s: &mut State, tx| s.arm_first_match(tx))
			.on_escape(|s: &mut State, tx| s.leave_search(tx)),
	);
	let list = grouped(s.editor.catalog(), &s.search.text).into_iter().fold(
		col().key("palette-list"),
		|list, (category, defs)| {
			let group = defs.into_iter().fold(
				col().key(format!("palette-group-{}", title(category))).child(
					row()
						.h(HEADING_H)
						.px(8.0)
						.center_y()
						.child(ui::heading(title(category))),
				),
				|group, def| group.child(entry(&s.sprites, def)),
			);
			list.child(group)
		},
	);
	col()
		.gap(8.0)
		.grow(1.0)
		.min_h(0.0)
		.child(search)
		.child(ui::scroll_fill(list))
}

/// A building's row: its icon, its name and the digit that arms it. The raw id stays out of sight.
fn entry(sprites: &Sprites, def: &BuildingDef) -> El {
	let c = colors();
	let arm = def.id.clone();
	let dragged = def.id.clone();
	let badge = slot(&def.id).map(|slot| {
		row()
			.w(18.0)
			.h(18.0)
			.center()
			.border(1.0, c.line)
			.child(text_dim(slot))
	});
	row()
		.key(format!("building-{}", def.id.0))
		.h(ROW_H)
		.px(8.0)
		.gap(8.0)
		.center_y()
		.hover_fill(c.raised)
		.child(ui::icon_sized(sprites, Icon::Building(&def.id), ROW_ICON))
		.child(ui::label(def.name.clone()).grow(1.0))
		.children(badge)
		.on_press(move |s: &mut State| {
			s.editor.handle(Event::Command(Command::Arm(arm.clone())));
		})
		.on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
			s.drag_from_palette(dragged.clone(), d, tx);
		})
}

fn text_dim(slot: u8) -> El {
	rune::text(slot.to_string()).font(ui::NUMBER).color(colors().dim)
}

#[cfg(test)]
mod tests;
