// SPDX-License-Identifier: MPL-2.0
//! What each kind of facility does in one tick.

use std::collections::VecDeque;

use super::machine::Machine;
use super::pace::Pace;
use super::track::{HandOut, Track, hand_out};
use super::{ENVIRONMENT_WINDOW_TICKS, IDLE_AFTER_TICKS, Tally};
use crate::catalog::{EnvironmentSpec, ItemId, Layer};
use crate::sim::Status;
use crate::sim::graph::Node;

#[derive(Debug)]
pub(super) enum Kind {
	/// Does nothing: unpowered, no recipe or an underground end.
	Inert(Status),
	/// Emits each item at its rate; `stalled` when one could not get onto a run.
	Source {
		lanes: Vec<(ItemId, Layer, Pace)>,
		stalled: bool,
	},
	Sink,
	/// A Gas Dispersing Unit: takes an accepted gas and projects its environment while it receives
	/// at least the minimum rate.
	Environment {
		spec: EnvironmentSpec,
		state: GasState,
	},
	/// One machine per hosted recipe, sharing the facility's ports; `passthrough` forwards an input
	/// that no machine takes.
	Machine {
		machines: Vec<Machine>,
		passthrough: Option<PassthroughState>,
		activation: Option<ActivationState>,
	},
	Bridge,
	/// Splitters, convergers and control ports: they hold nothing and hand each item on at once. A
	/// control port refuses all but its `only` item at the head of its input, which is how a run
	/// before it jams, and lets `gate` items a minute through.
	Pass {
		only: Option<ItemId>,
		gate: Option<Pace>,
	},
}

#[derive(Debug)]
pub(super) struct Unit {
	pub kind: Kind,
	pub tally: Tally,
	/// Where the next hand-out to an output starts, per layer.
	next_out: HandOut,
	/// The input served last, so convergers alternate.
	next_in: usize,
	active: Option<u64>,
}

impl Kind {
	/// Carries what still applies from `old` onto this kind: a machine keeps the buffers and craft its
	/// new recipe supports, a source keeps each item's credit from its old rate, and a control port
	/// keeps its gate's credit when its limit changed.
	pub(super) fn inherit(&mut self, old: &Kind) {
		match (self, old) {
			(
				Kind::Machine { machines, .. },
				Kind::Machine {
					machines: old_machines,
					..
				},
			) => {
				for (index, machine) in machines.iter_mut().enumerate() {
					let old = old_machines
						.iter()
						.find(|old| old.recipe_id() == machine.recipe_id())
						.or_else(|| old_machines.get(index));
					if let Some(old) = old {
						machine.inherit(old);
					}
				}
			}
			(Kind::Source { lanes, .. }, Kind::Source { lanes: old_lanes, .. }) => {
				for (item, _, pace) in lanes.iter_mut() {
					if let Some((_, _, old_pace)) = old_lanes.iter().find(|(old, _, _)| old == item) {
						pace.inherit(old_pace);
					}
				}
			}
			(Kind::Pass { gate: Some(gate), .. }, Kind::Pass { gate: Some(old), .. }) => gate.inherit(old),
			_ => {}
		}
	}
}

impl Unit {
	pub(super) fn new(kind: Kind) -> Self {
		Self {
			kind,
			tally: Tally::default(),
			next_out: HandOut::default(),
			next_in: 0,
			active: None,
		}
	}

	/// Takes over `old`'s cumulative tally, hand-out pointers and last-active tick; the kind itself keeps
	/// what still applies to the new blueprint.
	pub(super) fn inherit(&mut self, old: &Unit) {
		self.tally = old.tally.clone();
		self.next_out = old.next_out;
		self.next_in = old.next_in;
		self.active = old.active;
		self.kind.inherit(&old.kind);
	}

	/// The machines of this unit, one per hosted recipe.
	pub(super) fn machines(&self) -> &[Machine] {
		match &self.kind {
			Kind::Machine { machines, .. } => machines,
			_ => &[],
		}
	}

	/// Puts `count` of `item` into every machine whose recipe takes it, for a primed start.
	pub(super) fn prime(&mut self, item: &ItemId, count: u32) {
		if let Kind::Machine { machines, .. } = &mut self.kind {
			for machine in machines {
				machine.prime(item, count);
			}
		}
	}

	pub(super) fn status(&self, now: u64) -> Status {
		let recently = self.active.is_some_and(|at| now - at < IDLE_AFTER_TICKS);
		let passing = if recently { Status::Running } else { Status::Idle };
		match &self.kind {
			Kind::Inert(status) => status.clone(),
			Kind::Source { lanes, .. } if lanes.is_empty() => Status::Idle,
			Kind::Source { stalled: true, .. } => Status::Clogged,
			Kind::Source { .. } => Status::Running,
			Kind::Environment { spec, state } => {
				if state.received.len() >= usize::from(spec.min_rate) {
					Status::Running
				} else {
					Status::Idle
				}
			}
			Kind::Machine {
				machines, activation, ..
			} => activation
				.as_ref()
				.filter(|activation| !activation.ready(now))
				.map_or_else(
					|| aggregate(machines),
					|activation| Status::Activation {
						item: activation.item(),
					},
				),
			Kind::Sink | Kind::Bridge | Kind::Pass { .. } => passing,
		}
	}

