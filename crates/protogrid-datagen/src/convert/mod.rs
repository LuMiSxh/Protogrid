// SPDX-License-Identifier: MPL-2.0
//! Converts raw AKEData tables into the 2D [`Catalog`].
//!
//! Port rules, after IndustrialPlanner's `port-coordinates.md`:
//!
//! - Ground plane: game x is east, game z is north, so local `x = position.x` and
//!   `y = depth - 1 - position.z`; the footprint is `width x depth` (`x` by `z` for logistics units).
//! - Side: an output faces `rotation.y` (0, 90, 180, 270 are north, east, south, west) and an input
//!   sits on the opposite side. Every port in the data lies on that edge, which also settles
//!   corner ports that position alone cannot place.
//! - Offset: local `x` along north/south sides, local `y` along east/west sides.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use protogrid_core::catalog::{
	BuildingDef, BuildingId, Byproduct, Catalog, Category, Depot, Extraction, Flow, ItemDef, ItemId,
	ItemKind, ItemStack, Layer, Logistics, PortDef, Rarity, Rebuilding, RebuildingBatch, RecipeDef, RecipeId,
	Side, Size, Storage,
};
use serde::de::DeserializeOwned;

use crate::raw::{self, Text};
use crate::table::Table;

mod special;

use special::{
	activation_of, cache_slots_of, drops_formation_recipe, environment_of, formation, formation_recipe_of,
	formation_slots_of, passthrough_of, port_side_of, required_environment_of,
};

pub type TableTexts = BTreeMap<Table, String>;

#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
	#[error("table {} is missing", .0.name())]
	MissingTable(Table),
	#[error("table {} is not valid", table.name())]
	Json {
		table: Table,
		#[source]
		source: serde_json::Error,
	},
	#[error("{building}: no English name")]
	MissingName { building: String },
	#[error("item {item} is not in the item table")]
	MissingItem { item: String },
	#[error("item {item}: phase type {phase} is not solid, liquid or gas")]
	UnknownPhase { item: String, phase: u8 },
	#[error("item {item}: rarity {tier} is not a tier from 1 to 5")]
	UnknownRarity { item: String, tier: u8 },
	#[error("{building}: footprint {width}x{depth} does not fit a tile grid")]
	BadFootprint {
		building: String,
		width: i32,
		depth: i32,
	},
	#[error("{building}: power reach {x}x{z} is not one tile count per side")]
	BadPowerReach { building: String, x: i32, z: i32 },
	#[error("{building}: its items yield different counts per round, so it has no single rate")]
	MixedYield { building: String },
	#[error("{building}: port rotation {degrees} is not a quarter turn")]
	BadRotation { building: String, degrees: i32 },
	#[error("{building}: port at ({x}, {y}) is not on its {side:?} edge")]
	PortOffEdge {
		building: String,
		x: i32,
		y: i32,
		side: Side,
	},
}

/// Logistics tables, the layer their units live on and whether they hold routers or bridges.
const UNIT_TABLES: [(Table, Layer, UnitKind); 6] = [
	(Table::GridRouter, Layer::Belt, UnitKind::Router),
	(Table::BoxValve, Layer::Belt, UnitKind::Other),
	(Table::GridConnector, Layer::Belt, UnitKind::Bridge),
	(Table::LiquidRouter, Layer::Pipe, UnitKind::Router),
	(Table::FluidValve, Layer::Pipe, UnitKind::Other),
	(Table::LiquidConnector, Layer::Pipe, UnitKind::Bridge),
];

#[derive(Clone, Copy)]
enum UnitKind {
	/// Splits one input or merges several, by its port counts.
	Router,
	Bridge,
	Other,
}

