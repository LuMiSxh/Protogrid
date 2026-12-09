// SPDX-License-Identifier: MPL-2.0
//! A tick-by-tick simulation of a blueprint with discrete items.
//!
//! It is built on the flow graph, so roles and wiring are the source of truth, and it is pure and
//! reproducible: no clock, and every roll (an array's per item, a machine's chance byproduct per
//! craft) comes from one run seed, so the same blueprint and seed play the same run. A caller plays it at any speed by stepping more or fewer
//! ticks per frame; [`TICKS_PER_SECOND`] ticks make one second of game time.
//!
//! - **Runs:** every belt or pipe run (a wire of the graph; an underground link joins its two runs into
//!   one) is a queue of discrete items, [`UNITS_PER_TILE`] units to the tile. Items move [`BELT_SPEED`]
//!   or [`PIPE_SPEED`] units a tick and keep a minimum spacing, so a full belt carries 30 a minute and
//!   a full pipe 120. An item is put on only when the entry is free; a head item that its far end does
//!   not take stays, and the queue behind it backs up tick by tick. A pipe is a stream of discrete
//!   fluid units, one unit per item of a recipe count. An underground gap adds its length to the run.
//! - **Sources** emit each item at its rate and stall when no run takes it. **Sinks** take everything.
//! - **Machines** hold one stack, [`STACK_SIZE`] items, of each input item and of each product item,
//!   independent of the recipe's counts. They take an input only while its stack has room, start a
//!   craft only when every input is there and every product, and the chance byproduct, each at its
//!   full count, still fits its stack, and take the recipe duration to finish. Products go out together,
//!   one per free connected output of the right layer, so several buffered products fill several
//!   belts in one tick; a product left over when every output is busy waits for the next free one,
//!   continuing after the output served last. Each craft rolls the chance byproduct once: with the
//!   recipe's percent chance it yields the byproduct's whole count instead of its outputs, else the
//!   outputs, never both.
//! - **Splitters** hand each item to the next output after the last served that takes it, in catalog
//!   port order; **convergers** serve their inputs in turn; **bridges** pass straight across;
//!   **control ports** pass only their item, at their limit. A control port right at the end of a
//!   zero-length run never lets a refused item on, so the unit before it skips that output; with
//!   a conduit in between the item gets on and jams the run.
//! - **Live edits:** [`TickSim::update`] swaps in a blueprint that changed while the simulation runs.
//!   The tick, every facility's cumulative counters, the machine buffers and the craft in progress
//!   where the recipe is unchanged, and the items on every conduit whose id survives all stay. A
//!   changed recipe restarts that machine's craft and keeps the buffers the new recipe still uses,
//!   clamped to a stack of [`STACK_SIZE`]. On a run whose geometry changed an item keeps its distance
//!   from the start of the conduit it is on; it is dropped when that conduit is gone, when it lies past
//!   the new end, or when the changed run would put it closer than a spacing to the item ahead, and the
//!   counts of a run that split go to the piece holding the first conduit it kept.
//!
//! Not modelled: power shortfall, the splitter's own throughput limit, items stalling a unit that is
//! not the one they sit before.

mod formation;
mod machine;
mod pace;
pub use pace::per_minute;
#[cfg(test)]
mod tests;
mod track;
mod unit;
pub use unit::{STORAGE_SLOTS, Slot};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::Serialize;

use super::graph::{self, Graph, Role};
use super::{Status, Supplies};
use crate::Scenario;
use crate::catalog::{Catalog, FormationKind, ItemId, Layer, Rebuilding};
use crate::geometry::Tile;
use crate::model::{Blueprint, Conduit, ConduitId, FacilityId, SheetId};
use crate::topology::{EnvironmentCover, Topology};
use machine::Machine;
use pace::Pace;
use track::{Segment, Track, tiles};
use unit::{Kind, Unit};
use unit::{activation_state, gas_state, passthrough_state};

use crate::formation::{areas as formation_areas, slot_kind};
pub use formation::DEFAULT_SEED;
use formation::{FormationSim, KindPulse, Roll, Stretch};

