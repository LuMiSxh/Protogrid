// SPDX-License-Identifier: MPL-2.0
//! A machine with input buffers, a craft timer and an output buffer.

use std::collections::VecDeque;

use super::formation::Roll;
use super::track::{HandOut, Track, hand_out};
use super::{STACK_SIZE, STARVE_AFTER_TICKS, TICKS_PER_SECOND, Tally};
use crate::catalog::{ItemId, Layer, RecipeDef};
use crate::sim::Status;
use crate::sim::graph::{Lane, Node};

/// One product a machine can hold: its item, the belt or pipe that carries it, how many the queue
/// holds, and how many one craft adds.
#[derive(Debug)]
struct Held {
	item: ItemId,
	layer: Layer,
	count: u32,
	per_craft: u32,
}

#[derive(Debug)]
pub(super) struct Machine {
	recipe: RecipeDef,
	/// The products this recipe can hold, indexed by the output queue.
	held: Vec<Held>,
	/// Held inputs, parallel to `recipe.inputs`.
	inputs: Vec<u32>,
	/// The held-product indices waiting to leave, oldest first.
	pub outputs: VecDeque<usize>,
	duration: u32,
	/// Ticks the running craft has taken.
	crafting: Option<u32>,
	/// Rolls whether the chance byproduct replaces the outputs, one roll per craft.
	roll: Roll,
	/// The gas whose active environment the machine needs, from the recipe.
	environment: Option<ItemId>,
	/// Whether a matching environment covered the machine on the last tick.
	environment_ready: bool,
	/// Ticks the machine has wanted an input it does not hold, while no craft runs.
	shortage: u32,
}

impl Machine {
	pub(super) fn new(recipe: RecipeDef, outputs: &[Lane], environment: Option<ItemId>, roll: Roll) -> Self {
		let duration = (recipe.duration_seconds * f64::from(TICKS_PER_SECOND))
			.round()
			.max(1.0) as u32;
		let layer_of = |item: &ItemId| {
			outputs
				.iter()
				.find(|lane| lane.item == *item)
				.map_or(Layer::Belt, |lane| lane.layer)
		};
		let mut held: Vec<Held> = Vec::new();
		for stack in &recipe.outputs {
			if let Some(held) = held.iter_mut().find(|held| held.item == stack.item) {
				held.per_craft += stack.count;
			} else {
				held.push(Held {
					item: stack.item.clone(),
					layer: layer_of(&stack.item),
					count: 0,
					per_craft: stack.count,
				});
			}
		}
		if let Some(extra) = &recipe.byproduct {
			if let Some(held) = held.iter_mut().find(|held| held.item == extra.item) {
				held.per_craft = held.per_craft.max(extra.count);
			} else {
				held.push(Held {
					item: extra.item.clone(),
					layer: layer_of(&extra.item),
					count: 0,
					per_craft: extra.count,
				});
			}
		}
		let input_slots = recipe.inputs.len();
		Self {
			recipe,
			held,
			inputs: vec![0; input_slots],
			outputs: VecDeque::new(),
			duration,
			crafting: None,
			roll,
			environment_ready: environment.is_none(),
			environment,
			shortage: 0,
		}
	}

	pub(super) fn recipe_id(&self) -> &crate::catalog::RecipeId {
		&self.recipe.id
	}

	/// The held input counts, paired with the recipe's input items.
	pub(super) fn inputs(&self) -> impl Iterator<Item = (&ItemId, u32)> {
		self.recipe
			.inputs
			.iter()
			.map(|stack| &stack.item)
			.zip(self.inputs.iter().copied())
	}

	/// The queued products, one entry per item.
	pub(super) fn outputs(&self) -> impl Iterator<Item = (&ItemId, u32)> {
		self.outputs.iter().map(|&index| (&self.held[index].item, 1))
	}