pub fn convert(version: &str, texts: &TableTexts) -> Result<Catalog, ConvertError> {
	let names: HashMap<String, String> = parse(texts, Table::I18nEn)?;
	let placeable: BTreeMap<String, raw::BuildingItem> = parse(texts, Table::BuildingItem)?;
	let mut raw_buildings: BTreeMap<String, raw::Building> = parse(texts, Table::Building)?;
	inherit_quick_bar(&mut raw_buildings);
	let power = PowerTables {
		poles: parse(texts, Table::PowerPole)?,
		stations: parse(texts, Table::PowerStation)?,
	};

	let extractions = extractions(texts)?;
	let mut buildings = BTreeMap::new();
	for (id, building) in &raw_buildings {
		let placing_item = placeable.values().find(|item| item.building_id == *id);
		let is_released = english(&names, &building.name).is_some();
		if let Some(item) = placing_item.filter(|_| is_released && is_factory_piece(id, building)) {
			let item = ItemId(item.item_id.clone());
			let extraction = extractions.get(id).cloned();
			insert(
				&mut buildings,
				building_def(id, building, &names, &power, item, extraction)?,
			);
		}
	}
	for (table, layer, kind) in UNIT_TABLES {
		let units: BTreeMap<String, raw::Unit> = parse(texts, table)?;
		for (id, unit) in &units {
			insert(&mut buildings, unit_def(id, unit, layer, kind, &names)?);
		}
	}
	let extracted: BTreeSet<&ItemId> = extractions.values().flat_map(|found| &found.items).collect();
	insert(&mut buildings, spawner_def());
	let mut items = item_defs(texts, &names, &extracted)?;
	let recipes = recipe_defs(texts, &items)?;
	name_filled_containers(&mut items, &recipes);
	Ok(Catalog {
		version: version.to_owned(),
		buildings,
		items,
		recipes,
		formation: formation(),
	})
}

/// Relay Tower and Xiranite Relay: the game places them only outside a facility. AKEData's
/// `placeDomains` does not tell them apart from the pylons, which share the same domains.
const OUTSIDE_ONLY: [&str; 2] = ["power_pole_2", "power_pole_3"];

/// The Depot Bus Section and Depot Bus Port have no ports of their own, so the port rule alone
/// would drop them; they are the surfaces the depot loader and unloader attach to.
const BUS_PIECES: [&str; 2] = ["log_hongs_bus", "log_hongs_bus_source"];

/// The Electric Nexus is not a factory piece protogrid models, so neither it nor its placing item
/// reaches the catalog. The unpowered Protocol Stash is the same building as the powered one, and
/// Protogrid models power only as coverage, so only the powered variant is listed.
const ELECTRIC_NEXUS: &str = "power_port_1";
const ELECTRIC_NEXUS_ITEM: &str = "item_port_power_port_1";
const UNPOWERED_PROTOCOL_STASH: &str = "storager_nop_1";

/// Decorations, plots and towers are placeable but not part of a factory layout: keep what moves
/// items or fluids, or carries power.
fn is_factory_piece(id: &str, building: &raw::Building) -> bool {
	id != ELECTRIC_NEXUS
		&& id != UNPOWERED_PROTOCOL_STASH
		&& (!building.input_ports.is_empty()
			|| !building.output_ports.is_empty()
			|| id.starts_with("power_")
			|| BUS_PIECES.contains(&id))
}

/// The depot role of a building, read from its id: the game marks no such role in a table.
fn depot_of(id: &str) -> Option<Depot> {
	match id {
		"log_hongs_bus" => Some(Depot::Section),
		"log_hongs_bus_source" => Some(Depot::Port),
		"loader_1" => Some(Depot::Loader),
		"unloader_1" => Some(Depot::Unloader),
		"sp_hub_1" | "sp_sub_hub_1" => Some(Depot::Store),
		_ => None,
	}
}

/// A `_nop_` copy has no quick-bar group of its own; it takes its base's.
fn inherit_quick_bar(buildings: &mut BTreeMap<String, raw::Building>) {
	let groups: HashMap<String, String> = buildings
		.iter()
		.map(|(id, building)| (id.clone(), building.quick_bar_type.clone()))
		.collect();
	for (id, building) in buildings.iter_mut().filter(|(_, b)| b.quick_bar_type.is_empty()) {
		if let Some(group) = groups.get(&id.replacen("_nop", "", 1)) {
			building.quick_bar_type.clone_from(group);
		}
	}
}

/// The palette group of a building: the game's quick-bar group, except where that lumps unlike
/// buildings (its `storage` group also holds the depot bus and loaders, the conduit ends and, with
/// no group at all, the PAC stores).
fn category_of(id: &str, quick_bar_type: &str) -> Category {
	match id {
		"log_hongs_bus" | "log_hongs_bus_source" | "sp_hub_1" | "sp_sub_hub_1" => Category::Infrastructure,
		"loader_1" | "unloader_1" | "udpipe_loader_1" | "udpipe_loader_2" | "udpipe_unloader_1"
		| "udpipe_unloader_2" => Category::Logistics,
		_ => match quick_bar_type {
			"source_machine" => Category::Extraction,
			"electric_machine" => Category::Power,
			"storage" => Category::Storage,
			_ => Category::Production,
		},
	}
}