/// Ticks in one second of game time.
pub const TICKS_PER_SECOND: u32 = 50;
/// Sub-tile units in a tile; positions are exact integers in these.
pub const UNITS_PER_TILE: i32 = 1000;
/// Units a belt item moves a tick: half a tile a second.
pub const BELT_SPEED: i32 = 10;
/// Units between belt items: with [`BELT_SPEED`] this is one item every 2 s, 30 a minute.
pub const BELT_SPACING: i32 = 1000;
/// Pipes flow as fast as belts but hold four times the density, which makes 120 a minute.
pub const PIPE_SPEED: i32 = 10;
pub const PIPE_SPACING: i32 = 250;
/// Items of one item a machine holds as an input or an output: one stack.
pub const STACK_SIZE: u32 = 50;
/// A unit that passes or takes items counts as idle this many ticks after the last one.
pub const IDLE_AFTER_TICKS: u64 = 150;
/// A machine reads starved only after wanting an input this many ticks without a craft, so a belt
/// catching up for a tick or two does not flash the warning. The bundled blueprints show refill
/// cycles of about 36 ticks (the seed and water loops), so 42 hides those while a machine that
/// really lost its feed still warns within 0.85 s at [`TICKS_PER_SECOND`]. A gas or catalyst feed
/// also holds its environment this long after its minimum rate last held, so an arrival at exactly
/// the minimum does not blink when the oldest one leaves the one-minute window.
pub const STARVE_AFTER_TICKS: u32 = 42;
/// The window over which a Gas Dispersing Unit's accepted gas is counted: one minute.
pub const ENVIRONMENT_WINDOW_TICKS: u64 = 60 * TICKS_PER_SECOND as u64;

/// Adds `count` to `item`'s entry, cloning the id only when the key is new.
fn add_count(map: &mut BTreeMap<ItemId, u64>, item: &ItemId, count: u64) {
	if let Some(slot) = map.get_mut(item) {
		*slot += count;
	} else {
		map.insert(item.clone(), count);
	}
}

/// Adds `count` to `item`'s entry in a small facility tally.
fn add_tally(map: &mut Vec<(ItemId, u64)>, item: &ItemId, count: u64) {
	if let Some((_, slot)) = map.iter_mut().find(|(id, _)| id == item) {
		*slot += count;
	} else {
		map.push((item.clone(), count));
	}
}

/// Adds `amount` to `item`'s entry, cloning the id only when the key is new.
fn add_amount(map: &mut BTreeMap<ItemId, f64>, item: &ItemId, amount: f64) {
	if let Some(slot) = map.get_mut(item) {
		*slot += amount;
	} else {
		map.insert(item.clone(), amount);
	}
}

/// Items made and taken so far, per item.
#[derive(Debug, Clone, Default)]
struct Tally {
	produced: Vec<(ItemId, u64)>,
	consumed: Vec<(ItemId, u64)>,
	/// Items a storage facility took in; moving into storage is not consumption.
	stored: Vec<(ItemId, u64)>,
	/// Items a storage facility gave back to the factory or the depot; releasing storage is not
	/// production.
	released: Vec<(ItemId, u64)>,
	passed: u64,
	/// Every move counted, so a step can tell whether anything happened without summing the maps.
	moves: u64,
}

impl Tally {
	fn produce(&mut self, item: &ItemId, count: u64) {
		add_tally(&mut self.produced, item, count);
		self.moves += count;
	}

	fn consume(&mut self, item: &ItemId, count: u64) {
		add_tally(&mut self.consumed, item, count);
		self.moves += count;
	}

	fn store(&mut self, item: &ItemId, count: u64) {
		add_tally(&mut self.stored, item, count);
		self.moves += count;
	}

	fn release(&mut self, item: &ItemId, count: u64) {
		add_tally(&mut self.released, item, count);
		self.moves += count;
	}

	fn pass(&mut self, count: u64) {
		self.passed += count;
		self.moves += count;
	}
}

/// One sheet's depot pool at one tick: fractional stock and the flows since the run started.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct DepotTick {
	#[serde(skip_serializing_if = "BTreeMap::is_empty")]
	pub stock: BTreeMap<ItemId, f64>,
	#[serde(skip_serializing_if = "BTreeMap::is_empty")]
	pub supplied: BTreeMap<ItemId, f64>,
	#[serde(skip_serializing_if = "BTreeMap::is_empty")]
	pub deposited: BTreeMap<ItemId, u64>,
	#[serde(skip_serializing_if = "BTreeMap::is_empty")]
	pub withdrawn: BTreeMap<ItemId, u64>,
}

/// The runtime depot pool of one sheet: items are taken out whole and supplied as fractions of one.
#[derive(Debug, Clone, Default)]
pub(super) struct DepotPool {
	stock: BTreeMap<ItemId, f64>,
	supplied: BTreeMap<ItemId, f64>,
	deposited: BTreeMap<ItemId, u64>,
	withdrawn: BTreeMap<ItemId, u64>,
}

/// One sheet's shared Rebuilding Depot at one tick: whole-item stock, what the ports deposited and
/// what the supply attempts spent, since the run started.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RebuildingTick {
	#[serde(skip_serializing_if = "BTreeMap::is_empty")]
	pub stock: BTreeMap<ItemId, u64>,
	#[serde(skip_serializing_if = "BTreeMap::is_empty")]
	pub deposited: BTreeMap<ItemId, u64>,
	#[serde(skip_serializing_if = "BTreeMap::is_empty")]
	pub spent: BTreeMap<ItemId, u64>,
}

