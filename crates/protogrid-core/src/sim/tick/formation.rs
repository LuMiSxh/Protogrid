// SPDX-License-Identifier: MPL-2.0
//! The array areas as the simulation runs them.
//!
//! An area pulses on a wall-clock lattice, one pulse every `pulse_seconds` of ticks, and every
//! convertible inside rolls the kind's conversion share for itself, as the game rolls each item
//! independently: which items convert varies pulse to pulse while the long-run rate stays the
//! share of the traffic. The rolls come from a fixed seed mixed with the area's place, so a run
//! is lively yet plays the same every time. A stopped forge keeps its slot out of the stack: the
//! area levels down to what the running forges project.

use std::collections::BTreeMap;

use crate::catalog::{FormationKind, ItemId};
use crate::formation::stack;
use crate::geometry::Tile;

use super::track::Track;

/// A tiny seeded mixer: a SplitMix64 stream, so the rolls are even but a run is reproducible.
#[derive(Debug, Clone)]
pub(super) struct Roll(u64);

impl Roll {
	/// Seeded from `area`, so two areas roll independently of each other.
	pub(super) fn seeded(area: Tile) -> Self {
		Self((u64::from(area.x as u32) << 32 | u64::from(area.y as u32)) ^ 0x9E37_79B9_7F4A_7C15)
	}

	/// The next roll, in `0..1`.
	fn next(&mut self) -> f64 {
		self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
		let mut z = self.0;
		z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
		z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
		(((z ^ (z >> 31)) >> 11) as f64) / ((1u64 << 53) as f64 - 1.0)
	}

	/// Whether this roll clears `share`, the chance an item converts at one pulse.
	pub(super) fn converts(&mut self, share: f64) -> bool {
		self.next() < share
	}
}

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
	/// The area's roll stream, seeded by its place so two areas roll independently.
	roll: Roll,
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
			roll: Roll::seeded(area),
			last_pulse: now,
		}
	}

	/// Anchors the pulse lattice at `now`, so a rebuilt simulation keeps a steady cadence.
	pub(super) fn anchor(&mut self, now: u64) {
		self.last_pulse = now;
	}

	/// Pulses once when `now` reaches the next lattice point and a slot's forge runs: the running
	/// slots stack to the area's kind and level, and every convertible inside rolls the kind's
	/// share for itself. Returns the running forge that carries the tally and the `(from, to)`
	/// item swaps.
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
		let mut swaps = Vec::new();
		for stretch in &self.stretches {
			swaps.extend(tracks[stretch.track].roll_inside(
				stretch.from,
				stretch.to,
				&rule.converts,
				share,
				&mut self.roll,
			));
		}
		let forge = self.slots.iter().find(|slot| running(slot))?.0;
		Some((forge, swaps))
	}
}