/// The storage a building models, read from its id: the game marks no such role in a table.
fn storage_of(id: &str) -> Option<Storage> {
	match id {
		"storager_1" => Some(Storage::Protocol),
		_ => None,
	}
}

/// The Rebuilding Supply Port's depot batch, read from its id: the game marks no such role in a
/// table. The numbers are Phase 4 (Routine Maintenance) of the North Wuling Exclusion Zone Rebuild;
/// the game sends a supply attempt every 10 seconds, all or nothing, with the depot holding 8,000 of
/// each material.
fn rebuilding_of(id: &str) -> Option<Rebuilding> {
	let part = |item: &str, count| RebuildingBatch {
		item: ItemId(item.to_owned()),
		count,
	};
	(id == "wonder_supply_port_1").then(|| Rebuilding {
		batch: vec![
			part("lucidolite_energy_brick", 10),
			part("cupkg_heavy_ic", 5),
			part("cupkg_luminarite_component", 5),
		],
		cap: 8000,
		period_seconds: 10,
	})
}

fn insert(buildings: &mut BTreeMap<BuildingId, BuildingDef>, def: BuildingDef) {
	buildings.insert(def.id.clone(), def);
}

/// Released items keyed by id. The factory table gives the kind; the item table gives the name and
/// icon. An item without an English name is unreleased and skipped.
fn item_defs(
	texts: &TableTexts,
	names: &HashMap<String, String>,
	extracted: &BTreeSet<&ItemId>,
) -> Result<BTreeMap<ItemId, ItemDef>, ConvertError> {
	let factory: BTreeMap<String, raw::FactoryItem> = parse(texts, Table::FactoryItem)?;
	let raw_items: BTreeMap<String, raw::Item> = parse(texts, Table::Item)?;
	let mut released = BTreeMap::new();
	for (id, factory_item) in &factory {
		if id == ELECTRIC_NEXUS_ITEM {
			continue;
		}
		let raw_item = raw_items
			.get(id)
			.ok_or_else(|| ConvertError::MissingItem { item: id.clone() })?;
		if let Some(name) = english(names, &raw_item.name) {
			let def = ItemDef {
				id: ItemId(id.clone()),
				name,
				kind: kind_of(id, factory_item.phase_type)?,
				rarity: rarity_of(id, raw_item.rarity)?,
				icon: Some(&raw_item.icon_id).filter(|icon| !icon.is_empty()).cloned(),
				color: None,
				extracted: extracted.contains(&ItemId(id.clone())),
				placeable: raw_item.showing_type == BUILDING_SHOWING_TYPE,
			};
			released.insert(def.id.clone(), def);
		}
	}
	Ok(released)
}

/// showingType of the item table for items that place a building.
const BUILDING_SHOWING_TYPE: u32 = 17;

/// The game names a filled bottle or canister like the empty one. A solid made from a same-named
/// solid and one fluid is that container filled: name it after the fluid, as "Cuprium Bottle
/// (Clean Water)".
fn name_filled_containers(items: &mut BTreeMap<ItemId, ItemDef>, recipes: &BTreeMap<RecipeId, RecipeDef>) {
	let mut renamed = BTreeMap::new();
	for recipe in recipes.values() {
		let [filled] = recipe.outputs.as_slice() else {
			continue;
		};
		let Some(filled_def) = items.get(&filled.item) else {
			continue;
		};
		let inputs: Vec<&ItemDef> = recipe
			.inputs
			.iter()
			.filter_map(|stack| items.get(&stack.item))
			.collect();
		let empty = inputs
			.iter()
			.any(|input| input.kind == ItemKind::Solid && input.name == filled_def.name);
		let fluid = inputs.iter().find(|input| input.kind != ItemKind::Solid);
		if let (true, Some(fluid)) = (empty, fluid) {
			renamed.insert(
				filled.item.clone(),
				format!("{} ({})", filled_def.name, fluid.name),
			);
		}
	}
	for (id, name) in renamed {
		if let Some(item) = items.get_mut(&id) {
			item.name = name;
		}
	}
}

/// The pumps and the fluid each draws. No table lists the Fluid Pump and the Acid Resistant Pump Mk II, so
/// they come without a rate: the Fluid Pump pumps water out of a pool, and the Acid Resistant Pump Mk II
/// pumps Precipitation Acid, by the building descriptions.
const PUMPS: [(&str, &str); 2] = [("pump_1", "item_liquid_water"), ("pump_2", "item_liquid_acid")];