/// The runtime Rebuilding Depot of one sheet: whole items, capped per accepted item and spent in
/// batches. Every Rebuilding Supply Port on the sheet deposits into the same pool.
#[derive(Debug, Clone)]
pub(super) struct RebuildingPool {
	spec: Rebuilding,
	stock: BTreeMap<ItemId, u64>,
	deposited: BTreeMap<ItemId, u64>,
	spent: BTreeMap<ItemId, u64>,
}

impl RebuildingPool {
	fn new(spec: Rebuilding) -> Self {
		Self {
			spec,
			stock: BTreeMap::new(),
			deposited: BTreeMap::new(),
			spent: BTreeMap::new(),
		}
	}

	/// Takes one item in when it is a rebuild material and its stock is below the cap; false when the
	/// port must hold it back.
	fn deposit(&mut self, item: &ItemId) -> bool {
		if !self.spec.accepts(item) {
			return false;
		}
		let stock = self.stock.entry(item.clone()).or_default();
		if *stock >= u64::from(self.spec.cap) {
			return false;
		}
		*stock += 1;
		*self.deposited.entry(item.clone()).or_default() += 1;
		true
	}

	/// Spends one batch on every period boundary, all or nothing: a missing item fails the attempt
	/// and leaves the stock untouched.
	fn supply(&mut self, now: u64) {
		let period = u64::from(self.spec.period_seconds) * u64::from(TICKS_PER_SECOND);
		if period == 0 || !now.is_multiple_of(period) {
			return;
		}
		let enough = self
			.spec
			.batch
			.iter()
			.all(|part| self.stock.get(&part.item).copied().unwrap_or(0) >= u64::from(part.count));
		if !enough {
			return;
		}
		for part in &self.spec.batch {
			if let Some(stock) = self.stock.get_mut(&part.item) {
				*stock -= u64::from(part.count);
			}
			*self.spent.entry(part.item.clone()).or_default() += u64::from(part.count);
		}
	}

	fn inherit(&mut self, old: &Self) {
		self.stock = old.stock.clone();
		self.deposited = old.deposited.clone();
		self.spent = old.spent.clone();
	}

	fn tick(&self) -> RebuildingTick {
		RebuildingTick {
			stock: self.stock.clone(),
			deposited: self.deposited.clone(),
			spent: self.spent.clone(),
		}
	}
}

impl DepotPool {
	/// Adds one tick of each external supply rate to its stock, whether or not anything uses it.
	fn supply(&mut self, rates: &BTreeMap<ItemId, f64>) {
		for (item, rate) in rates {
			let added = pace::per_tick(*rate);
			add_amount(&mut self.stock, item, added);
			add_amount(&mut self.supplied, item, added);
		}
	}

	fn deposit(&mut self, item: &ItemId, count: u64) {
		add_amount(&mut self.stock, item, count as f64);
		add_count(&mut self.deposited, item, count);
	}

	fn available(&self, item: &ItemId) -> bool {
		self.stock.get(item).is_some_and(|stock| *stock >= 1.0 - 1e-9)
	}

	/// Takes one whole item out when the stock holds at least one.
	fn withdraw(&mut self, item: &ItemId) -> bool {
		let Some(stock) = self.stock.get_mut(item) else {
			return false;
		};
		if *stock < 1.0 - 1e-9 {
			return false;
		}
		*stock = (*stock - 1.0).max(0.0);
		add_count(&mut self.withdrawn, item, 1);
		true
	}

	fn tick(&self) -> DepotTick {
		DepotTick {
			stock: self.stock.clone(),
			supplied: self.supplied.clone(),
			deposited: self.deposited.clone(),
			withdrawn: self.withdrawn.clone(),
		}
	}
}

/// An item on a conduit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CarriedItem {
	pub item: ItemId,
	/// Tiles from the start of the conduit. An item in an underground gap sits past the conduit's end,
	/// up to where the next conduit starts.
	pub position: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConduitTick {
	/// Head first: the item nearest the far end comes first.
	pub items: Vec<CarriedItem>,
	/// Items put on the run so far, per item. A run through an underground link is one run, so its
	/// conduits share the count.
	pub entered: Arc<BTreeMap<ItemId, u64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FacilityTick {
	pub status: Status,
	/// How far the running craft is, `0..=1`; zero for anything but a machine.
	pub progress: f64,
	/// A machine's input buffer.
	pub inputs: BTreeMap<ItemId, u32>,
	/// A machine's output buffer.
	pub outputs: BTreeMap<ItemId, u32>,
	/// Items made so far: a machine's products when a craft ends, a source's items when emitted.
	pub produced: BTreeMap<ItemId, u64>,
	/// Items taken so far: a machine's inputs when a craft starts, a sink's items.
	pub consumed: BTreeMap<ItemId, u64>,
	/// Items a storage or depot facility has taken in.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub stored: BTreeMap<ItemId, u64>,
	/// Items a storage or depot facility has given back to the factory or the depot.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub released: BTreeMap<ItemId, u64>,
	/// Items a splitter, converger, bridge or control port has passed on.
	pub passed: u64,
	/// A Protocol Stash's slots in order, `None` for an empty one; empty for any other facility.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub storage: Vec<Option<Slot>>,
}

/// The tick each array area last converted at, named by its top-left tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ArrayPulse {
	pub area: Tile,
	pub at: u64,
}

