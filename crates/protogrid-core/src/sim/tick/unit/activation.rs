use std::collections::VecDeque;

use crate::catalog::ItemId;
use crate::sim::graph::Node;

use super::super::track::Track;
use super::super::{ENVIRONMENT_WINDOW_TICKS, Tally};

/// A dedicated activation input, such as a transmuting unit's catalyst: the facility runs while it
/// has received enough of the accepted item in the last minute.
#[derive(Debug)]
pub(in crate::sim::tick) struct ActivationState {
	port: usize,
	items: Vec<ItemId>,
	min_rate: u8,
	received: VecDeque<u64>,
	last: Option<ItemId>,
}

impl ActivationState {
	pub(super) fn new(spec: crate::catalog::Activation) -> Self {
		Self {
			port: usize::from(spec.port),
			items: spec.items,
			min_rate: spec.min_rate,
			received: VecDeque::new(),
			last: None,
		}
	}

	pub(super) fn item(&self) -> ItemId {
		self.last
			.clone()
			.or_else(|| self.items.first().cloned())
			.unwrap_or_else(|| ItemId(String::new()))
	}

	pub(super) fn ready(&self, now: u64) -> bool {
		let recent = self
			.received
			.iter()
			.filter(|at| now.saturating_sub(**at) < ENVIRONMENT_WINDOW_TICKS);
		recent.count() >= usize::from(self.min_rate)
	}

	/// Takes accepted catalyst at the activation port; a wrong item stays and jams that run.
	pub(super) fn consume(&mut self, node: &Node, tracks: &mut [Track], now: u64, tally: &mut Tally) {
		self.received
			.retain(|at| now.saturating_sub(*at) < ENVIRONMENT_WINDOW_TICKS);
		let Some(&(_, wire)) = node.ins().iter().find(|(port, _)| *port == self.port) else {
			return;
		};
		let Some(item) = tracks[wire].head().cloned() else {
			return;
		};
		if !self.items.contains(&item) {
			return;
		}
		tracks[wire].pop_head();
		self.received.push_back(now);
		self.last = Some(item.clone());
		*tally.consumed.entry(item).or_default() += 1;
	}
}