/// What every mining rig, gas extractor and pump takes from the world, by building id. A rig or extractor
/// yields `produceRate` items every `msPerRound`.
fn extractions(texts: &TableTexts) -> Result<BTreeMap<String, Extraction>, ConvertError> {
	let mut found: BTreeMap<String, Extraction> = PUMPS
		.into_iter()
		.map(|(building, item)| {
			let extraction = Extraction {
				items: vec![ItemId(item.to_owned())],
				per_minute: None,
			};
			(building.to_owned(), extraction)
		})
		.collect();
	for table in [Table::Miner, Table::GasMiner] {
		let miners: BTreeMap<String, raw::Miner> = parse(texts, table)?;
		for (id, miner) in miners {
			let yields: BTreeSet<u32> = miner.mineable.iter().map(|item| item.produce_rate).collect();
			let [yield_per_round] = yields.into_iter().collect::<Vec<_>>()[..] else {
				return Err(ConvertError::MixedYield { building: id });
			};
			let extraction = Extraction {
				items: miner
					.mineable
					.into_iter()
					.map(|item| ItemId(item.mining_item_id))
					.collect(),
				per_minute: Some(60_000.0 / f64::from(miner.ms_per_round) * f64::from(yield_per_round)),
			};
			found.insert(id, extraction);
		}
	}
	Ok(found)
}

/// phaseType of the factory item table.
fn kind_of(item: &str, phase_type: u8) -> Result<ItemKind, ConvertError> {
	match phase_type {
		1 => Ok(ItemKind::Solid),
		2 => Ok(ItemKind::Liquid),
		4 => Ok(ItemKind::Gas),
		phase => Err(ConvertError::UnknownPhase {
			item: item.to_owned(),
			phase,
		}),
	}
}

/// rarity of the item table: tier 1 to 5.
fn rarity_of(item: &str, tier: u8) -> Result<Rarity, ConvertError> {
	match tier {
		1 => Ok(Rarity::Common),
		2 => Ok(Rarity::Uncommon),
		3 => Ok(Rarity::Rare),
		4 => Ok(Rarity::Epic),
		5 => Ok(Rarity::Legendary),
		tier => Err(ConvertError::UnknownRarity {
			item: item.to_owned(),
			tier,
		}),
	}
}

/// Recipes whose every item is released. The machine stays an id: it need not be a catalog
/// building.
fn recipe_defs(
	texts: &TableTexts,
	items: &BTreeMap<ItemId, ItemDef>,
) -> Result<BTreeMap<RecipeId, RecipeDef>, ConvertError> {
	let crafts: BTreeMap<String, raw::Craft> = parse(texts, Table::MachineCraft)?;
	let mut recipes = BTreeMap::new();
	for (id, craft) in &crafts {
		if drops_formation_recipe(id) {
			continue;
		}
		let inputs = stacks(&craft.ingredients);
		let outputs = stacks(&craft.outcomes);
		let byproduct = byproduct(&craft.byproduct);
		if inputs
			.iter()
			.chain(&outputs)
			.all(|stack| items.contains_key(&stack.item))
			&& byproduct
				.as_ref()
				.is_none_or(|extra| items.contains_key(&extra.item))
		{
			let def = RecipeDef {
				id: RecipeId(id.clone()),
				building: BuildingId(craft.machine_id.clone()),
				inputs,
				outputs,
				byproduct,
				required_environment: required_environment_of(id),
				duration_seconds: f64::from(craft.total_progress) / PROGRESS_PER_SECOND,
			};
			let def = formation_recipe_of(id, def);
			recipes.insert(def.id.clone(), def);
		}
	}
	Ok(recipes)
}

/// Progress units the game counts per second in totalProgress.
const PROGRESS_PER_SECOND: f64 = 6000.0;

/// The alternative outcome of a craft, unless it has none or can never happen.
fn byproduct(raw: &raw::ByProduct) -> Option<Byproduct> {
	(!raw.id.is_empty() && raw.count > 0 && raw.prob > 0).then(|| Byproduct {
		item: ItemId(raw.id.clone()),
		count: raw.count,
		chance_percent: raw.prob,
	})
}

fn stacks(groups: &[raw::ItemGroup]) -> Vec<ItemStack> {
	groups
		.iter()
		.flat_map(|group| &group.items)
		.map(|stack| ItemStack {
			item: ItemId(stack.id.clone()),
			count: stack.count,
		})
		.collect()
}