/// Everything a caller needs to draw the simulation at one tick. It owns its items and counters,
/// sharing only the cumulative run counts, so a caller can hold it while the simulation advances;
/// build it once per frame, not per tick.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TickState {
	pub tick: u64,
	pub conduits: BTreeMap<ConduitId, ConduitTick>,
	pub facilities: BTreeMap<FacilityId, FacilityTick>,
	/// Each active environment provider and the gas it disperses.
	pub environments: BTreeMap<FacilityId, ItemId>,
	/// Each sheet's depot pool, by sheet.
	pub depots: BTreeMap<SheetId, DepotTick>,
	/// Each sheet's shared Rebuilding Depot, by sheet; only sheets with a Rebuilding Supply Port.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub rebuilding: BTreeMap<SheetId, RebuildingTick>,
	/// Every array area that has converted, and the tick it last did.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub pulses: Vec<ArrayPulse>,
	/// The run seed every roll of the simulation comes from.
	pub seed: u64,
}

#[derive(Debug)]
pub struct TickSim {
	graph: Graph,
	tracks: Vec<Track>,
	units: Vec<Unit>,
	/// The projected array areas, with the belt stretches inside them.
	formations: Vec<FormationSim>,
	/// The tick each array area last converted at, by its top-left tile.
	pulses: BTreeMap<Tile, u64>,
	/// For each facility, the providers that cover it completely, by gas.
	environments: EnvironmentCover,
	/// The node indices of the environment providers, so a tick only visits those.
	providers: Vec<usize>,
	/// Whether each node is a machine with an environment-sensitive recipe.
	needs_environment: Vec<bool>,
	/// Each sheet's pool, keyed by sheet; the pools outlive every blueprint edit.
	depots: BTreeMap<SheetId, DepotPool>,
	/// Each sheet's shared Rebuilding Depot, keyed by sheet; the pools outlive every blueprint edit.
	rebuilding: BTreeMap<SheetId, RebuildingPool>,
	/// The sheets whose depot flag lets external supply reach their pool.
	depot_sheets: BTreeSet<SheetId>,
	/// The resolved external supply rates per item, in items per minute.
	supplies: BTreeMap<ItemId, f64>,
	/// The run seed: arrays mix it with their tile, machines with their facility.
	seed: u64,
	tick: u64,
}

impl TickSim {
	/// Assembles the graph, its tracks, its units and its array areas from `blueprint`.
	fn assembled(
		blueprint: &Blueprint,
		catalog: &Catalog,
		scenario: &Scenario,
		seed: u64,
	) -> (Graph, Vec<Track>, Vec<Unit>, Vec<FormationSim>) {
		let graph = graph::build(blueprint, catalog, scenario);
		let (tracks, run_tiles): (Vec<Track>, Vec<Vec<Option<Tile>>>) = graph
			.wires
			.iter()
			.map(|wire| track_of(&graph, blueprint, wire))
			.unzip();
		let units = graph
			.nodes
			.iter()
			.map(|node| unit_of(node, blueprint, catalog, seed))
			.collect();
		let formations = formations_of(blueprint, catalog, &graph, &tracks, &run_tiles, 0, seed);
		(graph, tracks, units, formations)
	}

	/// A simulation rolling from [`DEFAULT_SEED`].
	pub fn new(blueprint: &Blueprint, catalog: &Catalog, scenario: &Scenario) -> Self {
		Self::seeded(blueprint, catalog, scenario, DEFAULT_SEED)
	}

	/// A simulation whose every roll comes from `seed`: the same seed plays the same run.
	pub fn seeded(blueprint: &Blueprint, catalog: &Catalog, scenario: &Scenario, seed: u64) -> Self {
		let (graph, tracks, mut units, formations) = Self::assembled(blueprint, catalog, scenario, seed);
		for (node, unit) in graph.nodes.iter().zip(&mut units) {
			if let Some(prime) = scenario.primes.get(&node.id) {
				unit.prime(&prime.item, prime.count);
			}
		}
		let rebuilding = rebuilding_pools(&graph);
		let providers = provider_indices(&graph);
		let needs_environment = environment_nodes(&graph);
		Self {
			graph,
			tracks,
			units,
			formations,
			pulses: BTreeMap::new(),
			environments: environment_map(blueprint, catalog),
			providers,
			needs_environment,
			depots: pool_sheets(blueprint),
			rebuilding,
			depot_sheets: depot_sheets(blueprint),
			supplies: resolve_supplies(catalog, &scenario.supplies),
			seed,
			tick: 0,
		}
	}

