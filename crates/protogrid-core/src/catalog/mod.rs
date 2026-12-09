// SPDX-License-Identifier: MPL-2.0
//! Game catalog: the building definitions protogrid places on a blueprint.
//!
//! Geometry is given in the building's unrotated local frame: tile `(0, 0)` is the top-left
//! corner, x grows east and y grows south. Rotation is applied by `protogrid-core`, never here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

mod aliases;
pub use aliases::Aliases;

/// Building id: the snake_case slug of its English name, e.g. `refining_unit`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BuildingId(pub String);

/// Item id: the snake_case slug of its English name, e.g. `cuprium_ore`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(pub String);

/// Recipe id: the snake_case slug of its first output, widened by inputs and building where recipes
/// would otherwise share it, e.g. `cuprium_plate_from_cuprium_ore`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecipeId(pub String);

/// Which logistics grid a port or connection belongs to; belts and pipes never interact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Layer {
	Belt,
	Pipe,
}

impl Layer {
	/// The unit that carries a run of this layer over another run of it.
	pub fn bridge_building(self) -> BuildingId {
		BuildingId(
			match self {
				Self::Belt => "belt_bridge",
				Self::Pipe => "pipe_bridge",
			}
			.to_owned(),
		)
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Flow {
	Input,
	Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
	North,
	East,
	South,
	West,
}

impl Side {
	pub const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

	pub const fn opposite(self) -> Self {
		match self {
			Self::North => Self::South,
			Self::East => Self::West,
			Self::South => Self::North,
			Self::West => Self::East,
		}
	}

	pub const fn is_horizontal(self) -> bool {
		matches!(self, Self::East | Self::West)
	}
}

/// The role a building plays around a Depot Bus: the bus itself, the loader and unloader attached to
/// it, or a store that deposits into and withdraws from its sheet's depot pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Depot {
	/// The Depot Bus Port a section network hangs from.
	Port,
	/// A Depot Bus Section; it must touch a port or another section.
	Section,
	Loader,
	Unloader,
	Store,
}

/// The storage a building models: a Protocol Stash holds items in slots and flushes them to the
/// depot in remote mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Storage {
	Protocol,
}

/// A Rebuilding Supply Port's link to the shared Rebuilding Depot: the port accepts only the `batch`
/// items, the depot holds at most `cap` of each, and every `period_seconds` it spends one batch
/// toward the rebuild, all or nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rebuilding {
	pub batch: Vec<RebuildingBatch>,
	pub cap: u32,
	pub period_seconds: u8,
}

impl Rebuilding {
	/// Whether the port accepts `item` as a rebuilding material.
	pub fn accepts(&self, item: &ItemId) -> bool {
		self.batch.iter().any(|part| part.item == *item)
	}
}

/// One item's share of a rebuilding supply attempt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RebuildingBatch {
	pub item: ItemId,
	pub count: u32,
}

/// The part a building plays in the logistics network, beyond moving items through a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Logistics {
	/// One-tile crossing unit with an independent channel per axis.
	Bridge,
	Splitter,
	Converger,
	/// Conduit Inlet: feeds its matching [`Logistics::UndergroundOutlet`].
	UndergroundInlet,
	UndergroundOutlet,
}

impl Layer {
	/// Belts carry solids; pipes carry liquids and gases.
	pub const fn carries(self, kind: ItemKind) -> bool {
		match self {
			Self::Belt => matches!(kind, ItemKind::Solid),
			Self::Pipe => !matches!(kind, ItemKind::Solid),
		}
	}

	/// The most a lane of this layer carries per minute at full speed and spacing.
	pub const fn lane_cap(self) -> u8 {
		match self {
			Self::Belt => 30,
			Self::Pipe => 120,
		}
	}

	/// The highest flow limit a control port of this layer can be set to, in steps of [`LIMIT_STEP`].
	pub const fn max_limit(self) -> u8 {
		match self {
			Self::Belt => 30,
			Self::Pipe => 60,
		}
	}

	/// The flow limits a control port of this layer can be set to, in rising order.
	pub fn limits(self) -> impl Iterator<Item = u8> {
		(LIMIT_STEP..=self.max_limit()).step_by(usize::from(LIMIT_STEP))
	}
}

/// Flow limits come in multiples of this, per minute.
pub const LIMIT_STEP: u8 = 6;

