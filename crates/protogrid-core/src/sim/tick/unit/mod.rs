// SPDX-License-Identifier: MPL-2.0
//! What each kind of facility does in one tick.

mod activation;
mod gas;
mod passthrough;
#[cfg(test)]
mod tests;
mod window;

use std::collections::BTreeMap;

use serde::Serialize;

use super::machine::Machine;
use super::pace::Pace;
use super::track::{HandOut, Track, hand_out};
use super::{DepotPool, IDLE_AFTER_TICKS, RebuildingPool, STACK_SIZE, TICKS_PER_SECOND, Tally};
use crate::catalog::{EnvironmentSpec, ItemId, Layer};
use crate::model::{SheetId, StorageMode};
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

/// Slots in a Protocol Stash, and how many ticks a remote stash waits between flushes. The six
/// 50-item stacks (300 items) come from the game wiki and community reports; AKEData gives no slot
/// count or capacity.
pub const STORAGE_SLOTS: usize = 6;
pub(super) const STORAGE_FLUSH_TICKS: u64 = 15 * TICKS_PER_SECOND as u64;

/// One item stack held by a Protocol Stash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Slot {
	pub item: ItemId,
	pub count: u32,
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
	/// A depot part: it deposits into its sheet's pool and/or withdraws through named output ports.
	Depot {
		sheet: SheetId,
		deposit: bool,
		withdraw: Vec<(usize, ItemId, Layer, Pace)>,
		enabled: bool,
		stalled: bool,
		/// The withdraw items whose stock ran out on the last tick.
		empty: Vec<ItemId>,
	},
	/// A Protocol Stash: six stacks. An input goes straight to a free output first, the overflow is
	/// stored, and in remote mode the slots flush to its sheet's pool every fifteen seconds.
	Storage {
		sheet: SheetId,
		slots: [Option<Slot>; STORAGE_SLOTS],
		mode: StorageMode,
		enabled: bool,
		/// An input had an item no slot could take on the last tick.
		clogged: bool,
	},
	/// A Rebuilding Supply Port: deposits the rebuild materials its sheet's shared depot accepts.
	Rebuilding {
		sheet: SheetId,
		/// An input had an item the depot does not take, or had no room for, on the last tick.
		clogged: bool,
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
	/// The last tick this unit moved anything, or 0 before its first move.
	active: u64,
}

impl Kind {
	/// Whether the unit does nothing at all, so the tick loop can skip its step call.
	pub(super) fn is_inert(&self) -> bool {
		matches!(self, Self::Inert(_))
	}

