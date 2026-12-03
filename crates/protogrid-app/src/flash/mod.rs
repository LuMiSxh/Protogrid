// SPDX-License-Identifier: MPL-2.0
//! The brief accent flash on what an agent just edited: aefo's hard two-step pulse, lit then dark,
//! twice. It is plain state driven by the app clock, so nothing here reads a wall clock.

use protogrid_core::{ConduitId, FacilityId, Outcome};

/// Seconds each lit or dark step lasts.
pub const STEP: f64 = 0.15;
/// Lit, dark, lit, dark.
const STEPS: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pulse {
	Lit,
	Dark,
}

/// The pulse `elapsed` seconds after the flash began; `None` once it is over.
pub fn pulse_at(elapsed: f64) -> Option<Pulse> {
	let step = (elapsed / STEP).floor();
	if !(0.0..STEPS).contains(&step) {
		return None;
	}
	Some(if step % 2.0 == 0.0 {
		Pulse::Lit
	} else {
		Pulse::Dark
	})
}

/// The facilities and conduits flashing, from the first frame after they were announced.
#[derive(Default)]
pub struct Flash {
	facilities: Vec<FacilityId>,
	conduits: Vec<ConduitId>,
	started: Option<f64>,
	now: f64,
}

impl Flash {
	/// Adds what `placed` touched and restarts the pulse.
	pub fn absorb(&mut self, placed: &[Outcome]) {
		for outcome in placed {
			self.facilities.extend(&outcome.facilities);
			self.conduits.extend(&outcome.conduits);
		}
		if self.active() {
			self.started = None;
		}
	}

	/// Whether anything is flashing, so the shell must keep calling [`Flash::advance`].
	pub fn active(&self) -> bool {
		!self.facilities.is_empty() || !self.conduits.is_empty()
	}

	/// Moves to the app clock `seconds`; the first call after an edit starts the pulse, and the
	/// flash clears itself once the pulse is over.
	pub fn advance(&mut self, seconds: f64) {
		let started = *self.started.get_or_insert(seconds);
		self.now = seconds;
		if pulse_at(seconds - started).is_none() {
			*self = Flash::default();
		}
	}

	/// The current step; `None` while nothing flashes.
	pub fn pulse(&self) -> Option<Pulse> {
		pulse_at(self.now - self.started?)
	}

	pub fn facilities(&self) -> &[FacilityId] {
		&self.facilities
	}

	pub fn conduits(&self) -> &[ConduitId] {
		&self.conduits
	}
}

#[cfg(test)]
mod tests;
