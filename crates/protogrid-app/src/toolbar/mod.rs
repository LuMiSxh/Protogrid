// SPDX-License-Identifier: MPL-2.0
//! The facility toolbar, the one card for the selected facility: a compact row with its type, recipe,
//! the item and flow limit of a control port, rotate and delete, and an expand toggle that adds what
//! it takes in and puts out per minute. It floats above the facility, or below it when there is no
//! room above. [`toolbar`] reads the editor; [`view`] draws the result, in world units so it follows
//! the facility when the sheet pans.

mod card;

use protogrid_core::calc::{Rates, sheet_throughput};
use protogrid_core::catalog::{
	BuildingDef, BuildingId, Catalog, Depot, Flow, FormationKind, ItemId, Layer, RecipeDef, RecipeId,
	Side as Face, Size, Storage,
};
use protogrid_core::{Facility, FacilityId, Scenario, Settings, StorageMode};
use rune::{El, TextEdit, Tx, col, el, row};

use crate::app::State;
use crate::camera::{Camera, WORLD, WorldRect, rect_world};
use crate::editor::Editor;
use crate::input::{Command, Event};
use crate::recipes::{self, item_name};
use crate::sim::{self, Tone};
use crate::sprites::Sprites;
use crate::supply::port_item_defs;
use crate::ui::{self, Icon, colors};

/// The compact row's height in screen points.
const HEIGHT: f32 = 30.0;
/// Screen points between the card and the facility.
const GAP: f32 = 8.0;
/// The least the card keeps from either side of the pane in screen points, the margin the windows keep too.
const MARGIN: f32 = 12.0;
/// A one-pixel rule between the card's parts, in screen points.
const SEPARATOR: f32 = 1.0;
/// The padding above and below the details, in screen points.
const DETAILS_PADDING: f32 = 16.0;
/// One text line of the details with its gap, in screen points.
const LINE: f32 = 20.0;
/// A row of rate buttons in the Simulate section, in screen points.
const ROW: f32 = 26.0;
/// How much a rate button changes a source's rate, per minute.
const RATE_STEP: f64 = 5.0;
/// The card's width in screen points, so it can be centred over the facility.
const WIDTH: f32 = 440.0;
/// The most height the recipe and item lists take in screen points; they scroll.
const LIST_H: f32 = 220.0;
/// The least height a list shrinks to when the details take room.
const MIN_LIST_H: f32 = 96.0;
/// One row of a picker list and the gap around it, in screen points.
const LIST_ROW_H: f32 = 30.0;
/// The tallest the card grows in screen points; a list gives way before it does.
const MAX_H: f32 = 360.0;
/// The item search field above an open item list, in screen points.
const FIELD_H: f32 = 28.0;

/// One item and how many of it a facility moves per minute.
#[derive(Debug, Clone, PartialEq)]
pub struct Amount {
	pub item: ItemId,
	pub name: String,
	pub per_minute: f64,
}

/// A variant of the facility, and what the type slot calls it.
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
	pub building: BuildingId,
	pub label: String,
}

/// What the toolbar shows for the selected facility.
#[derive(Debug, Clone, PartialEq)]
pub struct Toolbar {
	pub facility: FacilityId,
	/// The facility's footprint in world units.
	pub rect: WorldRect,
	/// The sheet pane's size in screen points, which keeps the card inside it.
	pub pane: [f32; 2],
	/// The building's name.
	pub kind: String,
	pub size: Size,
	pub draw: u32,
	pub supply: u32,
	/// The placed building and its siblings the type slot switches between; empty without variants.
	pub building: BuildingId,
	pub variants: Vec<Variant>,
	/// Every recipe the facility may run, in id order; empty for a building without recipes.
	pub recipes: Vec<RecipeId>,
	pub recipe: Option<RecipeId>,
	/// Further cache-slot recipes beside the primary one.
	pub extra_recipes: Vec<RecipeId>,
	/// How many recipes this building can host at once.
	pub max_recipes: u8,
	pub recipe_picker_open: bool,
	/// Whether the open recipe picker adds an extra recipe instead of replacing the primary one.
	pub recipe_picker_extra: bool,
	/// What the recipe takes in and puts out per minute; both empty without a recipe.
	pub inputs: Vec<Amount>,
	pub outputs: Vec<Amount>,
	/// A control port's item and limit, or a source's item.
	pub control: Option<Control>,
	/// A Gas Dispersing Unit's chosen environment, in any mode.
	pub environment: Option<EnvironmentCard>,
	/// A forge of luminance's array slots; empty for every other building.
	pub formation: Option<FormationCard>,
	/// A Protocol Stash's local or remote mode.
	pub storage: Option<StorageCard>,
	/// A PAC's output ports and the item each delivers.
	pub outlets: Option<OutletCard>,
	/// Simulate mode's view of the facility; `None` while the mode is off.
	pub sim: Option<SimCard>,
}

