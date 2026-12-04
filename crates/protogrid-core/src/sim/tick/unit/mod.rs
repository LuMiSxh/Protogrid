// SPDX-License-Identifier: MPL-2.0
//! What each kind of facility does in one tick.

mod activation;
mod gas;
mod passthrough;

use super::machine::Machine;
use super::pace::Pace;
use super::track::{HandOut, Track, hand_out};
use super::{IDLE_AFTER_TICKS, Tally};
use crate::catalog::{EnvironmentSpec, ItemId, Layer};
use crate::sim::Status;
use crate::sim::graph::Node;
use activation::ActivationState;
use gas::{GasState, consume_gas};
use passthrough::PassthroughState;

pub(super) fn activation_state(spec: crate::catalog::Activation) -> ActivationState {
	ActivationState::new(spec)
}

pub(super) fn passthrough_state(spec: crate::catalog::Passthrough) -> PassthroughState {
	PassthroughState::new(spec)
}

pub(super) fn gas_state(chosen: Option<ItemId>) -> GasState {
	GasState::chosen(chosen)
}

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
				if state.sustained(spec, now) {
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
	pub(super) fn environment(&mut self, now: u64) -> Option<&ItemId> {
		let Kind::Environment { spec, state } = &mut self.kind else {
			return None;
		};
		state.refresh(spec, now);
		state.sustained(spec, now).then_some(state.gas.as_ref()).flatten()
	}

	/// The gas this unit disperses at `now` without advancing the rate window, for drawing a state
	/// the last step already settled.
	pub(super) fn environment_now(&self, now: u64) -> Option<&ItemId> {
		let Kind::Environment { spec, state } = &self.kind else {
			return None;
		};
		state.sustained(spec, now).then_some(state.gas.as_ref()).flatten()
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
					activation.refresh(now);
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
				for &(port, wire) in node.ins() {
					let Some(into) = node.across(port) else {
						continue;
					};
					let Some(item) = tracks[wire].head().cloned() else {
						continue;
					};
					if tracks[into].accepts(&item) {
						tracks[into].push(item);
						tracks[wire].pop_head();
						self.tally.passed += 1;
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
	let mut stalled = false;
	for (item, layer, pace) in lanes {
		pace.tick();
		if !pace.ready() {
			continue;
		}
		if hand_out(tracks, node.outs_on(*layer), next, *layer, item) {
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
	for &(_, wire) in node.ins() {
		if let Some(item) = tracks[wire].pop_head() {
			*tally.consumed.entry(item).or_default() += 1;
		}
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
	let mut moved = 0;
	for step in 0..ins.len() {
		let slot = (*next_in + step) % ins.len();
		let wire = ins[slot].1;
		let Some(item) = tracks[wire].head().cloned() else {
			continue;
		};
		let allowed = only.is_none_or(|only| *only == item) && gate.as_deref().is_none_or(Pace::ready);
		let layer = tracks[wire].layer();
		if allowed && hand_out(tracks, node.outs_on(layer), next_out, layer, &item) {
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
