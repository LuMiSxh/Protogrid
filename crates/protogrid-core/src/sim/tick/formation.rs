// SPDX-License-Identifier: MPL-2.0
//! The array areas as the simulation runs them.
//!
//! An area pulses on a wall-clock lattice, one pulse every `pulse_seconds` of ticks: whatever is
//! inside at a pulse converts at the kind's expected share, whole items nearest the far end
//! first. The share's fraction is kept as credit and spent one item at a time, so the long-run
//! rate is exact, as the chance byproduct's is. A stopped forge keeps its slot out of the stack:
//! the area levels down to what the running forges project.

use std::collections::BTreeMap;

use crate::catalog::{FormationKind, ItemId};
use crate::formation::stack;
use crate::geometry::Tile;

use super::track::Track;

/// The belt stretch of one run that lies inside an area, in sub-tile units.
#[derive(Debug)]
pub(super) struct Stretch {
	pub track: usize,
	pub from: i32,
	pub to: i32,
}

/// What one pulse of a kind does, taken from the catalog when the simulation assembles.
#[derive(Debug, Clone)]
pub(super) struct KindPulse {
	pub converts: BTreeMap<ItemId, ItemId>,
	/// The share of items still unconverted after a pulse at each level above zero.
	pub survives: Vec<f64>,
}

/// One projected array area.
#[derive(Debug)]
pub(super) struct FormationSim {
	/// The area's top-left tile, how a pulse names itself to the state.
	pub area: Tile,
	pub stretches: Vec<Stretch>,
	/// The `(unit, kind)` of each slot that projects the area, in sheet order.
	pub slots: Vec<(usize, FormationKind)>,
	pub kinds: BTreeMap<FormationKind, KindPulse>,
	/// Seconds one pulse lasts, in ticks.
	pub period: u64,
	/// Conversions owed, filled a share per inside item each pulse and spent one item at a time.
	credit: f64,
	/// The tick the last pulse came at; the lattice moves on even while the area is stopped.
	last_pulse: u64,
}

impl FormationSim {
	/// An area whose pulse lattice is anchored at `now`.
	pub(super) fn new(
		area: Tile,
		stretches: Vec<Stretch>,
		slots: Vec<(usize, FormationKind)>,
		kinds: BTreeMap<FormationKind, KindPulse>,
		period: u64,
		now: u64,
	) -> Self {
		Self {
			area,
			stretches,
			slots,
			kinds,
			period,
			credit: 0.0,
			last_pulse: now,
		}
	}

	/// Anchors the pulse lattice at `now`, so a rebuilt simulation keeps a steady cadence.
	pub(super) fn anchor(&mut self, now: u64) {
		self.last_pulse = now;
	}

	/// Pulses once when `now` reaches the next lattice point and a slot's forge runs: the running
	/// slots stack to the area's kind and level, every convertible inside adds its share to the
	/// credit, and the whole part converts. Returns the running forge that carries the tally and
	/// the `(from, to)` item swaps.
	pub(super) fn pulse(
		&mut self,
		readiness: &[bool],
		tracks: &mut [Track],
		now: u64,
	) -> Option<(usize, Vec<(ItemId, ItemId)>)> {
		if now.saturating_sub(self.last_pulse) < self.period {
			return None;
		}
		self.last_pulse = now;
		let running = |slot: &(usize, FormationKind)| readiness.get(slot.0).copied().unwrap_or(false);
		let active: Vec<FormationKind> = self
			.slots
			.iter()
			.filter(|slot| running(slot))
			.map(|slot| slot.1)
			.collect();
		let caps: BTreeMap<FormationKind, usize> = self
			.kinds
			.iter()
			.map(|(kind, rule)| (*kind, rule.survives.len()))
			.collect();
		let (kind, level) = stack(&active, &caps)?;
		let rule = self.kinds.get(&kind)?;
		let share = 1.0 - rule.survives[usize::from(level) - 1];
		let inside: usize = self
			.stretches
			.iter()
			.map(|stretch| tracks[stretch.track].count_convertible(stretch.from, stretch.to, &rule.converts))
			.sum();
		self.credit += share * f64::from(inside as u32);
		let mut budget = self.credit.floor() as u32;
		self.credit -= f64::from(budget);
		let mut swaps = Vec::new();
		for stretch in &self.stretches {
			if budget == 0 {
				break;
			}
			let done = tracks[stretch.track].convert_inside(stretch.from, stretch.to, &rule.converts, budget);
			budget -= u32::try_from(done.len()).unwrap_or(u32::MAX);
			swaps.extend(done);
		}
		let forge = self.slots.iter().find(|slot| running(slot))?.0;
		Some((forge, swaps))
	}
}