	/// Puts `count` of `item` into the input buffer when the recipe takes it, as a primed start.
	pub(super) fn prime(&mut self, item: &ItemId, count: u32) {
		if let Some(index) = self.index_of(item) {
			self.inputs[index] = self.inputs[index].max(count.min(STACK_SIZE));
		}
	}

	fn index_of(&self, item: &ItemId) -> Option<usize> {
		self.recipe.inputs.iter().position(|stack| stack.item == *item)
	}

	/// How far the running craft is, `0..=1`.
	pub(super) fn progress(&self) -> f64 {
		self.crafting
			.map_or(0.0, |ticks| f64::from(ticks) / f64::from(self.duration))
	}

	/// Takes over `old`'s buffers, clamped to the stacks of this recipe, and its craft in progress when
	/// the recipe is the same; a changed recipe starts its craft over.
	pub(super) fn inherit(&mut self, old: &Machine) {
		self.inputs = self
			.recipe
			.inputs
			.iter()
			.map(|stack| {
				old.index_of(&stack.item)
					.map_or(0, |index| old.inputs[index].min(STACK_SIZE))
			})
			.collect();
		for held in &mut self.held {
			held.count = 0;
		}
		self.outputs = old
			.outputs
			.iter()
			.filter_map(|&old_index| {
				let item = &old.held[old_index].item;
				let index = self.held.iter().position(|held| held.item == *item)?;
				let held = &mut self.held[index];
				if held.count < STACK_SIZE {
					held.count += 1;
					Some(index)
				} else {
					None
				}
			})
			.collect();
		if self.recipe.id == old.recipe.id {
			self.crafting = old.crafting;
			self.roll = old.roll.clone();
			self.shortage = old.shortage;
		}
	}

	/// Clogged when no craft fits, else starved after an input has been missing for
	/// [`STARVE_AFTER_TICKS`] while no craft runs, else overfed when an input keeps a full stack while
	/// the machine still crafts and hands out, else running.
	pub(super) fn status(&self) -> Status {
		if let Some(gas) = &self.environment
			&& !self.environment_ready
		{
			return Status::Environment { gas: gas.clone() };
		}
		if !self.room() {
			return Status::Clogged;
		}
		let missing: Vec<ItemId> = self
			.recipe
			.inputs
			.iter()
			.filter(|stack| self.held_in(&stack.item) < stack.count)
			.map(|stack| stack.item.clone())
			.collect();
		if self.crafting.is_none() && !missing.is_empty() && self.shortage >= STARVE_AFTER_TICKS {
			return Status::Starved { missing };
		}
		if self.overfed() {
			return Status::Overfed;
		}
		Status::Running
	}

	fn held_in(&self, item: &ItemId) -> u32 {
		self.index_of(item).map_or(0, |index| self.inputs[index])
	}

	/// Whether every input item is there for a craft.
	fn fed(&self) -> bool {
		self.recipe
			.inputs
			.iter()
			.zip(&self.inputs)
			.all(|(stack, held)| *held >= stack.count)
	}

	/// Whether a full stack of an input waits while the machine could still start a craft.
	fn overfed(&self) -> bool {
		self.can_start()
			&& self
				.recipe
				.inputs
				.iter()
				.zip(&self.inputs)
				.any(|(_, held)| *held >= STACK_SIZE)
	}

	/// Whether either outcome of the next craft still fits its stacks. The byproduct replaces the
	/// outputs, but the roll only comes when the craft ends, so both are checked at their full counts
	/// and a machine blocks as soon as either one could overflow.
	fn room(&self) -> bool {
		self.held
			.iter()
			.all(|held| held.count + held.per_craft <= STACK_SIZE)
	}

	/// Whether an item of the recipe's inputs has room for one more on its stack.
	pub(super) fn wants(&self, item: &ItemId) -> bool {
		self.index_of(item)
			.is_some_and(|index| self.inputs[index] < STACK_SIZE)
	}