	/// The run seed the simulation rolls from.
	pub fn seed(&self) -> u64 {
		self.seed
	}

	pub fn tick(&self) -> u64 {
		self.tick
	}

	/// Plays one tick: every item moves on, the arrays pulse, then every facility acts, in
	/// blueprint order.
	pub fn step(&mut self) {
		self.tracks.iter_mut().for_each(Track::advance);
		self.tick += 1;
		for &sheet in &self.depot_sheets {
			if let Some(pool) = self.depots.get_mut(&sheet) {
				pool.supply(&self.supplies);
			}
		}
		for pool in self.rebuilding.values_mut() {
			pool.supply(self.tick);
		}
		self.pulse_formations();
		let active: BTreeMap<FacilityId, ItemId> = if self.providers.is_empty() {
			BTreeMap::new()
		} else {
			let now = self.tick;
			let mut active = BTreeMap::new();
			for &index in &self.providers {
				if let Some(gas) = self.units[index].environment(now) {
					active.insert(self.graph.nodes[index].id, gas.clone());
				}
			}
			active
		};
		let mut ready = Vec::new();
		for (index, (node, unit)) in self.graph.nodes.iter().zip(&mut self.units).enumerate() {
			if unit.kind.is_inert() {
				continue;
			}
			ready.clear();
			if self.needs_environment[index]
				&& let Role::Machine { machines, .. } = &node.role
			{
				ready.extend(machines.iter().map(|spec| {
					spec.environment.as_ref().is_none_or(|gas| {
						active.iter().any(|(&provider, active_gas)| {
							active_gas == gas
								&& self
									.environments
									.get(&node.id)
									.and_then(|by_gas| by_gas.get(gas))
									.is_some_and(|providers| providers.contains(&provider))
						})
					})
				}));
			}
			unit.step(
				node,
				&mut self.tracks,
				&mut self.depots,
				&mut self.rebuilding,
				self.tick,
				&ready,
			);
		}
	}

	pub fn run(&mut self, ticks: u64) {
		(0..ticks).for_each(|_| self.step());
	}

	/// Pulses every array area whose forges run, on the wall-clock lattice, books the swaps on the
	/// first running forge, and notes the tick of every area that converted.
	fn pulse_formations(&mut self) {
		if self.formations.is_empty() {
			return;
		}
		let now = self.tick;
		if !self.formations.iter().any(|formation| formation.due(now)) {
			return;
		}
		let readiness: Vec<bool> = self.units.iter().map(|unit| unit.activation_ready(now)).collect();
		let mut pulsed: Vec<(Tile, u64)> = Vec::new();
		for formation in &mut self.formations {
			let Some((forge, swaps)) = formation.pulse(&readiness, &mut self.tracks, now) else {
				continue;
			};
			for (base, converted) in &swaps {
				self.units[forge].tally.consume(base, 1);
				self.units[forge].tally.produce(converted, 1);
			}
			if !swaps.is_empty() {
				pulsed.push((formation.area, now));
			}
		}
		for (area, at) in pulsed {
			self.pulses.insert(area, at);
		}
	}

	/// Applies a blueprint that changed under a running simulation: the tick and the cumulative tallies
	/// stay, and so does as much item state as the surviving ids still support. Facilities and conduits
	/// that are gone lose their state; new ones start at their own tick 0.
	pub fn update(&mut self, blueprint: &Blueprint, catalog: &Catalog, scenario: &Scenario) {
		let (graph, mut tracks, mut units, mut formations) =
			Self::assembled(blueprint, catalog, scenario, self.seed);
		let old_units: BTreeMap<FacilityId, Unit> = std::mem::take(&mut self.units)
			.into_iter()
			.zip(self.graph.nodes.iter().map(|node| node.id))
			.map(|(unit, id)| (id, unit))
			.collect();
		let old_tracks = std::mem::take(&mut self.tracks);

		for track in &mut tracks {
			track.admit(old_tracks.iter());
		}
		for old in &old_tracks {
			let owner = old
				.segments
				.iter()
				.find_map(|segment| tracks.iter().position(|track| track.holds(segment.conduit)));
			if let Some(index) = owner {
				tracks[index].add_entered(old);
			}
		}
		for (node, unit) in graph.nodes.iter().zip(&mut units) {
			if let Some(old) = old_units.get(&node.id) {
				unit.inherit(old);
			}
		}
		// A rebuilt area starts its pulse lattice at the current tick, so a running design keeps
		// its cadence through an edit; its conversion credit starts over, and so do its pulses.
		for formation in &mut formations {
			formation.anchor(self.tick);
		}
		self.pulses.clear();

		let rebuilding = rebuilding_pools(&graph);
		let providers = provider_indices(&graph);
		let needs_environment = environment_nodes(&graph);
		self.graph = graph;
		self.tracks = tracks;
		self.units = units;
		self.formations = formations;
		self.environments = environment_map(blueprint, catalog);
		self.providers = providers;
		self.needs_environment = needs_environment;
		// A surviving sheet keeps its stock; a new sheet starts empty and a removed one drops out.
		let mut old = std::mem::take(&mut self.depots);
		self.depots = blueprint
			.sheets()
			.keys()
			.map(|&sheet| (sheet, old.remove(&sheet).unwrap_or_default()))
			.collect();
		// A surviving sheet keeps what its Rebuilding Depot holds; a sheet that lost its port drops it.
		let mut old = std::mem::take(&mut self.rebuilding);
		self.rebuilding = rebuilding;
		for (sheet, pool) in &mut self.rebuilding {
			if let Some(old) = old.remove(sheet) {
				pool.inherit(&old);
			}
		}
		self.depot_sheets = depot_sheets(blueprint);
		self.supplies = resolve_supplies(catalog, &scenario.supplies);
	}