fn parse<T: DeserializeOwned>(texts: &TableTexts, table: Table) -> Result<T, ConvertError> {
	let text = texts.get(&table).ok_or(ConvertError::MissingTable(table))?;
	serde_json::from_str(text).map_err(|source| ConvertError::Json { table, source })
}

/// Unreleased pieces have no English text, so a missing name marks them as not player-facing.
fn english(names: &HashMap<String, String>, text: &Text) -> Option<String> {
	names.get(&text.id.0).filter(|name| !name.is_empty()).cloned()
}

fn required_name(
	names: &HashMap<String, String>,
	building: &str,
	text: &Text,
) -> Result<String, ConvertError> {
	english(names, text).ok_or_else(|| ConvertError::MissingName {
		building: building.to_owned(),
	})
}

/// Power tables keyed by building id; a building absent from both neither provides nor covers.
struct PowerTables {
	poles: BTreeMap<String, raw::PowerPole>,
	stations: BTreeMap<String, raw::PowerStation>,
}

impl PowerTables {
	fn supply(&self, id: &str) -> u32 {
		self.stations.get(id).map_or(0, |station| station.power_provide)
	}

	/// Coverage is square, so the two ground axes must agree.
	fn reach(&self, id: &str) -> Result<u8, ConvertError> {
		let Some(pole) = self.poles.get(id) else {
			return Ok(0);
		};
		let (x, z) = (pole.range_extend.x, pole.range_extend.z);
		match (u8::try_from(x), x == z) {
			(Ok(reach), true) => Ok(reach),
			_ => Err(ConvertError::BadPowerReach {
				building: id.to_owned(),
				x,
				z,
			}),
		}
	}
}

fn building_def(
	id: &str,
	building: &raw::Building,
	names: &HashMap<String, String>,
	power: &PowerTables,
	item: ItemId,
	extraction: Option<Extraction>,
) -> Result<BuildingDef, ConvertError> {
	let size = size_of(id, building.range.width, building.range.depth)?;
	let inputs = building.input_ports.iter().map(|port| (Flow::Input, port));
	let outputs = building.output_ports.iter().map(|port| (Flow::Output, port));
	let ports = inputs
		.chain(outputs)
		.map(|(flow, port)| {
			let layer = if port.is_pipe { Layer::Pipe } else { Layer::Belt };
			let at = &port.trans;
			port_def(
				id,
				size,
				PlacedPort {
					x: at.position.x,
					z: at.position.z,
					yaw: at.rotation.y,
					flow,
					layer,
				},
			)
		})
		.collect::<Result<Vec<_>, _>>()?;
	let ports = ports.into_iter().map(|port| port_side_of(id, port)).collect();
	Ok(BuildingDef {
		id: BuildingId(id.to_owned()),
		name: required_name(names, id, &building.name)?,
		category: category_of(id, &building.quick_bar_type),
		item: Some(item),
		size,
		ports,
		power_draw: building.power_consume,
		power_supply: power.supply(id),
		power_reach: power.reach(id)?,
		logistics: underground_end(id),
		depot: depot_of(id),
		storage: storage_of(id),
		rebuilding: rebuilding_of(id),
		outside_only: OUTSIDE_ONLY.contains(&id),
		extraction,
		environment: environment_of(id),
		activation: activation_of(id),
		passthrough: passthrough_of(id),
		cache_slots: cache_slots_of(id),
		formation_slots: formation_slots_of(id),
		sim_only: false,
	})
}

fn unit_def(
	id: &str,
	unit: &raw::Unit,
	layer: Layer,
	kind: UnitKind,
	names: &HashMap<String, String>,
) -> Result<BuildingDef, ConvertError> {
	let size = size_of(id, unit.range.x, unit.range.z)?;
	let inputs = unit.input_ports.iter().map(|port| (Flow::Input, port));
	let outputs = unit.output_ports.iter().map(|port| (Flow::Output, port));
	let ports = inputs
		.chain(outputs)
		.map(|(flow, port)| {
			port_def(
				id,
				size,
				PlacedPort {
					x: port.position.x,
					z: port.position.z,
					yaw: port.rotation.y,
					flow,
					layer,
				},
			)
		})
		.collect::<Result<_, _>>()?;
	Ok(BuildingDef {
		id: BuildingId(id.to_owned()),
		name: required_name(names, id, &unit.grid_unit_data.name)?,
		category: Category::Logistics,
		item: None,
		size,
		ports,
		power_draw: 0,
		power_supply: 0,
		power_reach: 0,
		logistics: unit_role(kind, unit),
		depot: None,
		storage: None,
		rebuilding: None,
		outside_only: false,
		extraction: None,
		environment: None,
		activation: None,
		passthrough: None,
		cache_slots: None,
		formation_slots: None,
		sim_only: false,
	})
}