	/// Takes what it can, advances its craft and hands its products out.
	pub(super) fn step(
		&mut self,
		node: &Node,
		tracks: &mut [Track],
		next: &mut HandOut,
		tally: &mut Tally,
		environment_ready: bool,
	) {
		self.environment_ready = environment_ready;
		let took = self.take_in(node, tracks);
		if !took
			&& self.crafting.is_none()
			&& self.inputs.iter().all(|held| *held == 0)
			&& self.outputs.is_empty()
			&& !self.recipe.inputs.is_empty()
		{
			self.shortage = self.shortage.saturating_add(1);
			return;
		}
		self.craft(tally);
		self.give_out(node, tracks, next);
	}

	fn take_in(&mut self, node: &Node, tracks: &mut [Track]) -> bool {
		let mut took = false;
		for &(_, wire) in node.ins() {
			let Some(item) = tracks[wire].head().cloned() else {
				continue;
			};
			let Some(index) = self.index_of(&item) else {
				continue;
			};
			if self.inputs[index] < STACK_SIZE {
				tracks[wire].pop_head();
				self.inputs[index] += 1;
				took = true;
			}
		}
		took
	}

	fn craft(&mut self, tally: &mut Tally) {
		if let Some(ticks) = &mut self.crafting {
			*ticks += 1;
			if *ticks >= self.duration {
				self.crafting = None;
				self.finish(tally);
			}
		}
		let fed = self.fed();
		if self.crafting.is_none() && self.environment_ready && fed && self.room() {
			self.start(tally);
		}
		let waiting = self.crafting.is_none() && !fed;
		self.shortage = if waiting {
			self.shortage.saturating_add(1)
		} else {
			0
		};
	}

	fn can_start(&self) -> bool {
		self.fed() && self.room()
	}

	fn start(&mut self, tally: &mut Tally) {
		for (stack, held) in self.recipe.inputs.iter().zip(&mut self.inputs) {
			*held -= stack.count;
			tally.consume(&stack.item, u64::from(stack.count));
		}
		self.crafting = Some(0);
	}

	fn finish(&mut self, tally: &mut Tally) {
		// Unverified against AKEData's "prob" alone; observed in game: a won roll yields the byproduct
		// instead of the outputs, never both.
		let replaced = self
			.recipe
			.byproduct
			.as_ref()
			.filter(|extra| self.roll.percent(extra.chance_percent));
		let made: Vec<(usize, u32)> = match replaced {
			Some(extra) => vec![(
				self.held
					.iter()
					.position(|held| held.item == extra.item)
					.expect("the byproduct is a held product"),
				extra.count,
			)],
			None => self
				.recipe
				.outputs
				.iter()
				.map(|stack| {
					(
						self.held
							.iter()
							.position(|held| held.item == stack.item)
							.expect("a recipe output is a held product"),
						stack.count,
					)
				})
				.collect(),
		};
		for (index, count) in made {
			self.held[index].count += count;
			tally.produce(&self.held[index].item, u64::from(count));
			self.outputs.extend(std::iter::repeat_n(index, count as usize));
		}
	}

	/// Hands out every product that finds a free output, one per output, so several buffered products
	/// leave on their own belts in the same tick.
	fn give_out(&mut self, node: &Node, tracks: &mut [Track], next: &mut HandOut) {
		let mut index = 0;
		let mut blocked = [false; 2];
		while index < self.outputs.len() {
			let held_index = self.outputs[index];
			let layer = self.held[held_index].layer;
			let slot = match layer {
				Layer::Belt => 0,
				Layer::Pipe => 1,
			};
			if !blocked[slot] {
				let outs = node.outs_on(layer);
				if outs.iter().all(|&wire| tracks[wire].full()) {
					blocked[slot] = true;
				} else if hand_out(tracks, outs, next, layer, &self.held[held_index].item) {
					self.outputs.remove(index);
					self.held[held_index].count -= 1;
					continue;
				}
			}
			index += 1;
		}
	}
}
