// SPDX-License-Identifier: MPL-2.0
//! A machine with input buffers, a craft timer and an output buffer.

use std::collections::{BTreeMap, VecDeque};

use super::track::{HandOut, Track, hand_out};
use super::{STACK_SIZE, STARVE_AFTER_TICKS, TICKS_PER_SECOND, Tally};
use crate::catalog::{ItemId, Layer, RecipeDef};
use crate::sim::Status;
use crate::sim::graph::{Lane, Node};

#[derive(Debug)]
pub(super) struct Machine {
	recipe: RecipeDef,
	layers: BTreeMap<ItemId, Layer>,
	/// The aggregated product counts one craft adds, before the chance byproduct.
	makes: Vec<(ItemId, u32)>,
	pub inputs: BTreeMap<ItemId, u32>,
	pub outputs: VecDeque<ItemId>,
	duration: u32,
	/// Ticks the running craft has taken.
	crafting: Option<u32>,
	/// The expected count of the chance byproduct, until it adds up to a whole item.
	byproduct: f64,
	/// The gas whose active environment the machine needs, from the recipe.
	environment: Option<ItemId>,
	/// Whether a matching environment covered the machine on the last tick.
	environment_ready: bool,
	/// Ticks the machine has wanted an input it does not hold, while no craft runs.
	shortage: u32,
}

impl Machine {
	pub(super) fn new(recipe: RecipeDef, outputs: &[Lane], environment: Option<ItemId>) -> Self {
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
			byproduct: 0.0,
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
			self.byproduct = old.byproduct;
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

	/// The whole items of the chance byproduct the next craft adds, its expected count accumulated a
	/// whole item at a time.
	fn byproduct_pending(&self) -> u32 {
		let Some(extra) = &self.recipe.byproduct else {
			return 0;
		};
		let expected = f64::from(extra.count) * f64::from(extra.chance_percent) / 100.0;
		(self.byproduct + expected).floor().min(f64::from(extra.count)) as u32
	}

	/// Whether every item the next craft adds still fits its stack.
	fn room(&self) -> bool {
		let extra = self
			.recipe
			.byproduct
			.as_ref()
			.map(|extra| (&extra.item, self.byproduct_pending()));
		let fits = |item: &ItemId, count: u32| {
			let extra = extra
				.filter(|(extra, _)| *extra == item)
				.map_or(0, |(_, count)| count);
			self.held_out(item) + count + extra <= STACK_SIZE
		};
		self.makes.iter().all(|(item, count)| fits(item, *count))
			&& extra.is_none_or(|(item, count)| {
				self.makes.iter().any(|(made, _)| made == item) || self.held_out(item) + count <= STACK_SIZE
			})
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
		let mut made: Vec<(ItemId, u32)> = self
			.recipe
			.outputs
			.iter()
			.map(|stack| (stack.item.clone(), stack.count))
			.collect();
		if let Some(extra) = &self.recipe.byproduct {
			let whole = self.byproduct_pending();
			self.byproduct += f64::from(extra.count) * f64::from(extra.chance_percent) / 100.0;
			self.byproduct -= f64::from(whole);
			made.push((extra.item.clone(), whole));
		}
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