/// The Spawner is protogrid's own: a one-tile source for the simulation that can deliver any item. It has an output
/// port for each layer, belt east and pipe south, and its item picks the active one; the game has no such
/// building, so no AKEData row backs it.
fn spawner_def() -> BuildingDef {
	let output = |side, layer| PortDef {
		side,
		offset: 0,
		flow: Flow::Output,
		layer,
	};
	BuildingDef {
		id: BuildingId("protogrid_spawner".to_owned()),
		name: "Spawner".to_owned(),
		category: Category::Simulation,
		item: None,
		size: Size { w: 1, h: 1 },
		ports: vec![output(Side::East, Layer::Belt), output(Side::South, Layer::Pipe)],
		power_draw: 0,
		power_supply: 0,
		power_reach: 0,
		logistics: None,
		depot: None,
		storage: None,
		rebuilding: None,
		outside_only: false,
		extraction: None,
		environment: None,
		activation: None,
		passthrough: None,
		cache_slots: None,
		formation_slots: None,
		sim_only: true,
	}
}

fn unit_role(kind: UnitKind, unit: &raw::Unit) -> Option<Logistics> {
	match kind {
		UnitKind::Bridge => Some(Logistics::Bridge),
		UnitKind::Router if unit.input_ports.len() > unit.output_ports.len() => Some(Logistics::Converger),
		UnitKind::Router => Some(Logistics::Splitter),
		UnitKind::Other => None,
	}
}

/// Conduit Inlets and Outlets (and their manifolds) are the only `udpipe_` buildings.
fn underground_end(id: &str) -> Option<Logistics> {
	if id.starts_with("udpipe_loader") {
		Some(Logistics::UndergroundInlet)
	} else if id.starts_with("udpipe_unloader") {
		Some(Logistics::UndergroundOutlet)
	} else {
		None
	}
}

fn size_of(building: &str, width: i32, depth: i32) -> Result<Size, ConvertError> {
	let fits = |n: i32| u8::try_from(n).ok().filter(|&n| n > 0);
	match (fits(width), fits(depth)) {
		(Some(w), Some(h)) => Ok(Size { w, h }),
		_ => Err(ConvertError::BadFootprint {
			building: building.to_owned(),
			width,
			depth,
		}),
	}
}

/// A port as the game stores it: game-frame position and yaw in degrees.
struct PlacedPort {
	x: i32,
	z: i32,
	yaw: i32,
	flow: Flow,
	layer: Layer,
}

fn port_def(building: &str, size: Size, port: PlacedPort) -> Result<PortDef, ConvertError> {
	let side = side_of(port.yaw, port.flow).ok_or_else(|| ConvertError::BadRotation {
		building: building.to_owned(),
		degrees: port.yaw,
	})?;
	let (x, y) = (port.x, i32::from(size.h) - 1 - port.z);
	let off_edge = || ConvertError::PortOffEdge {
		building: building.to_owned(),
		x,
		y,
		side,
	};
	let offset = edge_offset(size, side, x, y).ok_or_else(off_edge)?;
	Ok(PortDef {
		side,
		offset,
		flow: port.flow,
		layer: port.layer,
	})
}

fn side_of(yaw: i32, flow: Flow) -> Option<Side> {
	let facing = match yaw.rem_euclid(360) {
		0 => Side::North,
		90 => Side::East,
		180 => Side::South,
		270 => Side::West,
		_ => return None,
	};
	Some(match flow {
		Flow::Output => facing,
		Flow::Input => facing.opposite(),
	})
}

/// Tile offset along `side` when local tile `(x, y)` lies on that edge of the footprint.
fn edge_offset(size: Size, side: Side, x: i32, y: i32) -> Option<u8> {
	let (w, h) = (i32::from(size.w), i32::from(size.h));
	if !(0..w).contains(&x) || !(0..h).contains(&y) {
		return None;
	}
	let offset = match side {
		Side::North if y == 0 => x,
		Side::South if y == h - 1 => x,
		Side::West if x == 0 => y,
		Side::East if x == w - 1 => y,
		_ => return None,
	};
	u8::try_from(offset).ok()
}

#[cfg(test)]
mod tests;