	pub fn state(&self) -> TickState {
		let mut conduits = BTreeMap::new();
		for track in &self.tracks {
			let mut items: BTreeMap<ConduitId, Vec<CarriedItem>> = track
				.segments
				.iter()
				.map(|segment| (segment.conduit, Vec::new()))
				.collect();
			for carried in track.carried() {
				if let Some(Segment { conduit, start }) = track.segment_at(carried.at) {
					items.entry(conduit).or_default().push(CarriedItem {
						item: carried.item.clone(),
						position: tiles(carried.at - start),
					});
				}
			}
			let entered = Arc::new(track.entered.clone());
			for (conduit, items) in items {
				conduits.insert(
					conduit,
					ConduitTick {
						items,
						entered: Arc::clone(&entered),
					},
				);
			}
		}
		let facilities = self
			.graph
			.nodes
			.iter()
			.zip(&self.units)
			.map(|(node, unit)| (node.id, facility_tick(unit, self.tick)))
			.collect();
		let environments = self
			.graph
			.nodes
			.iter()
			.zip(&self.units)
			.filter_map(|(node, unit)| Some((node.id, unit.environment_now(self.tick)?.clone())))
			.collect();
		TickState {
			tick: self.tick,
			conduits,
			facilities,
			environments,
			depots: self
				.depots
				.iter()
				.map(|(&sheet, pool)| (sheet, pool.tick()))
				.collect(),
			rebuilding: self
				.rebuilding
				.iter()
				.map(|(&sheet, pool)| (sheet, pool.tick()))
				.collect(),
			pulses: self
				.pulses
				.iter()
				.map(|(&area, &at)| ArrayPulse { area, at })
				.collect(),
			seed: self.seed,
		}
	}
}

/// An empty pool for every sheet, so the state always names them all.
fn pool_sheets(blueprint: &Blueprint) -> BTreeMap<SheetId, DepotPool> {
	blueprint
		.sheets()
		.keys()
		.map(|&sheet| (sheet, DepotPool::default()))
		.collect()
}

/// One pool for every sheet with a Rebuilding Supply Port; the first port on a sheet carries the spec
/// every port there shares.
fn rebuilding_pools(graph: &Graph) -> BTreeMap<SheetId, RebuildingPool> {
	let mut pools = BTreeMap::new();
	for node in &graph.nodes {
		if let Role::Rebuilding { sheet, spec } = &node.role {
			pools
				.entry(*sheet)
				.or_insert_with(|| RebuildingPool::new(spec.clone()));
		}
	}
	pools
}

/// The node indices of the environment providers, so a tick visits only those units.
fn provider_indices(graph: &Graph) -> Vec<usize> {
	graph
		.nodes
		.iter()
		.enumerate()
		.filter_map(|(index, node)| matches!(node.role, Role::Environment(_)).then_some(index))
		.collect()
}

/// Whether each node hosts a machine whose recipe needs an active environment.
fn environment_nodes(graph: &Graph) -> Vec<bool> {
	graph
		.nodes
		.iter()
		.map(|node| {
			matches!(&node.role, Role::Machine { machines, .. } if machines.iter().any(|spec| spec.environment.is_some()))
		})
		.collect()
}

/// The sheets whose depot flag lets external supply reach their pool.
fn depot_sheets(blueprint: &Blueprint) -> BTreeSet<SheetId> {
	blueprint
		.sheets()
		.iter()
		.filter_map(|(&sheet, found)| found.depot.then_some(sheet))
		.collect()
}