	/// The gas this unit actively disperses, if it is an environment provider that has received enough.
	pub(super) fn environment(&self, now: u64) -> Option<&ItemId> {
		let Kind::Environment { spec, state } = &self.kind else {
			return None;
		};
		let recent = state
			.received
			.iter()
			.filter(|at| now.saturating_sub(**at) < ENVIRONMENT_WINDOW_TICKS);
		(recent.count() >= usize::from(spec.min_rate))
			.then_some(state.gas.as_ref())
			.flatten()
	}

	pub(super) fn step(&mut self, node: &Node, tracks: &mut [Track], now: u64, environment_ready: &[bool]) {
		let before = self.tally.moved();
		match &mut self.kind {
			Kind::Inert(_) => {}
			Kind::Source { lanes, stalled } => {
				*stalled = emit(lanes, node, tracks, &mut self.next_out, &mut self.tally);
			}
			Kind::Sink => consume(node, tracks, &mut self.tally),
			Kind::Environment { spec, state } => {
				consume_gas(node, tracks, spec, state, now, &mut self.tally);
			}
			Kind::Machine {
				machines,
				passthrough,
				activation,
			} => {
				if let Some(activation) = activation {
					activation.consume(node, tracks, now, &mut self.tally);
				}
				let activated = activation.as_ref().is_none_or(|activation| activation.ready(now));
				for (index, machine) in machines.iter_mut().enumerate() {
					let ready = environment_ready.get(index).copied().unwrap_or(true);
					machine.step(
						node,
						tracks,
						&mut self.next_out,
						&mut self.tally,
						ready && activated,
					);
				}
				if let Some(passthrough) = passthrough {
					passthrough.take(node, tracks, machines);
					passthrough.give(node, tracks, &mut self.next_out, &mut self.tally);
				}
			}
			Kind::Bridge => {
				for (port, wire) in node.ins() {
					let across: Vec<usize> = node.across(port).into_iter().collect();
					if let Some(item) = tracks[wire].head().cloned() {
						let layer = tracks[wire].layer();
						if hand_out(tracks, &across, &mut self.next_out, layer, &item) {
							tracks[wire].pop_head();
							self.tally.passed += 1;
						}
					}
				}
			}
			Kind::Pass { only, gate } => {
				if let Some(gate) = gate {
					gate.tick();
				}
				let passed = pass_on(
					node,
					tracks,
					only.as_ref(),
					gate.as_mut(),
					&mut self.next_in,
					&mut self.next_out,
				);
				self.tally.passed += passed;
			}
		}
		if self.tally.moved() != before {
			self.active = Some(now);
		}
	}
}

/// Gives every lane its due item; true when a lane was due and found no run to take it.
fn emit(
	lanes: &mut [(ItemId, Layer, Pace)],
	node: &Node,
	tracks: &mut [Track],
	next: &mut HandOut,
	tally: &mut Tally,
) -> bool {
	let outs: Vec<usize> = node.outs().iter().map(|&(_, wire)| wire).collect();
	let mut stalled = false;
	for (item, layer, pace) in lanes {
		pace.tick();
		if !pace.ready() {
			continue;
		}
		if hand_out(tracks, &outs, next, *layer, item) {
			pace.spend();
			*tally.produced.entry(item.clone()).or_default() += 1;
		} else {
			stalled = true;
		}
	}
	stalled
}

/// The worst status of the recipes a facility hosts: a clog, then a missing feed, then a missing
/// environment, then an overfed machine.
fn aggregate(machines: &[Machine]) -> Status {
	let statuses: Vec<Status> = machines.iter().map(Machine::status).collect();
	if statuses.iter().any(|status| matches!(status, Status::Clogged)) {
		return Status::Clogged;
	}
	let mut missing: Vec<ItemId> = Vec::new();
	for status in &statuses {
		if let Status::Starved { missing: short } = status {
			for item in short {
				if !missing.contains(item) {
					missing.push(item.clone());
				}
			}
		}
	}
	if !missing.is_empty() {
		return Status::Starved { missing };
	}
	if let Some(Status::Environment { gas }) = statuses
		.iter()
		.find(|status| matches!(status, Status::Environment { .. }))
	{
		return Status::Environment { gas: gas.clone() };
	}
	if statuses.iter().any(|status| matches!(status, Status::Overfed)) {
		return Status::Overfed;
	}
	Status::Running
}

fn consume(node: &Node, tracks: &mut [Track], tally: &mut Tally) {
	for (_, wire) in node.ins() {
		if let Some(item) = tracks[wire].pop_head() {
			*tally.consumed.entry(item).or_default() += 1;
		}
	}
}