/// The belt output ports of a Depot Store, each with its own delivered item.
#[derive(Debug, Clone, PartialEq)]
pub struct OutletCard {
	pub ports: Vec<OutletRow>,
	/// The items a port can be set to, by name.
	pub items: Vec<(ItemId, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutletRow {
	/// The port's index on the building.
	pub port: usize,
	pub item: Option<ItemId>,
	pub picker_open: bool,
}

/// A Protocol Stash's storage mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageCard {
	pub mode: StorageMode,
}

/// What the card adds in Simulate mode: the facility's status and, for a source, its rate.
#[derive(Debug, Clone, PartialEq)]
pub struct SimCard {
	pub tone: Tone,
	pub line: String,
	/// In the tick simulation: the craft's progress and the buffers, one line each.
	pub details: Vec<String>,
	/// Only a building that can source has a rate.
	pub delivery: Option<Delivery>,
	/// The seed item a machine holds when a fresh run starts, if it runs a recipe.
	pub prime: Option<PrimeCard>,
	/// The active environment covering this facility, by gas name.
	pub covered_by: Option<String>,
}

/// A primed start: the item and how many of it, and the picker that changes it.
#[derive(Debug, Clone, PartialEq)]
pub struct PrimeCard {
	pub item: Option<ItemId>,
	pub count: u32,
	pub picker_open: bool,
	/// The recipe inputs a machine can be primed with, by name.
	pub items: Vec<(ItemId, String)>,
}

/// A Gas Dispersing Unit's chosen environment, and the picker that changes it.
#[derive(Debug, Clone, PartialEq)]
pub struct EnvironmentCard {
	pub gas: Option<ItemId>,
	pub picker_open: bool,
	/// The gases the unit accepts, by name.
	pub gases: Vec<(ItemId, String)>,
}

/// A forge of luminance's array slots, one row each, with the picker of any open slot.
#[derive(Debug, Clone, PartialEq)]
pub struct FormationCard {
	pub slots: Vec<FormationSlot>,
}

/// One array slot: its side after the facility's rotation, its kind, and whether its picker is open.
#[derive(Debug, Clone, PartialEq)]
pub struct FormationSlot {
	pub slot: u8,
	pub side: &'static str,
	pub kind: FormationKind,
	pub picker_open: bool,
}

/// How a source gets its rate.
#[derive(Debug, Clone, PartialEq)]
pub enum Delivery {
	/// It has no item yet, so a rate means nothing.
	NoItem,
	/// Its game data gives the rate, per minute.
	Data(f64),
	/// The scenario gives it, up to `cap`; `None` is not set.
	Set { per_minute: Option<f64>, cap: f64 },
}

/// The item setting of a control port or a source, and a control port's flow limits.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
	pub settings: Settings,
	/// The name of the item set, or its id when the catalog has no name.
	pub item_name: Option<String>,
	/// The items it can be set to, by name.
	pub items: Vec<(ItemId, String)>,
	pub item_picker_open: bool,
	/// The flow limits a control port can be set to, per minute; empty for a source.
	pub limits: Vec<u8>,
}

impl Control {
	fn is_source(&self) -> bool {
		self.limits.is_empty()
	}
}

impl Toolbar {
	/// The recipes the facility hosts now: the primary and any extras.
	fn hosted_recipes(&self) -> usize {
		usize::from(self.recipe.is_some()) + self.extra_recipes.len()
	}

	/// Whether any searchable item list is open under the card.
	fn item_picker_open(&self) -> bool {
		self.control
			.as_ref()
			.is_some_and(|control| control.item_picker_open)
			|| self.open_outlet().is_some()
			|| self
				.environment
				.as_ref()
				.is_some_and(|environment| environment.picker_open)
			|| self
				.sim
				.as_ref()
				.is_some_and(|sim| sim.prime.as_ref().is_some_and(|prime| prime.picker_open))
	}

	/// The output port whose item list is open, if any.
	fn open_outlet(&self) -> Option<&OutletRow> {
		self.outlets.as_ref()?.ports.iter().find(|row| row.picker_open)
	}

