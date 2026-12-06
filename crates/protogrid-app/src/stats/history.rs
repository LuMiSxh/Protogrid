// SPDX-License-Identifier: MPL-2.0
//! Run history: the per-tick samples, the cache that appends them and the per-item and per-facility totals.

use std::collections::{BTreeMap, BTreeSet};

use protogrid_core::FacilityId;
use protogrid_core::catalog::ItemId;
use protogrid_core::sim::{Status, TICKS_PER_SECOND, TickState};

/// How many ticks make one history point.
const SAMPLE_TICKS: u64 = TICKS_PER_SECOND as u64;

/// One item's cumulative totals, current rates and one-second history.
#[derive(Debug, Clone, Default)]
pub struct ItemStat {
	pub produced: u64,
	pub consumed: u64,
	pub peak_produced: f64,
	pub peak_consumed: f64,
	pub produced_rate: f64,
	pub consumed_rate: f64,
	pub surplus: f64,
	pub stock: f64,
	pub history: Vec<ItemPoint>,
}

/// One item at one sampled second: its rates and the depot stock it had then.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemPoint {
	pub tick: u64,
	pub produced: f64,
	pub consumed: f64,
	pub surplus: f64,
	pub stock: f64,
}

/// One facility's cumulative totals, peak rates and current status.
#[derive(Debug, Clone, Default)]
pub struct FacilityStat {
	pub produced: u64,
	pub consumed: u64,
	pub peak_produced: f64,
	pub peak_consumed: f64,
	pub status: Option<Status>,
}

/// A run's cumulative counters at one sampled second.
#[derive(Debug, Clone)]
struct Sample {
	tick: u64,
	produced: BTreeMap<FacilityId, BTreeMap<ItemId, u64>>,
	consumed: BTreeMap<FacilityId, BTreeMap<ItemId, u64>>,
	/// Totals over every facility, by item.
	items: BTreeMap<ItemId, (u64, u64)>,
}

impl Sample {
	fn of(state: &TickState) -> Sample {
		let mut items: BTreeMap<ItemId, (u64, u64)> = BTreeMap::new();
		let mut produced = BTreeMap::new();
		let mut consumed = BTreeMap::new();
		for (&id, facility) in &state.facilities {
			for (item, count) in &facility.produced {
				items.entry(item.clone()).or_default().0 += count;
			}
			for (item, count) in &facility.consumed {
				items.entry(item.clone()).or_default().1 += count;
			}
			produced.insert(id, merged(&facility.produced, &facility.released));
			consumed.insert(id, merged(&facility.consumed, &facility.stored));
		}
		Sample {
			tick: state.tick,
			produced,
			consumed,
			items,
		}
	}
}

/// Adds the storage/depot moves to a facility's process counters, for its in/out table.
fn merged(process: &BTreeMap<ItemId, u64>, storage: &BTreeMap<ItemId, u64>) -> BTreeMap<ItemId, u64> {
	let mut merged = process.clone();
	for (item, count) in storage {
		*merged.entry(item.clone()).or_default() += count;
	}
	merged
}

/// Every sheet's depot stock summed by item, so the table shows the blueprint total.
fn depot_stock(state: &TickState) -> BTreeMap<ItemId, f64> {
	let mut stock: BTreeMap<ItemId, f64> = BTreeMap::new();
	for depot in state.depots.values() {
		for (item, amount) in &depot.stock {
			*stock.entry(item.clone()).or_default() += amount;
		}
	}
	stock
}

/// The whole run since the last Reset, sampled once a game second.
#[derive(Debug, Default)]
pub struct Cache {
	samples: Vec<Sample>,
	facilities: BTreeMap<FacilityId, FacilityStat>,
	items: BTreeMap<ItemId, ItemStat>,
	/// The newest sampled tick, which a lower tick resets.
	last_sample: Option<u64>,
	/// The newest observed tick, so a reset or an unchanged tick is not sampled twice.
	last_seen: Option<u64>,
}

impl Cache {
	/// Samples `state` when a game second passed, or starts over when its tick went backwards.
	/// Returns whether the view changed: a new sample or a reset.
	pub fn observe(&mut self, state: &TickState) -> bool {
		let tick = state.tick;
		if let Some(last) = self.last_sample {
			if tick < last {
				self.clear();
				self.last_seen = Some(tick);
				return true;
			}
			if tick - last < SAMPLE_TICKS {
				self.last_seen = Some(tick);
				self.refresh(state);
				return false;
			}
		} else if self.last_seen == Some(tick) {
			return false;
		}
		self.append(state);
		self.last_seen = Some(tick);
		true
	}