	/// Carries what still applies from `old` onto this kind: a machine keeps the buffers and craft its
	/// new recipe supports, a source keeps each item's credit from its old rate, and a control port
	/// keeps its gate's credit when its limit changed.
	pub(super) fn inherit(&mut self, old: &Kind) {
		match (self, old) {
			(
				Kind::Machine {
					machines, activation, ..
				},
				Kind::Machine {
					machines: old_machines,
					activation: old_activation,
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
				if let (Some(activation), Some(old)) = (activation, old_activation) {
					activation.inherit(old);
				}
			}
			(Kind::Source { lanes, .. }, Kind::Source { lanes: old_lanes, .. }) => {
				for (item, _, pace) in lanes.iter_mut() {
					if let Some((_, _, old_pace)) = old_lanes.iter().find(|(old, _, _)| old == item) {
						pace.inherit(old_pace);
					}
				}
			}
			(Kind::Environment { state, .. }, Kind::Environment { state: old, .. }) => state.inherit(old),
			(Kind::Pass { gate: Some(gate), .. }, Kind::Pass { gate: Some(old), .. }) => gate.inherit(old),
			(
				Kind::Depot { withdraw, .. },
				Kind::Depot {
					withdraw: old_withdraw,
					..
				},
			) => {
				for (port, item, _, pace) in withdraw.iter_mut() {
					if let Some((_, _, _, old)) = old_withdraw
						.iter()
						.find(|(old_port, old_item, _, _)| old_port == port && old_item == item)
					{
						pace.inherit(old);
					}
				}
			}
			(Kind::Storage { slots, .. }, Kind::Storage { slots: old, .. }) => *slots = old.clone(),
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
			active: 0,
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
		let recently = self.active != 0 && now - self.active < IDLE_AFTER_TICKS;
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
			Kind::Depot { stalled, empty, .. } => {
				if !empty.is_empty() {
					Status::Starved {
						missing: empty.clone(),
					}
				} else if *stalled {
					Status::Clogged
				} else {
					passing
				}
			}
			Kind::Storage { clogged: true, .. } => Status::Clogged,
			Kind::Rebuilding { clogged: true, .. } => Status::Clogged,
			Kind::Sink
			| Kind::Bridge
			| Kind::Pass { .. }
			| Kind::Storage { .. }
			| Kind::Rebuilding { .. } => passing,
		}
	}

	/// A Protocol Stash's slots in order, `None` for an empty one; empty for any other facility.
	pub(super) fn storage(&self) -> Vec<Option<Slot>> {
		match &self.kind {
			Kind::Storage { slots, .. } => slots.to_vec(),
			_ => Vec::new(),
		}
	}

	/// Whether the facility's dedicated activation input, if it has one, is currently met: a forge
	/// of luminance runs its arrays only while it is.
	pub(super) fn activation_ready(&self, now: u64) -> bool {
		let Kind::Machine { activation, .. } = &self.kind else {
			return true;
		};
		activation.as_ref().is_none_or(|state| state.ready(now))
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

	pub(super) fn step(
		&mut self,
		node: &Node,
		tracks: &mut [Track],
		depots: &mut BTreeMap<SheetId, DepotPool>,
		rebuilding: &mut BTreeMap<SheetId, RebuildingPool>,
		now: u64,
		environment_ready: &[bool],
	) {
		if matches!(self.kind, Kind::Inert(_)) {
			return;
		}
		let before = self.tally.moves;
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
						self.tally.pass(1);
					}
				}
			}
			Kind::Pass { only, gate } => {
				if let Some(gate) = gate {
					gate.tick();
				}
				if node.ins().len() == 1 && node.outs().len() == 1 {
					let in_wire = node.ins()[0].1;
					let out_wire = node.outs()[0].1;
					if gate.as_ref().is_none_or(Pace::ready)
						&& let Some(item) = tracks[in_wire].head().cloned()
						&& only.as_ref().is_none_or(|only| *only == item)
						&& tracks[out_wire].accepts(&item)
					{
						tracks[in_wire].pop_head();
						tracks[out_wire].push(item);
						self.tally.pass(1);
						if let Some(gate) = gate.as_mut() {
							gate.spend();
						}
					}
				} else {
					let passed = pass_on(
						node,
						tracks,
						only.as_ref(),
						gate.as_mut(),
						&mut self.next_in,
						&mut self.next_out,
					);
					self.tally.pass(passed);
				}
			}
			Kind::Depot {
				sheet,
				deposit,
				withdraw,
				enabled,
				stalled,
				empty,
			} => {
				*stalled = false;
				empty.clear();
				let pool = depots.entry(*sheet).or_default();
				if *deposit {
					deposit_inputs(node, tracks, pool, *enabled, &mut self.tally);
				}
				if *enabled {
					withdraw_from_pool(withdraw, node, tracks, pool, stalled, empty, &mut self.tally);
				}
			}
			Kind::Storage {
				sheet,
				slots,
				mode,
				enabled,
				clogged,
			} => {
				if *mode == StorageMode::Remote && *enabled && now.is_multiple_of(STORAGE_FLUSH_TICKS) {
					let pool = depots.entry(*sheet).or_default();
					flush(slots, pool, &mut self.tally);
				}
				give_from_slots(node, tracks, slots, &mut self.tally);
				pass_through(node, tracks, &mut self.tally);
				*clogged = store_inputs(node, tracks, slots, &mut self.tally);
			}
			Kind::Rebuilding { sheet, clogged } => match rebuilding.get_mut(sheet) {
				Some(pool) => *clogged = deposit_rebuilding(node, tracks, pool, &mut self.tally),
				None => *clogged = true,
			},
		}
		if self.tally.moves != before {
			self.active = now;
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
			tally.produce(item, 1);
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
			tally.consume(&item, 1);
		}
	}
}

/// Takes the head of every input into the pool, or discards it when the sheet has no depot access.
fn deposit_inputs(
	node: &Node,
	tracks: &mut [Track],
	depot: &mut DepotPool,
	enabled: bool,
	tally: &mut Tally,
) {
	for &(_, wire) in node.ins() {
		let Some(item) = tracks[wire].pop_head() else {
			continue;
		};
		tally.store(&item, 1);
		if enabled {
			depot.deposit(&item, 1);
		}
	}
}

/// Takes the head of every input into the shared Rebuilding Depot, holding back an item the depot
/// does not accept or has no room for; true when an input was held back.
fn deposit_rebuilding(
	node: &Node,
	tracks: &mut [Track],
	pool: &mut RebuildingPool,
	tally: &mut Tally,
) -> bool {
	let mut clogged = false;
	for &(_, wire) in node.ins() {
		let Some(item) = tracks[wire].head().cloned() else {
			continue;
		};
		if pool.deposit(&item) {
			tracks[wire].pop_head();
			tally.store(&item, 1);
		} else {
			clogged = true;
		}
	}
	clogged
}

