use std::collections::VecDeque;

use crate::catalog::ItemId;
use crate::sim::graph::Node;

use super::super::track::Track;
use super::super::{ENVIRONMENT_WINDOW_TICKS, STARVE_AFTER_TICKS, Tally};

/// A dedicated activation input, such as a transmuting unit's catalyst: the facility runs while it
/// has received enough of the accepted item in the last minute.
#[derive(Debug)]
pub(in crate::sim::tick) struct ActivationState {
	port: usize,
	items: Vec<ItemId>,
	min_rate: u8,
	received: VecDeque<u64>,
	last: Option<ItemId>,
	/// The last tick the arrivals met the minimum rate, so a feed at exactly the minimum does not
	/// blink when the oldest arrival leaves the window.
	last_ready: Option<u64>,
}

impl ActivationState {
	pub(super) fn new(spec: crate::catalog::Activation) -> Self {
		Self {
			port: usize::from(spec.port),
			items: spec.items,
			min_rate: spec.min_rate,
			received: VecDeque::new(),
			last: None,
			last_ready: None,
		}
	}

	pub(super) fn item(&self) -> ItemId {
		self.last
			.clone()
			.or_else(|| self.items.first().cloned())
			.unwrap_or_else(|| ItemId(String::new()))
	}

	/// Notes the current tick when the arrivals in the window meet the minimum rate.
	pub(super) fn refresh(&mut self, now: u64) {
		if self.recent(now) {
			self.last_ready = Some(now);
		}
	}

	pub(super) fn ready(&self, now: u64) -> bool {
		self.recent(now)
			|| self
				.last_ready
				.is_some_and(|at| now.saturating_sub(at) < u64::from(STARVE_AFTER_TICKS))
	}

	fn recent(&self, now: u64) -> bool {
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