/// The external supplies this run draws: the explicit rates plus, for a default, every extracted
/// solid at [`super::DEFAULT_SUPPLY`]. Zero rates are left out.
fn resolve_supplies(catalog: &Catalog, supplies: &Supplies) -> BTreeMap<ItemId, f64> {
	let mut rates = BTreeMap::new();
	for item in catalog.items.keys().chain(supplies.rates.keys()) {
		let rate = supplies.rate(catalog, item);
		if rate > 0.0 {
			rates.insert(item.clone(), rate);
		}
	}
	rates
}

/// Which providers cover each facility completely, by gas, across every sheet.
fn environment_map(blueprint: &Blueprint, catalog: &Catalog) -> EnvironmentCover {
	blueprint
		.sheets()
		.values()
		.flat_map(|sheet| Topology::new(sheet, catalog).environment_cover())
		.collect()
}

fn facility_tick(unit: &Unit, now: u64) -> FacilityTick {
	let (progress, inputs, outputs) = match unit.machines() {
		[] => (0.0, BTreeMap::new(), BTreeMap::new()),
		machines => {
			let progress = machines.iter().map(Machine::progress).fold(0.0, f64::max);
			let mut inputs: BTreeMap<ItemId, u32> = BTreeMap::new();
			let mut outputs: BTreeMap<ItemId, u32> = BTreeMap::new();
			for machine in machines {
				for (item, count) in machine.inputs() {
					if count > 0 {
						*inputs.entry(item.clone()).or_default() += count;
					}
				}
				for (item, count) in machine.outputs() {
					*outputs.entry(item.clone()).or_default() += count;
				}
			}
			(progress, inputs, outputs)
		}
	};
	FacilityTick {
		status: unit.status(now),
		progress,
		inputs,
		outputs,
		produced: unit.tally.produced.iter().cloned().collect(),
		consumed: unit.tally.consumed.iter().cloned().collect(),
		stored: unit.tally.stored.iter().cloned().collect(),
		released: unit.tally.released.iter().cloned().collect(),
		passed: unit.tally.passed,
		storage: unit.storage(),
	}
}

fn find_conduit(blueprint: &Blueprint, id: ConduitId) -> Option<&Conduit> {
	blueprint
		.sheets()
		.values()
		.find_map(|sheet| sheet.conduits.get(&id))
}

/// The array areas with the belt stretches inside them, in tile order, their pulse lattice
/// anchored at `now`. A stretch covers the sub-tile units whose tile lies inside the area's rect.
fn formations_of(
	blueprint: &Blueprint,
	catalog: &Catalog,
	graph: &Graph,
	tracks: &[Track],
	run_tiles: &[Vec<Option<Tile>>],
	now: u64,
	seed: u64,
) -> Vec<FormationSim> {
	let Some(spec) = catalog.formation.as_ref() else {
		return Vec::new();
	};
	let unit_of: BTreeMap<FacilityId, usize> = graph
		.nodes
		.iter()
		.enumerate()
		.map(|(index, node)| (node.id, index))
		.collect();
	let kinds: BTreeMap<FormationKind, KindPulse> = spec
		.kinds
		.iter()
		.map(|(kind, rule)| {
			(
				*kind,
				KindPulse {
					converts: rule.converts.clone(),
					survives: rule.survives.clone(),
				},
			)
		})
		.collect();
	let period = u64::from(spec.pulse_seconds) * u64::from(TICKS_PER_SECOND);
	blueprint
		.sheets()
		.values()
		.flat_map(|sheet| formation_areas(sheet, catalog))
		.filter_map(|area| {
			let slots = area
				.slots
				.iter()
				.map(|&(facility, slot)| {
					let (_, placed) = blueprint.facility(facility)?;
					Some((unit_of.get(&facility).copied()?, slot_kind(placed, slot)))
				})
				.collect::<Option<Vec<(usize, FormationKind)>>>()?;
			Some(FormationSim::new(
				area.rect.min,
				stretches_inside(&area.rect, tracks, run_tiles),
				slots,
				kinds.clone(),
				period,
				now,
				seed,
			))
		})
		.collect()
}

/// The belt stretches of every run that lie inside `rect`, in track then position order.
fn stretches_inside(
	rect: &crate::geometry::Rect,
	tracks: &[Track],
	run_tiles: &[Vec<Option<Tile>>],
) -> Vec<Stretch> {
	let mut stretches = Vec::new();
	for (track, tiles) in run_tiles.iter().enumerate() {
		if tracks.get(track).is_none_or(|track| track.layer() != Layer::Belt) {
			continue;
		}
		let mut open: Option<i32> = None;
		for (index, tile) in tiles.iter().enumerate() {
			let inside = tile.is_some_and(|tile| rect.contains(tile));
			match (inside, open) {
				(true, None) => open = Some(index as i32),
				(false, Some(from)) => {
					stretches.push(Stretch {
						track,
						from: from * UNITS_PER_TILE,
						to: index as i32 * UNITS_PER_TILE,
					});
					open = None;
				}
				_ => {}
			}
		}
		if let Some(from) = open {
			stretches.push(Stretch {
				track,
				from: from * UNITS_PER_TILE,
				to: tiles.len() as i32 * UNITS_PER_TILE,
			});
		}
	}
	stretches
}

