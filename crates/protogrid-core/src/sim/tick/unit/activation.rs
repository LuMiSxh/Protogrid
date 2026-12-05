use std::collections::VecDeque;

use crate::catalog::ItemId;
use crate::sim::graph::Node;

use super::super::track::Track;
use super::super::{ENVIRONMENT_WINDOW_TICKS, Tally};
use super::Pace;
use super::window::{recent, sustained};

/// A dedicated activation input, such as a transmuting unit's catalyst: the facility runs while it
/// has received enough of the accepted item in the last minute.
#[derive(Debug)]
pub(in crate::sim::tick) struct ActivationState {
	port: usize,
	items: Vec<ItemId>,
	min_rate: u8,
	/// The catalyst it takes a minute, so a feed faster than the minimum backs up instead of being
	/// consumed.
	pace: Pace,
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
			pace: Pace::new(f64::from(spec.min_rate)),
			received: VecDeque::new(),
			last: None,
			last_ready: None,
		}
	}

	/// Takes over the running feed from `old`, so an edit that rebuilds the simulation does not hand the
	/// forge a fresh full credit and burn an extra item.
	pub(super) fn inherit(&mut self, old: &Self) {
		self.pace.inherit(&old.pace);
		self.received = old.received.clone();
		self.last = old.last.clone();
		self.last_ready = old.last_ready;
	}

	pub(super) fn item(&self) -> ItemId {
		self.last
			.clone()
			.or_else(|| self.items.first().cloned())
			.unwrap_or_else(|| ItemId(String::new()))
	}

	/// Notes the current tick when the arrivals in the window meet the minimum rate.
	pub(super) fn refresh(&mut self, now: u64) {
		if recent(&self.received, self.min_rate, now) {
			self.last_ready = Some(now);
		}
	}

	pub(super) fn ready(&self, now: u64) -> bool {
		sustained(&self.received, self.min_rate, self.last_ready, now)
	}

	/// Takes the catalyst it is due at the activation port; a wrong item stays and jams that run, and
	/// a feed faster than the minimum backs up.
	pub(super) fn consume(&mut self, node: &Node, tracks: &mut [Track], now: u64, tally: &mut Tally) {
		self.pace.tick();
		self.received
			.retain(|at| now.saturating_sub(*at) < ENVIRONMENT_WINDOW_TICKS);
		let Some(&(_, wire)) = node.ins().iter().find(|(port, _)| *port == self.port) else {
			return;
		};
		if !self.pace.ready() {
			return;
		}
		let Some(item) = tracks[wire].head().cloned() else {
			return;
		};
		if !self.items.contains(&item) {
			return;
		}
		tracks[wire].pop_head();
		self.pace.spend();
		self.received.push_back(now);
		self.last = Some(item.clone());
		*tally.consumed.entry(item).or_default() += 1;
	}
}