/// Footprint in whole tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Size {
	pub w: u8,
	pub h: u8,
}

/// A port on the footprint edge. `offset` counts tiles along `side`, from the west end of
/// north/south sides and from the north end of east/west sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PortDef {
	pub side: Side,
	pub offset: u8,
	pub flow: Flow,
	pub layer: Layer,
}

/// The gaseous environment a facility projects around itself. Its area is its footprint grown by
/// `radius` tiles on every side; a facility served by it must lie completely inside that area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentSpec {
	/// Tiles added on every side of the footprint.
	pub radius: u8,
	/// Items per minute of an accepted gas needed to activate the environment.
	pub min_rate: u8,
	/// The gases it can disperse.
	pub gases: Vec<ItemId>,
}

impl EnvironmentSpec {
	/// Whether `gas` can activate this environment.
	pub fn accepts(&self, gas: &ItemId) -> bool {
		self.gases.contains(gas)
	}
}

/// A dedicated activation input: the facility only runs while it receives one of `items` at
/// `min_rate` items a minute through `port` (an index into [`BuildingDef::ports`]), and takes at
/// most `max_rate` a minute there; the rest backs up on the feed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Activation {
	pub port: u8,
	pub items: Vec<ItemId>,
	pub min_rate: u8,
	pub max_rate: u8,
}

impl Activation {
	pub fn accepts(&self, item: &ItemId) -> bool {
		self.items.contains(item)
	}
}

/// A crucible's ability to forward an input without reacting it: at most `solid` belt materials and
/// `fluid` pipe materials pass straight through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passthrough {
	pub solid: u8,
	pub fluid: u8,
}

/// A facility that hosts several recipes in one footprint. `source` names the single-recipe facility
/// whose recipes this one may also host; `internal_layer` is the carrier that joins hosted recipes
/// without an external port.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CacheSlots {
	pub max: u8,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub source: Option<BuildingId>,
	pub internal_layer: Layer,
}

/// The array kinds a forge of luminance projects. `Luminous` and `Turbid` are settable per slot;
/// `Equilibrium` is never set, it emerges where one of each stacks on the same tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormationKind {
	Luminous,
	Turbid,
	Equilibrium,
}

/// What one array kind does: the item it turns each convertible into, and the share of items
/// still unconverted after one pulse at each level above zero. The list's length caps the level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormationKindRule {
	pub converts: BTreeMap<ItemId, ItemId>,
	pub survives: Vec<f64>,
}

/// The formation-array mechanic: the buildings whose [`BuildingDef::formation_slots`] name sides
/// project one `size`-tile-square array area per slot, `gap` tiles off their footprint edge.
/// Belts crossing an active array turn what the array's kind converts, one pulse every
/// `pulse_seconds` an item spends inside.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Formation {
	pub gap: u8,
	pub size: u8,
	pub pulse_seconds: u8,
	pub kinds: BTreeMap<FormationKind, FormationKindRule>,
}

/// The group a building is listed under, in the order the palette shows the groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
	Extraction,
	Logistics,
	Storage,
	Production,
	Power,
	Infrastructure,
	/// Buildings only protogrid has, for trying a design in Simulate mode.
	Simulation,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingDef {
	pub id: BuildingId,
	/// English display name.
	pub name: String,
	/// The palette group the building is listed under.
	pub category: Category,
	/// The item that places this building; gameheads names a facility by it. Absent for logistics
	/// units, which the game lists no placing item for.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub item: Option<ItemId>,
	pub size: Size,
	pub ports: Vec<PortDef>,
	/// Power drawn while running; `0` for unpowered buildings.
	pub power_draw: u32,
	/// Power provided while running; `0` for buildings that generate none.
	pub power_supply: u32,
	/// Tiles of power coverage added on every side of the footprint; `0` for buildings that
	/// cover nothing.
	pub power_reach: u8,
	/// Set for buildings the game places only outside a facility; the palette does not list them.
	#[serde(default)]
	pub outside_only: bool,
	/// Set for bridges, splitters, convergers and underground pipe ends.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub logistics: Option<Logistics>,
	/// Set for the Depot Bus, Loader, Unloader and the PAC stores; the loader and unloader attach only
	/// to a bus.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub depot: Option<Depot>,
	/// Set for a building with storage behaviour, such as the Protocol Stash.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub storage: Option<Storage>,
	/// Set for the Rebuilding Supply Port: the batch its shared Rebuilding Depot spends every
	/// `period_seconds`, the items it accepts and the cap per item.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub rebuilding: Option<Rebuilding>,
	/// Set for mining rigs and pumps: what they can take from the world.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub extraction: Option<Extraction>,
	/// Set for a Gas Dispersing Unit: the environment it projects.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub environment: Option<EnvironmentSpec>,
	/// Set for a facility with a dedicated catalyst input, such as a transmuting unit.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub activation: Option<Activation>,
	/// Set for a crucible that forwards materials it does not react.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub passthrough: Option<Passthrough>,
	/// Set for a facility that hosts more than one recipe, such as the Expanded Crucible.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub cache_slots: Option<CacheSlots>,
	/// Set for the forges of luminance: the sides whose array area the building projects, one
	/// configurable slot each, in the order the slot numbers count.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub formation_slots: Option<Vec<Side>>,
	/// Set for buildings only protogrid has, the simulation's Spawner: they are no game building, so they have no
	/// share-code entry and no sprite.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub sim_only: bool,
}