/// The run of a wire: its conduits one after the other, with an underground gap, the tiles between
/// the end of one conduit and the start of the next, added between them. The tiles run alongside
/// the run, `None` over a gap, so an array area can name the stretches that lie inside it.
fn track_of(graph: &Graph, blueprint: &Blueprint, wire: &graph::Wire) -> (Track, Vec<Option<Tile>>) {
	let mut segments = Vec::new();
	let mut run_tiles: Vec<Option<Tile>> = Vec::new();
	let mut end = 0;
	let mut last = None;
	for &id in &wire.conduits {
		let Some(conduit) = find_conduit(blueprint, id) else {
			continue;
		};
		let path = &conduit.path;
		if let Some(previous) = last {
			let gap = spanned(path.first(), previous).saturating_sub(1);
			end += gap as i32 * UNITS_PER_TILE;
			run_tiles.extend(std::iter::repeat_n(None, gap as usize));
		}
		segments.push(Segment {
			conduit: id,
			start: end,
		});
		run_tiles.extend(path.tiles().iter().copied().map(Some));
		end += path.tiles().len() as i32 * UNITS_PER_TILE;
		last = Some(path.last());
	}
	let filter = match graph.node_of(wire.to).map(|node| &node.role) {
		Some(Role::Control { item, .. }) if wire.conduits.is_empty() => item.clone(),
		_ => None,
	};
	let track = Track::new(wire.layer, end, segments, filter);
	(track, run_tiles)
}

fn spanned(a: crate::Tile, b: crate::Tile) -> u32 {
	a.x.abs_diff(b.x) + a.y.abs_diff(b.y)
}

fn unit_of(node: &graph::Node, blueprint: &Blueprint, catalog: &Catalog, seed: u64) -> Unit {
	let kind = match &node.role {
		Role::Unpowered => Kind::Inert(Status::Unpowered),
		Role::Idle | Role::Link => Kind::Inert(Status::Idle),
		Role::Source(_) if node.outs().is_empty() => Kind::Inert(Status::Unconnected),
		Role::Source(lanes) => Kind::Source {
			lanes: lanes
				.iter()
				.map(|lane| (lane.item.clone(), lane.layer, Pace::new(lane.rate)))
				.collect(),
			stalled: false,
		},
		Role::Sink => Kind::Sink,
		Role::Depot {
			sheet,
			deposit,
			withdraw,
			enabled,
		} => Kind::Depot {
			sheet: *sheet,
			deposit: *deposit,
			withdraw: withdraw
				.iter()
				.map(|port| {
					(
						port.port,
						port.item.clone(),
						port.layer,
						Pace::new(f64::from(Layer::lane_cap(port.layer))),
					)
				})
				.collect(),
			enabled: *enabled,
			stalled: false,
			empty: Vec::new(),
		},
		Role::Storage { sheet, mode, enabled } => Kind::Storage {
			sheet: *sheet,
			slots: std::array::from_fn(|_| None),
			mode: *mode,
			enabled: *enabled,
			clogged: false,
		},
		Role::Rebuilding { sheet, .. } => Kind::Rebuilding {
			sheet: *sheet,
			clogged: false,
		},
		Role::Environment(spec) => Kind::Environment {
			spec: spec.clone(),
			state: gas_state(
				blueprint
					.facility(node.id)
					.and_then(|(_, facility)| facility.settings.environment.clone()),
			),
		},
		Role::Bridge => Kind::Bridge,
		Role::Splitter | Role::Converger => Kind::Pass {
			only: None,
			gate: None,
		},
		Role::Control { item, limit } => Kind::Pass {
			only: item.clone(),
			gate: limit.map(Pace::new),
		},
		Role::Machine {
			machines,
			passthrough,
			activation,
		} => {
			let placed = blueprint.facility(node.id).map(|(_, facility)| facility);
			let recipes: Vec<crate::catalog::RecipeDef> = placed
				.map(|facility| {
					facility
						.recipes()
						.filter_map(|id| catalog.recipe(id))
						.cloned()
						.collect()
				})
				.unwrap_or_default();
			if recipes.len() != machines.len() {
				Kind::Inert(Status::Idle)
			} else {
				Kind::Machine {
					machines: recipes
						.into_iter()
						.zip(machines)
						.enumerate()
						.map(|(index, (recipe, spec))| {
							let roll = Roll::for_machine(seed, node.id, index);
							Machine::new(recipe, &spec.outputs, spec.environment.clone(), roll)
						})
						.collect(),
					passthrough: passthrough.map(passthrough_state),
					activation: activation.clone().map(activation_state),
				}
			}
		}
	};
	Unit::new(kind)
}