/// Gives each named output port one item from the pool, only onto the run attached to that port.
fn withdraw_from_pool(
	withdraw: &mut [(usize, ItemId, Layer, Pace)],
	node: &Node,
	tracks: &mut [Track],
	depot: &mut DepotPool,
	stalled: &mut bool,
	empty: &mut Vec<ItemId>,
	tally: &mut Tally,
) {
	// A port is stalled only when an item is due and the run cannot take it, as with a source's lanes.
	for (port, item, _, pace) in withdraw {
		pace.tick();
		if !pace.ready() {
			if !depot.available(item) && !empty.contains(item) {
				empty.push(item.clone());
			}
			continue;
		}
		let Some(wire) = node.ports.get(*port).and_then(|port| port.wire) else {
			if depot.available(item) {
				*stalled = true;
			} else if !empty.contains(item) {
				empty.push(item.clone());
			}
			continue;
		};
		if !tracks[wire].accepts(item) {
			if depot.available(item) {
				*stalled = true;
			} else if !empty.contains(item) {
				empty.push(item.clone());
			}
			continue;
		}
		if depot.withdraw(item) {
			tracks[wire].push(item.clone());
			tally.release(item, 1);
			pace.spend();
		} else if !empty.contains(item) {
			empty.push(item.clone());
		}
	}
}

/// The slot an incoming item goes into: the first free one, else the first non-full slot holding the
/// same item. A stash that has neither leaves the item on the run.
fn slot_for(slots: &[Option<Slot>; STORAGE_SLOTS], item: &ItemId) -> Option<usize> {
	let matching = |slot: &Option<Slot>| {
		slot.as_ref()
			.is_some_and(|slot| slot.item == *item && slot.count < STACK_SIZE)
	};
	slots
		.iter()
		.position(Option::is_none)
		.or_else(|| slots.iter().position(matching))
}

/// Takes one head item per input into a slot; a full stash leaves the item on the run.
fn store_inputs(
	node: &Node,
	tracks: &mut [Track],
	slots: &mut [Option<Slot>; STORAGE_SLOTS],
	tally: &mut Tally,
) -> bool {
	let mut clogged = false;
	for &(_, wire) in node.ins() {
		let Some(item) = tracks[wire].head().cloned() else {
			continue;
		};
		let Some(index) = slot_for(slots, &item) else {
			clogged = true;
			continue;
		};
		tracks[wire].pop_head();
		match &mut slots[index] {
			Some(slot) => slot.count += 1,
			free => {
				*free = Some(Slot {
					item: item.clone(),
					count: 1,
				})
			}
		}
		tally.store(&item, 1);
	}
	clogged
}

/// Gives each output one item per tick from any slot the run accepts.
fn give_from_slots(
	node: &Node,
	tracks: &mut [Track],
	slots: &mut [Option<Slot>; STORAGE_SLOTS],
	tally: &mut Tally,
) {
	if slots.iter().all(Option::is_none) {
		return;
	}
	for &(_, wire) in node.outs() {
		let Some(index) = slots
			.iter()
			.position(|slot| slot.as_ref().is_some_and(|slot| tracks[wire].accepts(&slot.item)))
		else {
			continue;
		};
		let Some(slot) = slots[index].as_mut() else {
			continue;
		};
		tracks[wire].push(slot.item.clone());
		tally.release(&slot.item, 1);
		slot.count -= 1;
		if slot.count == 0 {
			slots[index] = None;
		}
	}
}

/// Hands each input's head straight to an output that accepts it, so an item does not enter the slots
/// while the output side has room.
fn pass_through(node: &Node, tracks: &mut [Track], tally: &mut Tally) {
	for &(_, in_wire) in node.ins() {
		let Some(item) = tracks[in_wire].head().cloned() else {
			continue;
		};
		let Some(out_wire) = node
			.outs()
			.iter()
			.map(|&(_, wire)| wire)
			.find(|&wire| tracks[wire].accepts(&item))
		else {
			continue;
		};
		tracks[in_wire].pop_head();
		tracks[out_wire].push(item);
		tally.pass(1);
	}
}

/// Moves every slot's whole count into the pool.
fn flush(slots: &mut [Option<Slot>; STORAGE_SLOTS], depot: &mut DepotPool, tally: &mut Tally) {
	for slot in slots.iter_mut() {
		if let Some(slot) = slot.take() {
			depot.deposit(&slot.item, u64::from(slot.count));
			tally.release(&slot.item, u64::from(slot.count));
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
