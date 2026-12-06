// SPDX-License-Identifier: MPL-2.0
//! A rate in items per minute as a credit that fills every tick and is spent one item at a time.

use super::TICKS_PER_SECOND;

/// Items per minute that `count` items make over `ticks` of game time; zero when no time has passed.
pub fn per_minute(count: u64, ticks: u64) -> f64 {
	if ticks == 0 {
		0.0
	} else {
		count as f64 * f64::from(TICKS_PER_SECOND) * 60.0 / ticks as f64
	}
}

/// Items per tick of a rate in items per minute.
pub(super) fn per_tick(per_minute: f64) -> f64 {
	per_minute / (60.0 * f64::from(TICKS_PER_SECOND))
}

/// A credit never holds more than one item, so a unit that was held up does not catch up in a burst.
#[derive(Debug, Clone)]
pub(super) struct Pace {
	credit: f64,
	per_tick: f64,
}

impl Pace {
	/// Starts full, so the first item goes at once.
	pub(super) fn new(per_minute: f64) -> Self {
		Self {
			credit: 1.0,
			per_tick: per_tick(per_minute),
		}
	}

	pub(super) fn tick(&mut self) {
		self.credit = (self.credit + self.per_tick).min(1.0);
	}

	pub(super) fn ready(&self) -> bool {
		self.credit > 1.0 - 1e-9
	}

	pub(super) fn spend(&mut self) {
		self.credit -= 1.0;
	}

	/// Takes over the credit `old` had, so a changed rate carries on from where the old one was.
	pub(super) fn inherit(&mut self, old: &Pace) {
		self.credit = old.credit;
	}
}
