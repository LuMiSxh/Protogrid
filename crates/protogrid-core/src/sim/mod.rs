// SPDX-License-Identifier: MPL-2.0
//! The tick simulation of a blueprint: discrete items on every belt and pipe, machine buffers and
//! crafts, and a status for every facility.
//!
//! It is pure and deterministic (no clock; its rolls come from a seed the caller names), and it shares
//! the flow graph in [`graph`] with the rest of the simulation. [`TickSim`] plays it a tick at a time; [`TICKS_PER_SECOND`] ticks
//! make one second of game time. A caller draws the result from a [`TickState`].

mod graph;
mod tick;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::catalog::{Aliases, Catalog, ItemId, ItemKind};
use crate::model::FacilityId;
pub use tick::{
	ArrayPulse, BELT_SPACING, BELT_SPEED, CarriedItem, ConduitTick, DEFAULT_SEED, DepotTick, FacilityTick,
	PIPE_SPACING, PIPE_SPEED, RebuildingTick, STACK_SIZE, STARVE_AFTER_TICKS, STORAGE_SLOTS, Slot,
	TICKS_PER_SECOND, TickSim, TickState, UNITS_PER_TILE, per_minute,
};

/// The default external supply of an extracted solid, in items per minute, when the scenario sets no
/// rate for it.
pub const DEFAULT_SUPPLY: f64 = 1000.0;

/// How fast the input buildings deliver, in items per minute: Depot Unloaders, the Automation-Core, the
/// Sub-PAC and the like. The item is the facility's own setting ([`crate::model::Settings::item`]); a source
/// without an item, or one whose data gives a rate of its own such as a mining rig, takes no entry. A source
/// that cannot get its items onto a lane delivers less.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
	#[serde(deserialize_with = "sources_or_nothing")]
	pub sources: BTreeMap<FacilityId, f64>,
	/// Items a machine already holds when a fresh run starts, so a seed loop can begin.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub primes: BTreeMap<FacilityId, Prime>,
	/// External supply rates; empty means the defaults.
	#[serde(default, skip_serializing_if = "Supplies::is_default")]
	pub supplies: Supplies,
}

/// External supply rates the blueprint draws from outside its facilities, in items per minute. With no
/// override, every extracted solid item gets [`DEFAULT_SUPPLY`]; fluids and gases get none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Supplies {
	/// Whether the built-in default for extracted solids applies.
	#[serde(default = "default_true")]
	pub defaults: bool,
	/// Explicit per-item rates that override the defaults, including zero for an item that is off.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub rates: BTreeMap<ItemId, f64>,
}

impl Default for Supplies {
	fn default() -> Self {
		Self {
			defaults: true,
			rates: BTreeMap::new(),
		}
	}
}

impl Supplies {
	pub fn is_default(&self) -> bool {
		self.defaults && self.rates.is_empty()
	}

	/// The items per minute supplied of `item`: its explicit rate when set, else [`DEFAULT_SUPPLY`] for
	/// an extracted solid, else zero.
	pub fn rate(&self, catalog: &Catalog, item: &ItemId) -> f64 {
		if let Some(rate) = self.rates.get(item) {
			return *rate;
		}
		match catalog.item(item) {
			Some(found) if self.defaults && found.extracted && found.kind == ItemKind::Solid => {
				DEFAULT_SUPPLY
			}
			_ => 0.0,
		}
	}

	pub(crate) fn set(&mut self, item: ItemId, rate: f64) {
		self.rates.insert(item, rate);
	}

	pub(crate) fn remove(&mut self, item: &ItemId) {
		self.rates.remove(item);
	}
}

fn default_true() -> bool {
	true
}

/// A machine's starting input buffer for a fresh run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prime {
	pub item: ItemId,
	pub count: u32,
}

/// An entry of the first scenario shape, a rate per item, is dropped: it cannot say which item the facility
/// is set to.
fn sources_or_nothing<'de, D: serde::Deserializer<'de>>(
	deserializer: D,
) -> Result<BTreeMap<FacilityId, f64>, D::Error> {
	#[derive(Deserialize)]
	#[serde(untagged)]
	enum Entry {
		Rate(f64),
		PerItem(#[expect(dead_code, reason = "only tells the old shape apart")] BTreeMap<ItemId, f64>),
	}
	let entries = BTreeMap::<FacilityId, Entry>::deserialize(deserializer)?;
	Ok(entries
		.into_iter()
		.filter_map(|(facility, entry)| match entry {
			Entry::Rate(rate) => Some((facility, rate)),
			Entry::PerItem(_) => None,
		})
		.collect())
}

impl Scenario {
	/// Renames the item ids of primes and supply rates, adding up rates whose ids now coincide; see
	/// [`crate::Blueprint::migrate`].
	pub(crate) fn migrate(&mut self, aliases: &Aliases) {
		for prime in self.primes.values_mut() {
			aliases.rename_item(&mut prime.item);
		}
		let mut rates = BTreeMap::new();
		for (mut item, rate) in std::mem::take(&mut self.supplies.rates) {
			aliases.rename_item(&mut item);
			*rates.entry(item).or_insert(0.0) += rate;
		}
		self.supplies.rates = rates;
	}

	pub fn is_empty(&self) -> bool {
		self.sources.is_empty() && self.primes.is_empty() && self.supplies.is_default()
	}

	/// Sets what `facility` delivers; a rate of `None` or zero removes it.
	pub(crate) fn set(&mut self, facility: FacilityId, rate: Option<f64>) {
		match rate.filter(|rate| *rate > 0.0) {
			Some(rate) => self.sources.insert(facility, rate),
			None => self.sources.remove(&facility),
		};
	}

	/// Sets what `facility` holds at the start of a fresh run; `None` clears it.
	pub(crate) fn set_prime(&mut self, facility: FacilityId, prime: Option<Prime>) {
		match prime {
			Some(prime) => self.primes.insert(facility, prime),
			None => self.primes.remove(&facility),
		};
	}

	pub(crate) fn drop_facilities(&mut self, doomed: &BTreeSet<FacilityId>) {
		self.sources.retain(|facility, _| !doomed.contains(facility));
		self.primes.retain(|facility, _| !doomed.contains(facility));
	}
}

/// What a facility does in the tick simulation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
	/// Working at full speed.
	Running,
	/// Short of these inputs.
	Starved {
		missing: Vec<ItemId>,
	},
	/// The recipe needs an active gaseous environment of this gas, and none covers the facility.
	Environment {
		gas: ItemId,
	},
	/// The facility's dedicated activation input has not received enough of this item.
	Activation {
		item: ItemId,
	},
	/// An output item holds a full stack of 50, so the machine can no longer finish a craft; a source's
	/// items no longer get away.
	Clogged,
	/// An input item holds a full stack of 50 while the machine still crafts and hands out.
	Overfed,
	Unpowered,
	/// A source with no conduit leaving it.
	Unconnected,
	/// Nothing to do: no recipe, or nothing flowing.
	Idle,
}