	/// The rows the one open list draws, so a short list does not leave a well of empty card.
	fn list_rows(&self, catalog: &Catalog, sprites: &Sprites) -> usize {
		if self.recipe_picker_open {
			return self.recipes.len() + usize::from(!self.recipe_picker_extra);
		}
		if let Some(control) = self.control.as_ref().filter(|control| control.item_picker_open) {
			return item_rows(&control.items, catalog, sprites);
		}
		if let Some(outlets) = self.outlets.as_ref().filter(|_| self.open_outlet().is_some()) {
			return item_rows(&outlets.items, catalog, sprites);
		}
		if let Some(environment) = self
			.environment
			.as_ref()
			.filter(|environment| environment.picker_open)
		{
			return item_rows(&environment.gases, catalog, sprites);
		}
		if let Some(prime) = self
			.sim
			.as_ref()
			.and_then(|sim| sim.prime.as_ref())
			.filter(|prime| prime.picker_open)
		{
			return item_rows(&prime.items, catalog, sprites);
		}
		0
	}
}

/// The rows an item picker draws: the clear row, every item the sprite set has an icon for, and one
/// heading per kind when the list spans more than one.
fn item_rows(items: &[(ItemId, String)], catalog: &Catalog, sprites: &Sprites) -> usize {
	let ids: Vec<&ItemId> = items
		.iter()
		.map(|(id, _)| id)
		.filter(|id| sprites.has_item_icon(&id.0))
		.collect();
	let kinds = recipes::item_kinds(ids.iter().copied(), catalog);
	let headings = if kinds.len() > 1 { kinds.len() } else { 0 };
	ids.len() + 1 + headings
}

#[cfg(test)]
pub(crate) use card::card_left;
pub use card::view;
pub use card::{Side, placement};

/// The toolbar of the single selected facility; `None` when no facility or several are selected.
pub fn toolbar(editor: &Editor) -> Option<Toolbar> {
	let facility = editor.single_facility()?;
	let session = editor.session();
	let sheet = session.blueprint().sheet(editor.sheet_id())?;
	let placed = sheet.facilities.get(&facility)?.clone();
	let catalog = editor.catalog();
	let def = catalog.building(&placed.building)?;
	let rect = editor.scene().get(facility)?.rect;
	let rate = sheet_throughput(sheet, catalog)
		.facilities
		.into_iter()
		.find(|rate| rate.facility == facility);
	let control = (!def.item_layers(catalog).is_empty()).then(|| Control {
		item_name: placed
			.settings
			.item
			.as_ref()
			.map(|item| item_name(catalog, item).to_owned()),
		items: catalog
			.settable_items(def)
			.into_iter()
			.map(|item| (item.id.clone(), item.name.clone()))
			.collect(),
		item_picker_open: editor.item_picker_open(),
		limits: def
			.control_layer()
			.map_or_default(|layer| layer.limits().collect()),
		settings: placed.settings.clone(),
	});
	let storage = (def.storage == Some(Storage::Protocol)).then_some(StorageCard {
		mode: placed.settings.storage_mode,
	});
	let outlets = (def.depot == Some(Depot::Store)).then(|| {
		let open = editor.port_item_picker();
		let mut items: Vec<(ItemId, String)> = port_item_defs(catalog)
			.map(|item| (item.id.clone(), item.name.clone()))
			.collect();
		items.sort_by(|a, b| (&a.1, &a.0).cmp(&(&b.1, &b.0)));
		OutletCard {
			ports: def
				.ports
				.iter()
				.enumerate()
				.filter(|(_, port)| port.flow == Flow::Output && port.layer == Layer::Belt)
				.map(|(port, _)| OutletRow {
					port,
					item: placed.settings.port_items.get(&port).cloned(),
					picker_open: open == Some((facility, port)),
				})
				.collect(),
			items,
		}
	});
	let environment = def.environment.as_ref().map(|spec| EnvironmentCard {
		gas: placed.settings.environment.clone(),
		picker_open: editor.environment_picker() == Some(facility),
		gases: spec
			.gases
			.iter()
			.map(|gas| (gas.clone(), item_name(catalog, gas).to_owned()))
			.collect(),
	});
	let formation = def.formation_slots.as_ref().map(|slots| FormationCard {
		slots: slots
			.iter()
			.enumerate()
			.map(|(slot, &side)| {
				let slot = u8::try_from(slot).unwrap_or(u8::MAX);
				FormationSlot {
					slot,
					side: side_name(placed.rotation.side(side)),
					kind: protogrid_core::formation::slot_kind(&placed, slot),
					picker_open: editor.formation_picker() == Some((facility, slot)),
				}
			})
			.collect(),
	});
	Some(Toolbar {
		facility,
		rect: rect_world(rect),
		pane: editor.viewport(),
		kind: def.name.clone(),
		size: def.size,
		draw: def.power_draw,
		supply: def.power_supply,
		building: def.id.clone(),
		variants: variants(catalog, def),
		recipes: catalog.recipes_for(def).map(|recipe| recipe.id.clone()).collect(),
		recipe: placed.recipe.clone(),
		extra_recipes: placed.extra_recipes.clone(),
		max_recipes: def.max_recipes(),
		recipe_picker_open: editor.recipe_picker_open(),
		recipe_picker_extra: editor.recipe_picker_extra(),
		inputs: rate
			.as_ref()
			.map_or_default(|rate| amounts(catalog, &rate.inputs)),
		outputs: rate
			.as_ref()
			.map_or_default(|rate| amounts(catalog, &rate.outputs)),
		control,
		environment,
		formation,
		storage,
		outlets,
		sim: sim_card(editor, facility, def, &placed, session.blueprint().scenario()),
	})
}