/// A dedicated activation input, such as a transmuting unit's catalyst: the facility runs while it
/// has received enough of the accepted item in the last minute.
#[derive(Debug)]
pub(super) struct ActivationState {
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

	fn item(&self) -> ItemId {
		self.last
			.clone()
			.or_else(|| self.items.first().cloned())
			.unwrap_or_else(|| ItemId(String::new()))
	}

	fn ready(&self, now: u64) -> bool {
		let recent = self
			.received
			.iter()
			.filter(|at| now.saturating_sub(**at) < ENVIRONMENT_WINDOW_TICKS);
		recent.count() >= usize::from(self.min_rate)
	}

	/// Takes accepted catalyst at the activation port; a wrong item stays and jams that run.
	fn consume(&mut self, node: &Node, tracks: &mut [Track], now: u64, tally: &mut Tally) {
		self.received
			.retain(|at| now.saturating_sub(*at) < ENVIRONMENT_WINDOW_TICKS);
		let Some((_, wire)) = node.ins().into_iter().find(|(port, _)| *port == self.port) else {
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

/// The materials a crucible forwards without reacting: one solid and up to two fluids.
#[derive(Debug)]
pub(super) struct PassthroughState {
	solid: u8,
	fluid: u8,
	materials: Vec<(ItemId, Layer)>,
	pending: Vec<(ItemId, Layer)>,
}

impl PassthroughState {
	pub(super) fn new(spec: crate::catalog::Passthrough) -> Self {
		Self {
			solid: spec.solid,
			fluid: spec.fluid,
			materials: Vec::new(),
			pending: Vec::new(),
		}
	}

	/// Takes the head of each input that no machine wants, up to the material limits.
	fn take(&mut self, node: &Node, tracks: &mut [Track], machines: &[Machine]) {
		for (_, wire) in node.ins() {
			let Some(item) = tracks[wire].head().cloned() else {
				continue;
			};
			if machines.iter().any(|machine| machine.wants(&item)) {
				continue;
			}
			let layer = tracks[wire].layer();
			let limit = if layer == Layer::Belt {
				self.solid
			} else {
				self.fluid
			};
			let known = self.materials.iter().any(|(held, _)| *held == item);
			let distinct = self.materials.iter().filter(|(_, on)| *on == layer).count();
			if !known && distinct >= usize::from(limit) {
				continue;
			}
			tracks[wire].pop_head();
			if !known {
				self.materials.push((item.clone(), layer));
			}
			self.pending.push((item, layer));
		}
	}

	/// Hands the pending materials on to an output of their layer.
	fn give(&mut self, node: &Node, tracks: &mut [Track], next: &mut HandOut, tally: &mut Tally) {
		let outs: Vec<usize> = node.outs().iter().map(|&(_, wire)| wire).collect();
		let mut index = 0;
		while let Some((item, layer)) = self.pending.get(index).cloned() {
			if hand_out(tracks, &outs, next, layer, &item) {
				self.pending.remove(index);
				tally.passed += 1;
			} else {
				index += 1;
			}
		}
	}
}

/// Takes every accepted gas at the head of the inputs and remembers when it arrived; a gas the
/// environment does not accept stays on its run and jams it.
/// A Gas Dispersing Unit's chosen gas, the gas currently dispersed and the arrivals that keep it on.
#[derive(Debug, Default)]
pub(super) struct GasState {
	received: VecDeque<u64>,
	chosen: Option<ItemId>,
	gas: Option<ItemId>,
}

impl GasState {
	pub(super) fn chosen(chosen: Option<ItemId>) -> Self {
		Self {
			chosen,
			..Self::default()
		}
	}
}

fn consume_gas(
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
	for (_, wire) in node.ins() {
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

/// Hands the head of each input on, starting after the input served last; returns how many moved.
fn pass_on(
	node: &Node,
	tracks: &mut [Track],
	only: Option<&ItemId>,
	mut gate: Option<&mut Pace>,
	next_in: &mut usize,
	next_out: &mut HandOut,
) -> u64 {
	let ins = node.ins();
	let outs: Vec<usize> = node.outs().iter().map(|&(_, wire)| wire).collect();
	let mut moved = 0;
	for step in 0..ins.len() {
		let slot = (*next_in + step) % ins.len();
		let wire = ins[slot].1;
		let Some(item) = tracks[wire].head().cloned() else {
			continue;
		};
		let allowed = only.is_none_or(|only| *only == item) && gate.as_deref().is_none_or(Pace::ready);
		let layer = tracks[wire].layer();
		if allowed && hand_out(tracks, &outs, next_out, layer, &item) {
			tracks[wire].pop_head();
			if let Some(gate) = gate.as_deref_mut() {
				gate.spend();
			}
			*next_in = slot + 1;
			moved += 1;
		}
	}
	moved
}
