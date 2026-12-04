use std::collections::VecDeque;

use crate::catalog::{EnvironmentSpec, ItemId};
use crate::sim::graph::Node;

use super::super::track::Track;
use super::super::{ENVIRONMENT_WINDOW_TICKS, STARVE_AFTER_TICKS, Tally};

/// Takes every accepted gas at the head of the inputs and remembers when it arrived; a gas the
/// environment does not accept stays on its run and jams it.
/// A Gas Dispersing Unit's chosen gas, the gas currently dispersed and the arrivals that keep it on.
#[derive(Debug, Default)]
pub(in crate::sim::tick) struct GasState {
	pub(super) received: VecDeque<u64>,
	chosen: Option<ItemId>,
	pub(super) gas: Option<ItemId>,
	/// The last tick the arrivals met the minimum rate, so a feed at exactly the minimum does not
	/// blink when the oldest arrival leaves the window.
	last_ready: Option<u64>,
}

impl GasState {
	pub(super) fn chosen(chosen: Option<ItemId>) -> Self {
		Self {
			chosen,
			..Self::default()
		}
	}

	/// Notes the current tick when the arrivals in the window meet the minimum rate.
	pub(super) fn refresh(&mut self, spec: &EnvironmentSpec, now: u64) {
		if self.recent(spec, now) {
			self.last_ready = Some(now);
		}
	}

	/// Whether the gas still sustains the environment: the minimum rate in the last minute, or
	/// [`STARVE_AFTER_TICKS`] of grace after it last did.
	pub(super) fn sustained(&self, spec: &EnvironmentSpec, now: u64) -> bool {
		self.recent(spec, now)
			|| self
				.last_ready
				.is_some_and(|at| now.saturating_sub(at) < u64::from(STARVE_AFTER_TICKS))
	}

	fn recent(&self, spec: &EnvironmentSpec, now: u64) -> bool {
		let recent = self
			.received
			.iter()
			.filter(|at| now.saturating_sub(**at) < ENVIRONMENT_WINDOW_TICKS);
		recent.count() >= usize::from(spec.min_rate)
	}
}

pub(super) fn consume_gas(
	node: &Node,
	tracks: &mut [Track],
	spec: &EnvironmentSpec,
	state: &mut GasState,
	now: u64,
	tally: &mut Tally,
) {
	state
		.received
		.retain(|at| now.saturating_sub(*at) < ENVIRONMENT_WINDOW_TICKS);
	for &(_, wire) in node.ins() {
		let Some(item) = tracks[wire].head().cloned() else {
			continue;
		};
		if !spec.accepts(&item) || state.chosen.as_ref().is_some_and(|chosen| *chosen != item) {
			continue;
		}
		tracks[wire].pop_head();
		state.received.push_back(now);
		state.gas = Some(item.clone());
		*tally.consumed.entry(item).or_default() += 1;
	}
	state.refresh(spec, now);
}