/// The status line of the facility and its tick details; `None` outside Simulate mode.
fn sim_card(
	editor: &Editor,
	facility: FacilityId,
	def: &BuildingDef,
	placed: &Facility,
	scenario: &Scenario,
) -> Option<SimCard> {
	let catalog = editor.catalog();
	let settings = &placed.settings;
	let state = editor.ticks()?.state();
	let tick = state.facilities.get(&facility)?;
	let delivery = def.can_source(catalog).then(|| {
		let from_data = def.extraction.as_ref().and_then(|found| found.per_minute);
		let lane = settings
			.item
			.as_ref()
			.and_then(|item| catalog.item(item))
			.and_then(|item| {
				def.item_layers(catalog)
					.into_iter()
					.find(|layer| layer.carries(item.kind))
			});
		match (from_data, lane) {
			(Some(per_minute), _) => Delivery::Data(per_minute),
			(None, Some(layer)) => Delivery::Set {
				per_minute: scenario.sources.get(&facility).copied(),
				cap: f64::from(layer.lane_cap()),
			},
			(None, None) => Delivery::NoItem,
		}
	});
	let mut prime_items: Vec<(ItemId, String)> = Vec::new();
	for stack in placed
		.recipes()
		.filter_map(|id| catalog.recipe(id))
		.flat_map(|recipe| &recipe.inputs)
	{
		if !prime_items.iter().any(|(item, _)| item == &stack.item) {
			prime_items.push((stack.item.clone(), item_name(catalog, &stack.item).to_owned()));
		}
	}
	let prime = (!prime_items.is_empty()).then(|| PrimeCard {
		item: scenario.primes.get(&facility).map(|prime| prime.item.clone()),
		count: scenario
			.primes
			.get(&facility)
			.map_or(protogrid_core::sim::STACK_SIZE / 2, |prime| prime.count),
		picker_open: editor.prime_picker() == Some(facility),
		items: prime_items,
	});
	let here = editor.scene().get(facility).map(|placed| placed.rect);
	let covered_by = here.and_then(|here| {
		state.environments.iter().find_map(|(&provider, gas)| {
			let provider = editor.scene().get(provider)?;
			let spec = provider.environment.as_ref()?;
			provider
				.rect
				.grown(i32::from(spec.radius))
				.contains_rect(here)
				.then(|| item_name(catalog, gas).to_owned())
		})
	});
	let name = |id| editor.facility_name(id);
	Some(SimCard {
		tone: sim::tone(&tick.status),
		line: sim::tick_status_line(catalog, &tick.status, &name),
		details: sim::tick_card_lines(catalog, tick),
		delivery,
		prime,
		covered_by,
	})
}

/// The variants of `def`'s facility, smallest first; empty when it has just one. They are told apart
/// as solid or fluid, or by id when that does not tell them apart.
fn variants(catalog: &Catalog, def: &BuildingDef) -> Vec<Variant> {
	let all = catalog.variants(&def.id);
	if all.len() < 2 {
		return Vec::new();
	}
	let fluid = |def: &BuildingDef| def.ports.iter().any(|port| port.layer == Layer::Pipe);
	let named: Vec<&str> = all
		.iter()
		.map(|def| if fluid(def) { "Fluid" } else { "Solid" })
		.collect();
	let distinct = named
		.iter()
		.enumerate()
		.all(|(at, name)| !named[..at].contains(name));
	all.iter()
		.zip(named)
		.map(|(def, name)| Variant {
			building: def.id.clone(),
			label: if distinct {
				name.to_owned()
			} else {
				def.id.0.clone()
			},
		})
		.collect()
}

/// The name of a side as the card shows it after the facility's rotation.
fn side_name(side: Face) -> &'static str {
	match side {
		Face::North => "North",
		Face::East => "East",
		Face::South => "South",
		Face::West => "West",
	}
}

fn amounts(catalog: &Catalog, rates: &Rates) -> Vec<Amount> {
	rates
		.iter()
		.map(|(item, &per_minute)| Amount {
			item: item.clone(),
			name: item_name(catalog, item).to_owned(),
			per_minute,
		})
		.collect()
}

#[cfg(test)]
mod tests;
