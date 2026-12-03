// SPDX-License-Identifier: MPL-2.0
//! The facility toolbar, the one card for the selected facility: a compact row with its type, recipe,
//! the item and flow limit of a control port, rotate and delete, and an expand toggle that adds what
//! it takes in and puts out per minute. It floats above the facility, or below it when there is no
//! room above. [`toolbar`] reads the editor; [`view`] draws the result, in world units so it follows
//! the facility when the sheet pans.

use protogrid_core::calc::{Rates, sheet_throughput};
use protogrid_core::catalog::{BuildingDef, BuildingId, Catalog, ItemId, Layer, RecipeDef, RecipeId, Size};
use protogrid_core::{Facility, FacilityId, Scenario, Settings};
use rune::{El, TextEdit, Tx, col, el, row};

use crate::app::State;
use crate::camera::{Camera, WORLD, WorldRect, rect_world};
use crate::editor::Editor;
use crate::input::{Command, Event};
use crate::recipes::{self, item_name};
use crate::sim::{self, Tone};
use crate::sprites::Sprites;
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
	/// Simulate mode's view of the facility; `None` while the mode is off.
	pub sim: Option<SimCard>,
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
			|| self
				.environment
				.as_ref()
				.is_some_and(|environment| environment.picker_open)
			|| self
				.sim
				.as_ref()
				.is_some_and(|sim| sim.prime.as_ref().is_some_and(|prime| prime.picker_open))
	}

	/// The rows the one open list draws, so a short list does not leave a well of empty card.
	fn list_rows(&self) -> usize {
		if self.recipe_picker_open {
			return self.recipes.len() + usize::from(!self.recipe_picker_extra);
		}
		if let Some(control) = self.control.as_ref().filter(|control| control.item_picker_open) {
			return control.items.len() + 1;
		}
		if let Some(environment) = self
			.environment
			.as_ref()
			.filter(|environment| environment.picker_open)
		{
			return environment.gases.len() + 1;
		}
		if let Some(prime) = self
			.sim
			.as_ref()
			.and_then(|sim| sim.prime.as_ref())
			.filter(|prime| prime.picker_open)
		{
			return prime.items.len() + 1;
		}
		0
	}
}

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
	let environment = def.environment.as_ref().map(|spec| EnvironmentCard {
		gas: placed.settings.environment.clone(),
		picker_open: editor.environment_picker() == Some(facility),
		gases: spec
			.gases
			.iter()
			.map(|gas| (gas.clone(), item_name(catalog, gas).to_owned()))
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

/// The card for the facility, placed in world units but scaled back by the camera's `scale` so it keeps
/// its size on screen. `expanded` adds the details.
/// `reserved_top` is the top of the free pane area: the card, when it floats above its facility, keeps
/// below it. Simulate mode raises it to clear the tick controls.
pub fn view(
	bar: &Toolbar,
	catalog: &Catalog,
	sprites: &Sprites,
	camera: Camera,
	expanded: bool,
	query: &TextEdit,
	reserved_top: f32,
) -> El {
	let mut card = ui::glass(ui::radius::MD)
		.key("toolbar")
		.w(WIDTH)
		.transition(ui::presence())
		.child(strip(bar, catalog, sprites, expanded));
	if let Some(card_sim) = &bar.sim {
		card = card
			.child(ui::separator())
			.child(sim_section(bar.facility, card_sim, catalog));
	}
	if let Some(control) = bar.control.as_ref().filter(|control| !control.is_source()) {
		card = card.child(limits(bar.facility, control));
	}
	if let Some(environment) = &bar.environment {
		card = card
			.child(ui::separator())
			.child(
				col()
					.padding(8.0)
					.child(environment_row(bar.facility, environment, catalog)),
			);
	}
	let list_h = fitted_list_height(bar, list_height(bar, expanded));
	if bar.recipe_picker_open {
		card = card.child(recipe_picker(bar, catalog, sprites, list_h));
	}
	if let Some(control) = bar.control.as_ref().filter(|control| control.item_picker_open) {
		let clear = if control.is_source() { "None" } else { "Any" };
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search items"))
			.child(item_list(
				&control.items,
				control.settings.item.as_ref(),
				clear,
				query,
				sprites,
				list_h,
			));
	}
	if let Some(sim) = &bar.sim
		&& let Some(prime) = sim.prime.as_ref().filter(|prime| prime.picker_open)
	{
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search items"))
			.child(item_list(
				&prime.items,
				prime.item.as_ref(),
				"Off",
				query,
				sprites,
				list_h,
			));
	}
	if let Some(environment) = bar
		.environment
		.as_ref()
		.filter(|environment| environment.picker_open)
	{
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search gases"))
			.child(item_list(
				&environment.gases,
				environment.gas.as_ref(),
				"None",
				query,
				sprites,
				list_h,
			));
	}
	if expanded {
		card = card.child(ui::separator()).child(details(bar, sprites));
	}
	place(
		card,
		bar.rect,
		bar.pane,
		camera,
		placement(bar, camera, expanded, reserved_top),
	)
}

/// The card's left edge in world units: centred over the facility's `rect`, then moved in so it stays `MARGIN`
/// screen points from each side of the `pane`.
fn card_left([x, _, w, _]: WorldRect, camera: Camera, pane: [f32; 2]) -> f32 {
	let centred = camera.pan[0] + camera.scale * x + (camera.scale * w - WIDTH) / 2.0;
	let rightmost = (pane[0] - WIDTH - MARGIN).max(MARGIN);
	let screen = centred.clamp(MARGIN, rightmost);
	(screen - camera.pan[0]) / camera.scale
}

/// `card` centred over the facility's `rect` and kept inside the `pane`'s sides, above it and its label, or
/// below it on `side`.
fn place(card: El, rect: WorldRect, pane: [f32; 2], camera: Camera, side: Side) -> El {
	let scale = camera.scale;
	let left = card_left(rect, camera, pane);
	let [_, y, _, h] = rect;
	let card = match side {
		Side::Above => card
			.pin(Some(left), None, None, Some(WORLD - y + GAP / scale))
			.origin(0.0, 1.0),
		Side::Below => card.absolute(left, y + h + GAP / scale).origin(0.0, 0.0),
	};
	card.scale(1.0 / scale)
		.on_hover_change(|s: &mut State, hovered, tx: &mut Tx| s.hover_card(hovered, tx))
}

/// Which side of its facility the card floats on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
	Above,
	Below,
}

/// The side the card floats on: above when the top bar, the card, the gap and the label fit between
/// `top` (the top of the free pane area) and the facility, else below.
pub fn placement(bar: &Toolbar, camera: Camera, expanded: bool, top: f32) -> Side {
	let facility_top = camera.pan[1] + bar.rect[1] * camera.scale;
	let needed = top + card_height(bar, expanded) + GAP;
	if facility_top >= needed {
		Side::Above
	} else {
		Side::Below
	}
}

/// The card's height in screen points in its current state: the compact row, and whichever limits,
/// lists and details are open.
fn card_height(bar: &Toolbar, expanded: bool) -> f32 {
	let search = if bar.item_picker_open() {
		SEPARATOR + FIELD_H
	} else {
		0.0
	};
	chrome_height(bar, expanded) + search + fitted_list_height(bar, list_height(bar, expanded))
}

/// The height the open list needs for its rows, up to `max`: a short list keeps the card compact.
fn fitted_list_height(bar: &Toolbar, max: f32) -> f32 {
	let rows = bar.list_rows();
	if rows == 0 {
		0.0
	} else {
		(rows as f32 * LIST_ROW_H + 8.0).min(max)
	}
}

/// What the card takes besides its lists.
fn chrome_height(bar: &Toolbar, expanded: bool) -> f32 {
	let limits = if bar.control.as_ref().is_some_and(|control| !control.is_source()) {
		HEIGHT
	} else {
		0.0
	};
	let rule = if bar.recipe_picker_open { SEPARATOR } else { 0.0 };
	let details = if expanded {
		SEPARATOR + details_height(bar)
	} else {
		0.0
	};
	let environment = if bar.environment.is_some() {
		SEPARATOR + DETAILS_PADDING + ROW
	} else {
		0.0
	};
	HEIGHT + limits + environment + rule + details + sim_height(bar)
}

/// The Simulate section: a rule, padding, the status line, the primed row and, for a source, its
/// rate row.
fn sim_height(bar: &Toolbar) -> f32 {
	let Some(card) = &bar.sim else {
		return 0.0;
	};
	let rate = if card.delivery.is_some() { ROW } else { 0.0 };
	let prime = if card.prime.is_some() { ROW } else { 0.0 };
	let covered = if card.covered_by.is_some() { LINE } else { 0.0 };
	SEPARATOR + DETAILS_PADDING + LINE * (1 + card.details.len()) as f32 + rate + prime + covered
}

/// The height of an open list: what the card's cap leaves after the rest, within the list's bounds.
fn list_height(bar: &Toolbar, expanded: bool) -> f32 {
	(MAX_H - chrome_height(bar, expanded)).clamp(MIN_LIST_H, LIST_H)
}

/// The details are padding, the size line, then one line per flow; with no flows, "No recipe set".
fn details_height(bar: &Toolbar) -> f32 {
	let flow_lines: usize = [&bar.inputs, &bar.outputs]
		.into_iter()
		.filter(|flows| !flows.is_empty())
		.map(|flows| flows.len() + 1)
		.sum();
	let lines = 1 + flow_lines.max(1);
	DETAILS_PADDING + lines as f32 * LINE
}

/// The compact row: type, recipe, item of a control port, rotate, delete and the expand toggle.
fn strip(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites, expanded: bool) -> El {
	let mut strip = row().key("toolbar-strip").h(HEIGHT).px(6.0).gap(4.0).center_y();
	strip = strip.child(ui::label(bar.kind.clone()));
	if !bar.variants.is_empty() {
		strip = bar
			.variants
			.iter()
			.fold(strip, |strip, variant| strip.child(variant_chip(bar, variant)));
	}
	if !bar.recipes.is_empty() {
		strip = strip.child(recipe_button(bar, catalog, sprites));
	}
	if bar.hosted_recipes() < usize::from(bar.max_recipes) && !bar.recipes.is_empty() {
		strip = strip.child(
			ui::chip("toolbar-add-recipe", "+", false).on_press(|s: &mut State| {
				s.editor.handle(Event::Command(Command::OpenExtraRecipePicker));
			}),
		);
	}
	if let Some(control) = &bar.control {
		strip = strip.child(item_button(control));
	}
	strip
		.child(ui::spacer())
		.child(ui::button("toolbar-rotate", "Rotate").on_press(|s: &mut State| {
			s.editor.handle(Event::Command(Command::Rotate));
		}))
		.child(
			ui::button_danger("toolbar-delete", "Delete").on_press(|s: &mut State| {
				s.editor.handle(Event::Command(Command::Delete));
			}),
		)
		.child(
			ui::toggle("toolbar-expand", "Details", expanded)
				.on_press(|s: &mut State| s.expanded = !s.expanded),
		)
}

/// One chip per variant of the facility; the placed one is lit.
fn variant_chip(bar: &Toolbar, variant: &Variant) -> El {
	let (facility, target) = (bar.facility, variant.building.clone());
	ui::chip(
		&format!("toolbar-variant-{}", variant.building.0),
		&variant.label,
		variant.building == bar.building,
	)
	.on_press(move |s: &mut State| {
		s.editor.handle(Event::Command(Command::SetVariant {
			facility,
			building: target.clone(),
		}));
	})
}

/// The recipe slot: what the recipe makes, or a prompt to pick one.
fn recipe_button(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites) -> El {
	let made = bar.recipe.as_ref().and_then(|id| catalog.recipe(id));
	let button = row()
		.key("toolbar-recipe")
		.h(24.0)
		.px(8.0)
		.gap(6.0)
		.center_y()
		.fill(colors().field)
		.hover_fill(colors().raised);
	let button = match made {
		Some(recipe) => button
			.children(
				recipe
					.outputs
					.first()
					.map(|stack| ui::icon(sprites, Icon::Item(&stack.item))),
			)
			.child(ui::label(recipes::output_name(catalog, recipe))),
		None => button.child(ui::dim("Recipe")),
	};
	button.on_press(|s: &mut State| {
		s.editor.handle(Event::Command(Command::OpenRecipePicker));
	})
}

fn item_button(control: &Control) -> El {
	let unset = if control.is_source() { "Item" } else { "Any item" };
	let name = control.item_name.as_deref().unwrap_or(unset);
	ui::button("toolbar-item", name).on_press_tx(|s: &mut State, tx: &mut Tx| {
		s.item_query = TextEdit::new("");
		s.editor.handle(Event::Command(Command::OpenItemPicker));
		tx.focus_when_shown("toolbar-item-search", false);
	})
}

/// The Simulate section: a dot in the status colour and its line, then for a source its rate: raised, lowered
/// or cleared by buttons, or read-only when its game data gives it.
fn sim_section(facility: FacilityId, card: &SimCard, catalog: &Catalog) -> El {
	let dot = ui::tone_color(card.tone).map(|color| el().w(8.0).h(8.0).fill(color));
	let status = row()
		.gap(8.0)
		.center_y()
		.children(dot)
		.child(ui::label(card.line.clone()));
	let body = card.details.iter().fold(
		col().key("toolbar-sim").padding(8.0).gap(4.0).child(status),
		|body, line| body.child(ui::dim(line.clone())),
	);
	let body = match &card.covered_by {
		Some(gas) => body.child(ui::dim(format!("In the {gas} environment")).color(ui::gas_cover())),
		None => body,
	};
	let body = match &card.prime {
		Some(prime) => body.child(prime_row(facility, prime, catalog)),
		None => body,
	};
	match &card.delivery {
		None => body,
		Some(Delivery::NoItem) => body.child(ui::dim("Pick an item to set its rate")),
		Some(Delivery::Data(per_minute)) => body.child(
			row()
				.key("toolbar-source-data")
				.h(ROW)
				.gap(6.0)
				.center_y()
				.child(ui::label("Delivers per minute (game data)"))
				.child(ui::spacer())
				.child(ui::number(format!("{per_minute:.1}"))),
		),
		Some(Delivery::Set { per_minute, cap }) => body.child(rate_row(facility, *per_minute, *cap)),
	}
}

/// The item a machine starts with, and the button that opens its picker.
fn prime_row(facility: FacilityId, prime: &PrimeCard, catalog: &Catalog) -> El {
	let value = match &prime.item {
		Some(item) => format!("{}x {}", prime.count, recipes::item_name(catalog, item)),
		None => "Off".to_owned(),
	};
	row()
		.key("toolbar-prime")
		.h(ROW)
		.gap(6.0)
		.center_y()
		.child(ui::label("Primed"))
		.child(ui::spacer())
		.child(ui::dim(value))
		.child(
			ui::chip(
				"toolbar-prime-open",
				if prime.item.is_some() { "Change" } else { "Set" },
				false,
			)
			.on_press_tx(move |s: &mut State, tx: &mut Tx| {
				s.item_query = TextEdit::new("");
				s.editor
					.handle(Event::Command(Command::OpenPrimePicker { facility }));
				tx.focus_when_shown("toolbar-item-search", false);
			}),
		)
}

/// The gas environment a facility activates, and the button that opens its picker.
fn environment_row(facility: FacilityId, environment: &EnvironmentCard, catalog: &Catalog) -> El {
	let value = environment.gas.as_ref().map_or_else(
		|| "None".to_owned(),
		|gas| recipes::item_name(catalog, gas).to_owned(),
	);
	row()
		.key("toolbar-environment")
		.h(ROW)
		.gap(6.0)
		.center_y()
		.child(ui::label("Environment"))
		.child(ui::spacer())
		.child(ui::dim(value))
		.child(
			ui::chip(
				"toolbar-environment-open",
				if environment.gas.is_some() {
					"Change"
				} else {
					"Set"
				},
				false,
			)
			.on_press_tx(move |s: &mut State, tx: &mut Tx| {
				s.item_query = TextEdit::new("");
				s.editor
					.handle(Event::Command(Command::OpenEnvironmentPicker { facility }));
				tx.focus_when_shown("toolbar-item-search", false);
			}),
		)
}

/// The rate of a source with buttons that change it by a step, or clear it.
fn rate_row(facility: FacilityId, per_minute: Option<f64>, cap: f64) -> El {
	let set = move |rate: Option<f64>| {
		move |s: &mut State| {
			s.editor
				.handle(Event::Command(Command::SetSourceRate { facility, rate }));
		}
	};
	let now = per_minute.unwrap_or(0.0);
	row()
		.key("toolbar-source-rate")
		.h(ROW)
		.gap(6.0)
		.center_y()
		.child(ui::label("Delivers per minute"))
		.child(ui::spacer())
		.child(ui::number(format!("{now:.1}")))
		.child(ui::chip("toolbar-source-down", "-", false).on_press(set(lowered(now))))
		.child(ui::chip("toolbar-source-up", "+", false).on_press(set(Some((now + RATE_STEP).min(cap)))))
		.child(ui::chip("toolbar-source-clear", "Clear", false).on_press(set(None)))
}

/// A rate one step lower, or `None` (clear) when that reaches zero.
fn lowered(rate: f64) -> Option<f64> {
	Some(rate - RATE_STEP).filter(|lower| *lower > 0.0)
}

/// One chip per legal flow limit, and one for no limit; the chip of the current limit is lit.
fn limits(facility: FacilityId, control: &Control) -> El {
	let chips = std::iter::once(None).chain(control.limits.iter().copied().map(Some));
	chips.fold(
		row()
			.key("toolbar-limits")
			.h(HEIGHT)
			.px(6.0)
			.gap(4.0)
			.center_y()
			.child(ui::dim("Per minute")),
		|chips, limit| {
			let settings = Settings {
				limit,
				..control.settings.clone()
			};
			chips.child(
				ui::chip(
					&format!(
						"toolbar-limit-{}",
						limit.map_or("none".to_owned(), |n| n.to_string())
					),
					&limit.map_or("Any".to_owned(), |n| n.to_string()),
					control.settings.limit == limit,
				)
				// Eleven limits must share the card's width, so these chips are tighter than most.
				.px(6.0)
				.on_press(move |s: &mut State| {
					s.editor.handle(Event::Command(Command::Configure {
						facility,
						settings: settings.clone(),
					}));
				}),
			)
		},
	)
}

/// The recipes of the facility, and a row that clears the recipe.
fn recipe_picker(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites, list_h: f32) -> El {
	let facility = bar.facility;
	let rows = bar
		.recipes
		.iter()
		.filter_map(|id| catalog.recipe(id))
		.map(|recipe| {
			let id = recipe.id.clone();
			let selected = if bar.recipe_picker_extra {
				bar.extra_recipes.contains(&recipe.id)
			} else {
				bar.recipe.as_ref() == Some(&recipe.id)
			};
			let extra = bar.recipe_picker_extra;
			picker_row(
				&format!("toolbar-recipe-{}", recipe.id.0),
				recipe_row(catalog, sprites, recipe),
				selected,
			)
			.on_press(move |s: &mut State| {
				if extra {
					add_recipe(s, facility, id.clone());
				} else {
					set_recipe(s, facility, Some(id.clone()));
				}
			})
		});
	let clear = (!bar.recipe_picker_extra).then(|| {
		picker_row("toolbar-recipe-none", ui::label("None"), bar.recipe.is_none())
			.on_press(move |s: &mut State| set_recipe(s, facility, None))
	});
	col()
		.key("toolbar-recipe-picker")
		.child(ui::separator())
		.child(ui::matte(ui::radius::SM).child(ui::scroll_list(col().children(clear).children(rows), list_h)))
}

fn add_recipe(s: &mut State, facility: FacilityId, recipe: RecipeId) {
	s.editor
		.handle(Event::Command(Command::AddRecipe { facility, recipe }));
}

fn set_recipe(s: &mut State, facility: FacilityId, recipe: Option<RecipeId>) {
	s.editor
		.handle(Event::Command(Command::SetRecipe { facility, recipe }));
}

/// A recipe as a picker row: what it makes of what, its time at the right, and the gas it needs.
fn recipe_row(catalog: &Catalog, sprites: &Sprites, recipe: &RecipeDef) -> El {
	col()
		.gap(2.0)
		.child(
			row()
				.gap(8.0)
				.center_y()
				.child(recipes::flow(catalog, sprites, recipe).grow(1.0))
				.child(ui::number(format!("{}s", recipe.duration_seconds))),
		)
		.children(recipes::environment(catalog, sprites, recipe))
}

/// A row of a list in the card; the selected one gets an accent bar and tint at its edge.
fn picker_row(key: &str, content: El, selected: bool) -> El {
	let c = colors();
	row()
		.key(key)
		.min_h(24.0)
		.gap(8.0)
		.center_y()
		.radius(ui::radius::SM)
		.fill(if selected {
			c.accent.alpha(0.10)
		} else {
			c.field.alpha(0.55)
		})
		.hover_fill(c.raised)
		.child(el_bar(selected))
		.child(content.grow(1.0).py(3.0).pr(8.0))
}

fn el_bar(selected: bool) -> El {
	rune::el().w(2.0).h(18.0).fill(if selected {
		colors().accent
	} else {
		rune::Color::TRANSPARENT
	})
}

/// The search field over an item list.
fn item_search(query: &TextEdit, placeholder: &str) -> El {
	ui::framed(
		ui::input(query, "toolbar-item-search", placeholder, placeholder)
			.on_edit(|s: &mut State| &mut s.item_query),
	)
}

/// Whether `name` matches the search `query`, ignoring case.
fn matches_query(name: &str, query: &str) -> bool {
	name.to_lowercase().contains(&query.trim().to_lowercase())
}

/// The choices that match `query`, and a row that clears the choice while the search is empty.
fn item_list(
	items: &[(ItemId, String)],
	chosen: Option<&ItemId>,
	clear: &str,
	query: &TextEdit,
	sprites: &Sprites,
	list_h: f32,
) -> El {
	let all = query.text.trim().is_empty().then(|| (None, clear.to_owned()));
	let choices = all.into_iter().chain(
		items
			.iter()
			.filter(|(_, name)| matches_query(name, &query.text))
			.map(|(id, name)| (Some(id.clone()), name.clone())),
	);
	let list = choices.fold(col().key("toolbar-item-list"), |list, (item, name)| {
		let selected = chosen == item.as_ref();
		let icon = item.as_ref().map(|id| ui::icon(sprites, Icon::Item(id)));
		list.child(
			picker_row(
				&format!(
					"toolbar-item-{}",
					item.as_ref().map_or("any".to_owned(), |id| id.0.clone())
				),
				row().gap(8.0).center_y().children(icon).child(ui::label(name)),
				selected,
			)
			.on_press(move |s: &mut State| {
				s.editor
					.handle(Event::Command(Command::ChoosePickerItem { item: item.clone() }));
			}),
		)
	});
	ui::matte(ui::radius::SM).child(ui::scroll_list(list, list_h))
}

/// What the expanded card adds: size, power, and the flows per minute.
fn details(bar: &Toolbar, sprites: &Sprites) -> El {
	let mut body = col()
		.key("toolbar-details")
		.padding(8.0)
		.gap(4.0)
		.child(ui::dim(format!(
			"{}x{} tiles, power draw {}, supply {}",
			bar.size.w, bar.size.h, bar.draw, bar.supply
		)));
	if bar.inputs.is_empty() && bar.outputs.is_empty() {
		return body.child(ui::dim("No recipe set"));
	}
	for (heading, flows) in [("In per minute", &bar.inputs), ("Out per minute", &bar.outputs)] {
		if !flows.is_empty() {
			body = body.child(flow_list(heading, flows, sprites));
		}
	}
	body
}

fn flow_list(heading: &str, flows: &[Amount], sprites: &Sprites) -> El {
	flows
		.iter()
		.fold(col().gap(4.0).child(ui::heading(heading)), |list, amount| {
			list.child(
				row()
					.gap(8.0)
					.center_y()
					.child(ui::icon(sprites, Icon::Item(&amount.item)))
					.child(ui::label(amount.name.clone()))
					.child(ui::spacer())
					.child(ui::number(format!("{:.1}", amount.per_minute))),
			)
		})
}

#[cfg(test)]
mod tests;