/// What a building that takes its items from the world can deliver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Extraction {
	/// The items it can be set to take, one at a time.
	pub items: Vec<ItemId>,
	/// Items per minute the game data gives it; `None` when the data has no rate, and the rate is
	/// then up to the scenario like a depot's.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub per_minute: Option<f64>,
}

impl BuildingDef {
	/// The layer of an item or pipe control port, the unit that lets one item through and caps its
	/// flow; `None` for every other building.
	pub fn control_layer(&self) -> Option<Layer> {
		match self.id.0.as_str() {
			"item_control_port" => Some(Layer::Belt),
			"pipe_control_port" => Some(Layer::Pipe),
			_ => None,
		}
	}

	/// Whether this building can deliver items without being fed: it has an output port, no recipe of
	/// the catalog runs in it, and it is no logistics unit or control port.
	pub fn can_source(&self, catalog: &Catalog) -> bool {
		let outputs = self.ports.iter().any(|port| port.flow == Flow::Output);
		let moves_items = self.logistics.is_some() || self.control_layer().is_some();
		outputs
			&& !moves_items
			&& !catalog
				.recipes
				.values()
				.any(|recipe| catalog.runs(&self.id, recipe))
	}

	/// The layers the one item this building is set to can travel on: a control port's own layer, or the layer
	/// of each output port of a source, so a Spawner offers both and its item picks the active port. Empty for
	/// every other building.
	pub fn item_layers(&self, catalog: &Catalog) -> Vec<Layer> {
		if let Some(layer) = self.control_layer() {
			return vec![layer];
		}
		let mut layers: Vec<Layer> = Vec::new();
		if self.can_source(catalog) {
			for port in self.ports.iter().filter(|port| port.flow == Flow::Output) {
				if !layers.contains(&port.layer) {
					layers.push(port.layer);
				}
			}
		}
		layers
	}

	/// The most a lane carries of `item` out of this building: the cap of the first of its [`item_layers`] that
	/// carries it, or `None` when none does.
	///
	/// [`item_layers`]: Self::item_layers
	pub fn item_lane_cap(&self, catalog: &Catalog, item: &ItemId) -> Option<u8> {
		let kind = catalog.item(item)?.kind;
		self.item_layers(catalog)
			.into_iter()
			.find(|layer| layer.carries(kind))
			.map(Layer::lane_cap)
	}

	/// Whether this is a unit that can take the place of a conduit tile: a bridge, splitter, converger or
	/// control port.
	pub fn is_conduit_unit(&self) -> bool {
		matches!(
			self.logistics,
			Some(Logistics::Bridge | Logistics::Splitter | Logistics::Converger)
		) || self.control_layer().is_some()
	}

	/// Whether this building owns the tile its port meets, so it may join a facing port without a
	/// separate belt or pipe tile: a conduit unit or an underground link end. Every other building is a
	/// production body, which needs a carrier tile between its port and another body's.
	pub fn joins_directly(&self) -> bool {
		self.is_conduit_unit()
			|| matches!(
				self.logistics,
				Some(Logistics::UndergroundInlet | Logistics::UndergroundOutlet)
			)
	}

