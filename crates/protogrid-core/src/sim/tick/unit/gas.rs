use std::collections::VecDeque;

use crate::catalog::{EnvironmentSpec, ItemId};
use crate::sim::graph::Node;

use super::super::track::Track;
use super::super::{ENVIRONMENT_WINDOW_TICKS, Tally};

/// Takes every accepted gas at the head of the inputs and remembers when it arrived; a gas the
/// environment does not accept stays on its run and jams it.
/// A Gas Dispersing Unit's chosen gas, the gas currently dispersed and the arrivals that keep it on.
#[derive(Debug, Default)]
pub(in crate::sim::tick) struct GasState {
	pub(super) received: VecDeque<u64>,
	chosen: Option<ItemId>,
	pub(super) gas: Option<ItemId>,
}

impl GasState {
	pub(super) fn chosen(chosen: Option<ItemId>) -> Self {
		Self {
			chosen,
			..Self::default()
		}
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
}
