// SPDX-License-Identifier: MPL-2.0
//! A machine with input buffers, a craft timer and an output buffer.

use std::collections::{BTreeMap, VecDeque};

use super::formation::Roll;
use super::track::{HandOut, Track, hand_out};
use super::{STACK_SIZE, STARVE_AFTER_TICKS, TICKS_PER_SECOND, Tally};
use crate::catalog::{ItemId, Layer, RecipeDef};
use crate::sim::Status;
use crate::sim::graph::{Lane, Node};

#[derive(Debug)]
pub(super) struct Machine {
	recipe: RecipeDef,
	layers: BTreeMap<ItemId, Layer>,
	/// The aggregated product counts a craft adds when its chance byproduct does not replace them.
	makes: Vec<(ItemId, u32)>,
	pub inputs: BTreeMap<ItemId, u32>,
	pub outputs: VecDeque<ItemId>,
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
		let mut makes: BTreeMap<ItemId, u32> = BTreeMap::new();
		for stack in &recipe.outputs {
			*makes.entry(stack.item.clone()).or_default() += stack.count;
		}
		Self {
			layers: outputs
				.iter()
				.map(|lane| (lane.item.clone(), lane.layer))
				.collect(),
			makes: makes.into_iter().collect(),
			recipe,
			inputs: BTreeMap::new(),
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

	/// Puts `count` of `item` into the input buffer when the recipe takes it, as a primed start.
	pub(super) fn prime(&mut self, item: &ItemId, count: u32) {
		if self.recipe.inputs.iter().any(|stack| stack.item == *item) {
			let held = self.inputs.entry(item.clone()).or_default();
			*held = (*held).max(count.min(STACK_SIZE));
		}
	}

	/// How far the running craft is, `0..=1`.
	pub(super) fn progress(&self) -> f64 {
		self.crafting
			.map_or(0.0, |ticks| f64::from(ticks) / f64::from(self.duration))
	}

	/// Takes over `old`'s buffers, clamped to the stacks of this recipe, and its craft in progress when
	/// the recipe is the same; a changed recipe starts its craft over.
	pub(super) fn inherit(&mut self, old: &Machine) {
		self.inputs = old
			.inputs
			.iter()
			.filter(|(item, _)| self.recipe.inputs.iter().any(|stack| stack.item == **item))
			.map(|(item, &count)| (item.clone(), count.min(STACK_SIZE)))
			.collect();
		let keeps = |item: &ItemId| {
			self.recipe.outputs.iter().any(|stack| stack.item == *item)
				|| self
					.recipe
					.byproduct
					.as_ref()
					.is_some_and(|extra| extra.item == *item)
		};
		let mut seen: BTreeMap<ItemId, u32> = BTreeMap::new();
		self.outputs = old
			.outputs
			.iter()
			.filter_map(|item| {
				let count = seen.entry(item.clone()).or_default();
				*count += 1;
				(keeps(item) && *count <= STACK_SIZE).then(|| item.clone())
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
		self.inputs.get(item).copied().unwrap_or(0)
	}

	fn held_out(&self, item: &ItemId) -> u32 {
		self.outputs.iter().filter(|held| *held == item).count() as u32
	}

	/// Whether every input item is there for a craft.
	fn fed(&self) -> bool {
		self.recipe
			.inputs
			.iter()
			.all(|stack| self.held_in(&stack.item) >= stack.count)
	}

	/// Whether a full stack of an input waits while the machine could still start a craft.
	fn overfed(&self) -> bool {
		self.can_start()
			&& self
				.recipe
				.inputs
				.iter()
				.any(|stack| self.held_in(&stack.item) >= STACK_SIZE)
	}

	/// Whether either outcome of the next craft still fits its stacks. The byproduct replaces the
	/// outputs, but the roll only comes when the craft ends, so both are checked at their full counts
	/// and a machine blocks as soon as either one could overflow.
	fn room(&self) -> bool {
		let fits = |item: &ItemId, count: u32| self.held_out(item) + count <= STACK_SIZE;
		self.makes.iter().all(|(item, count)| fits(item, *count))
			&& self
				.recipe
				.byproduct
				.as_ref()
				.is_none_or(|extra| fits(&extra.item, extra.count))
	}

	/// Whether an item of the recipe's inputs has room for one more on its stack.
	pub(super) fn wants(&self, item: &ItemId) -> bool {
		self.recipe
			.inputs
			.iter()
			.any(|stack| stack.item == *item && self.held_in(item) < STACK_SIZE)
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
		self.take_in(node, tracks);
		self.craft(tally);
		self.give_out(node, tracks, next);
	}

	fn take_in(&mut self, node: &Node, tracks: &mut [Track]) {
		for &(_, wire) in node.ins() {
			if tracks[wire].head().is_some_and(|item| self.wants(item))
				&& let Some(item) = tracks[wire].pop_head()
			{
				*self.inputs.entry(item).or_default() += 1;
			}
		}
	}

	fn craft(&mut self, tally: &mut Tally) {
		if let Some(ticks) = &mut self.crafting {
			*ticks += 1;
			if *ticks >= self.duration {
				self.crafting = None;
				self.finish(tally);
			}
		}
		if self.crafting.is_none() && self.environment_ready && self.can_start() {
			self.start(tally);
		}
		self.track_shortage();
	}

	/// Counts the ticks spent waiting for an input while no craft runs; starting a craft or holding
	/// every input clears it, so only a feed that stays short reaches [`STARVE_AFTER_TICKS`]. A missing
	/// environment does not pause the count: the input is just as short, and its status only takes
	/// precedence while the gas is off.
	fn track_shortage(&mut self) {
		let waiting = self.crafting.is_none() && !self.fed();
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
		for stack in &self.recipe.inputs {
			if let Some(held) = self.inputs.get_mut(&stack.item) {
				*held -= stack.count;
			}
			*tally.consumed.entry(stack.item.clone()).or_default() += u64::from(stack.count);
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
		let made: Vec<(ItemId, u32)> = match replaced {
			Some(extra) => vec![(extra.item.clone(), extra.count)],
			None => self
				.recipe
				.outputs
				.iter()
				.map(|stack| (stack.item.clone(), stack.count))
				.collect(),
		};
		for (item, count) in made {
			*tally.produced.entry(item.clone()).or_default() += u64::from(count);
			self.outputs.extend(std::iter::repeat_n(item, count as usize));
		}
	}

	/// Hands out every product that finds a free output, one per output, so several buffered products
	/// leave on their own belts in the same tick.
	fn give_out(&mut self, node: &Node, tracks: &mut [Track], next: &mut HandOut) {
		let mut index = 0;
		while let Some(item) = self.outputs.get(index) {
			let layer = self.layers.get(item).copied().unwrap_or(Layer::Belt);
			if hand_out(tracks, node.outs_on(layer), next, layer, item) {
				self.outputs.remove(index);
			} else {
				index += 1;
			}
		}
	}
}