	/// The recipes this facility may run at once: one for a normal facility, or a cache-slot host's
	/// slots (the Expanded Crucible is the only such host).
	pub fn max_recipes(&self) -> u8 {
		self.cache_slots.as_ref().map_or(1, |slots| slots.max.max(1))
	}

	/// The single-recipe facility whose recipes a host may also run.
	pub fn recipe_source(&self) -> Option<&BuildingId> {
		self.cache_slots.as_ref().and_then(|slots| slots.source.as_ref())
	}
}

/// Physical state of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemKind {
	Solid,
	Liquid,
	Gas,
}

/// The quality tier of an item, which colours its frame in the game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rarity {
	#[default]
	Common,
	Uncommon,
	Rare,
	Epic,
	Legendary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemDef {
	pub id: ItemId,
	/// English display name.
	pub name: String,
	pub kind: ItemKind,
	#[serde(default)]
	pub rarity: Rarity,
	/// Id of the item whose picture this item shows, which names its sprite; absent when the game has
	/// none. Items that share a picture share this id.
	pub icon: Option<String>,
	/// `#rrggbb` of the item's material, read from its icon; absent when the icon gives no colour.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub color: Option<String>,
	/// Taken from the world by a mining rig, gas extractor or fluid pump instead of made by a recipe.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub extracted: bool,
	/// Places a building or decoration instead of being a carried good.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub placeable: bool,
}

/// A count of one item, as an ingredient or an outcome.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemStack {
	pub item: ItemId,
	pub count: u32,
}

/// The alternative outcome of a run: with `chance_percent` percent the run makes `count` of `item`
/// instead of its outputs, else it makes its outputs (observed in game; AKEData calls it `prob`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Byproduct {
	pub item: ItemId,
	pub count: u32,
	pub chance_percent: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecipeDef {
	pub id: RecipeId,
	/// Building that runs the recipe.
	pub building: BuildingId,
	pub inputs: Vec<ItemStack>,
	pub outputs: Vec<ItemStack>,
	/// What some runs make instead of `outputs`.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub byproduct: Option<Byproduct>,
	/// The gas whose active environment the facility must be completely inside to run this recipe.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub required_environment: Option<ItemId>,
	/// Seconds for one run.
	pub duration_seconds: f64,
}

/// Everything in one pinned game-data version.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
	/// Source data version, e.g. `1.7.2@12286495-6`.
	pub version: String,
	pub buildings: BTreeMap<BuildingId, BuildingDef>,
	/// Every released item, keyed by id.
	pub items: BTreeMap<ItemId, ItemDef>,
	/// Every recipe whose items are all released, keyed by id.
	pub recipes: BTreeMap<RecipeId, RecipeDef>,
	/// The formation-array mechanic of the forges of luminance; `None` for a game version without it.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub formation: Option<Formation>,
}

/// The catalog generated by `cargo run -p protogrid-datagen`, embedded at build time.
const BUNDLED_JSON: &str = include_str!("../../../../data/catalog.json");

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
	#[error("catalog JSON is invalid")]
	Parse(#[from] serde_json::Error),
}

impl Catalog {
	pub fn from_json(json: &str) -> Result<Self, CatalogError> {
		Ok(serde_json::from_str(json)?)
	}

	/// The catalog shipped with protogrid.
	pub fn bundled() -> Result<Self, CatalogError> {
		Self::from_json(BUNDLED_JSON)
	}

	pub fn building(&self, id: &BuildingId) -> Option<&BuildingDef> {
		self.buildings.get(id)
	}

	pub fn item(&self, id: &ItemId) -> Option<&ItemDef> {
		self.items.get(id)
	}

	/// The items a control port of `layer` can filter on, in name order: carried goods only, never
	/// the items that place a building.
	fn filterable_items(&self, layer: Layer) -> Vec<&ItemDef> {
		let mut items: Vec<&ItemDef> = self
			.items
			.values()
			.filter(|item| layer.carries(item.kind) && !item.placeable)
			.collect();
		items.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
		items
	}