	/// Drops the history and every derived figure, so the next sample starts a new run.
	pub fn clear(&mut self) {
		self.samples.clear();
		self.facilities.clear();
		self.items.clear();
		self.last_sample = None;
		self.last_seen = None;
	}

	fn refresh(&mut self, state: &TickState) {
		for (&id, facility) in &state.facilities {
			self.facilities.entry(id).or_default().status = Some(facility.status.clone());
		}
		for (item, stock) in depot_stock(state) {
			self.items.entry(item).or_default().stock = stock;
		}
	}

	fn append(&mut self, state: &TickState) {
		let sample = Sample::of(state);
		let ticks = self
			.samples
			.last()
			.map_or(0, |previous| sample.tick - previous.tick);
		let per_minute = |delta: u64| {
			if ticks == 0 {
				0.0
			} else {
				delta as f64 * f64::from(TICKS_PER_SECOND) * 60.0 / ticks as f64
			}
		};
		let first = self.samples.is_empty();
		for (&id, facility) in &state.facilities {
			// The facility table shows every move in and out, storage included, so a depot loader
			// reads as taking items in and a stash as holding or releasing them.
			let produced: u64 = sample.produced[&id].values().sum();
			let consumed: u64 = sample.consumed[&id].values().sum();
			let previous = self.samples.last().and_then(|sample| {
				sample
					.produced
					.get(&id)
					.zip(sample.consumed.get(&id))
					.map(|(produced, consumed)| {
						(produced.values().sum::<u64>(), consumed.values().sum::<u64>())
					})
			});
			let (old_produced, old_consumed) = previous.unwrap_or_default();
			let stat = self.facilities.entry(id).or_default();
			stat.status = Some(facility.status.clone());
			stat.produced = produced;
			stat.consumed = consumed;
			if !first && ticks > 0 {
				stat.peak_produced = stat
					.peak_produced
					.max(per_minute(produced.saturating_sub(old_produced)));
				stat.peak_consumed = stat
					.peak_consumed
					.max(per_minute(consumed.saturating_sub(old_consumed)));
			}
		}

		let mut items: BTreeSet<ItemId> = self.items.keys().cloned().collect();
		items.extend(sample.items.keys().cloned());
		items.extend(depot_stock(state).into_keys());
		for item in items {
			let (produced, consumed) = sample.items.get(&item).copied().unwrap_or_default();
			let (old_produced, old_consumed) = self
				.samples
				.last()
				.and_then(|sample| sample.items.get(&item))
				.copied()
				.unwrap_or_default();
			let produced_rate = per_minute(produced.saturating_sub(old_produced));
			let consumed_rate = per_minute(consumed.saturating_sub(old_consumed));
			let stock = depot_stock(state).get(&item).copied().unwrap_or(0.0);
			let stat = self.items.entry(item).or_default();
			stat.produced = produced;
			stat.consumed = consumed;
			stat.produced_rate = produced_rate;
			stat.consumed_rate = consumed_rate;
			stat.surplus = produced_rate - consumed_rate;
			stat.stock = stock;
			if !first && ticks > 0 {
				stat.peak_produced = stat.peak_produced.max(produced_rate);
				stat.peak_consumed = stat.peak_consumed.max(consumed_rate);
			}
			stat.history.push(ItemPoint {
				tick: sample.tick,
				produced: produced_rate,
				consumed: consumed_rate,
				surplus: produced_rate - consumed_rate,
				stock,
			});
		}
		self.samples.push(sample);
		self.last_sample = Some(state.tick);
	}

	/// How many one-second points the run holds.
	pub fn sample_count(&self) -> usize {
		self.samples.len()
	}

	/// The newest sampled tick, or zero before the first sample.
	pub fn latest_tick(&self) -> u64 {
		self.samples.last().map_or(0, |sample| sample.tick)
	}

	pub fn facilities(&self) -> impl Iterator<Item = (&FacilityId, &FacilityStat)> {
		self.facilities.iter()
	}

	pub fn items(&self) -> impl Iterator<Item = (&ItemId, &ItemStat)> {
		self.items.iter()
	}

	pub fn item(&self, item: &ItemId) -> Option<&ItemStat> {
		self.items.get(item)
	}
}

/// The total per minute a cumulative `total` makes over `ticks` of game time.
pub(super) fn average(total: u64, ticks: u64) -> f64 {
	if ticks == 0 {
		0.0
	} else {
		total as f64 * f64::from(TICKS_PER_SECOND) * 60.0 / ticks as f64
	}
}