	/// The items `def` can be set to, in name order: what a mining rig or pump can take, else the items
	/// its layers carry. Empty for a building without an item setting.
	pub fn settable_items(&self, def: &BuildingDef) -> Vec<&ItemDef> {
		if let Some(extraction) = &def.extraction {
			let mut items: Vec<&ItemDef> = extraction.items.iter().filter_map(|id| self.item(id)).collect();
			items.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
			return items;
		}
		let mut items: Vec<&ItemDef> = def
			.item_layers(self)
			.into_iter()
			.flat_map(|layer| self.filterable_items(layer))
			.collect();
		items.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
		items
	}

	pub fn recipe(&self, id: &RecipeId) -> Option<&RecipeDef> {
		self.recipes.get(id)
	}

	/// The buildings the game treats as one facility with `id`, `id` included: the same name and
	/// footprint, as with the solid and fluid refining unit. Fewest ports first, then by id.
	pub fn variants(&self, id: &BuildingId) -> Vec<&BuildingDef> {
		let Some(def) = self.building(id) else {
			return Vec::new();
		};
		let mut variants: Vec<&BuildingDef> = self
			.buildings
			.values()
			.filter(|other| other.name == def.name && other.size == def.size)
			.collect();
		variants.sort_by(|a, b| (a.ports.len(), &a.id).cmp(&(b.ports.len(), &b.id)));
		variants
	}

	/// One building per facility: the first of each [`Catalog::variants`] family, by id.
	pub fn facilities(&self) -> impl Iterator<Item = &BuildingDef> {
		self.buildings.values().filter(|def| {
			self.variants(&def.id)
				.first()
				.is_some_and(|first| first.id == def.id)
		})
	}

	/// Whether `building` is a variant of the facility that runs `recipe`.
	pub fn runs(&self, building: &BuildingId, recipe: &RecipeDef) -> bool {
		self.variants(building)
			.iter()
			.any(|def| def.id == recipe.building)
	}

	/// Whether `def` may run `recipe`: its own facility, or the source facility of its cache slots.
	pub fn hosts(&self, def: &BuildingDef, recipe: &RecipeDef) -> bool {
		self.runs(&def.id, recipe)
			|| def
				.recipe_source()
				.is_some_and(|source| self.runs(source, recipe))
	}

	/// The recipes a facility offers, in recipe-id order. A cache host offers its source facility's
	/// recipes, which are the same formulas as its own `_2` duplicates.
	pub fn recipes_for<'a>(&'a self, def: &'a BuildingDef) -> impl Iterator<Item = &'a RecipeDef> + 'a {
		let source = def.recipe_source();
		self.recipes.values().filter(move |recipe| match source {
			Some(source) => self.runs(source, recipe),
			None => self.runs(&def.id, recipe),
		})
	}

	/// The buildings that can project an environment of `gas`.
	pub fn environment_providers<'a>(
		&'a self,
		gas: &'a ItemId,
	) -> impl Iterator<Item = &'a BuildingDef> + 'a {
		self.buildings
			.values()
			.filter(move |def| def.environment.as_ref().is_some_and(|env| env.accepts(gas)))
	}

	/// Whether `building` has the pipe ports `recipe` needs: an input for a fluid or gas ingredient
	/// and an output for a fluid or gas outcome.
	pub fn supports(&self, building: &BuildingDef, recipe: &RecipeDef) -> bool {
		let fluid = |stacks: &[ItemStack]| {
			stacks.iter().any(|stack| {
				self.item(&stack.item)
					.is_some_and(|item| item.kind != ItemKind::Solid)
			})
		};
		let has_pipe = |flow| {
			building
				.ports
				.iter()
				.any(|port| port.layer == Layer::Pipe && port.flow == flow)
		};
		(!fluid(&recipe.inputs) || has_pipe(Flow::Input))
			&& (!fluid(&recipe.outputs) || has_pipe(Flow::Output))
	}

	/// The variant of `current`'s facility that runs `recipe`: `current` itself when it has the
	/// ports, else the smallest variant that does. `None` when the recipe is not the facility's.
	pub fn variant_for(&self, current: &BuildingId, recipe: &RecipeDef) -> Option<&BuildingDef> {
		let variants = self.variants(current);
		if !variants.iter().any(|def| def.id == recipe.building) {
			return None;
		}
		let keep = variants
			.iter()
			.find(|def| def.id == *current && self.supports(def, recipe));
		keep.or_else(|| variants.iter().find(|def| self.supports(def, recipe)))
			.copied()
	}
}

#[cfg(test)]
mod tests;
