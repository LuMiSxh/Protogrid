// SPDX-License-Identifier: MPL-2.0
//! A belt or pipe run as a queue of discrete items.

use std::collections::{BTreeMap, VecDeque};

use super::{BELT_SPACING, BELT_SPEED, PIPE_SPACING, PIPE_SPEED, UNITS_PER_TILE};
use crate::catalog::{ItemId, Layer};
use crate::model::ConduitId;

/// An item on a run, `at` sub-tile units from the start of the run.
#[derive(Debug, Clone)]
pub(super) struct Carried {
	pub item: ItemId,
	pub at: i32,
}

/// The stretch of a run that one conduit covers.
#[derive(Debug, Clone, Copy)]
pub(super) struct Segment {
	pub conduit: ConduitId,
	pub start: i32,
}

#[derive(Debug)]
pub(super) struct Track {
	layer: Layer,
	speed: i32,
	spacing: i32,
	length: i32,
	/// Head first: the item nearest the far end comes first.
	items: VecDeque<Carried>,
	/// The only item a control port right at the far end lets in; others never get onto the run.
	filter: Option<ItemId>,
	pub segments: Vec<Segment>,
	pub entered: BTreeMap<ItemId, u64>,
}

impl Track {
	/// A run of `length` units; one shorter than the spacing is stretched to it, so a run always holds
	/// an item.
	pub(super) fn new(layer: Layer, length: i32, segments: Vec<Segment>, filter: Option<ItemId>) -> Self {
		let (speed, spacing) = match layer {
			Layer::Belt => (BELT_SPEED, BELT_SPACING),
			Layer::Pipe => (PIPE_SPEED, PIPE_SPACING),
		};
		Self {
			layer,
			speed,
			spacing,
			length: length.max(spacing),
			items: VecDeque::new(),
			filter,
			segments,
			entered: BTreeMap::new(),
		}
	}

	pub(super) fn layer(&self) -> Layer {
		self.layer
	}

	/// Moves every item on by one tick, each stopping a spacing behind the one ahead.
	pub(super) fn advance(&mut self) {
		let mut limit = self.length;
		for carried in &mut self.items {
			carried.at = (carried.at + self.speed).min(limit);
			limit = carried.at - self.spacing;
		}
	}

	/// The item waiting at the far end.
	pub(super) fn head(&self) -> Option<&ItemId> {
		self.items
			.front()
			.filter(|carried| carried.at >= self.length)
			.map(|carried| &carried.item)
	}

	pub(super) fn pop_head(&mut self) -> Option<ItemId> {
		self.head()?;
		self.items.pop_front().map(|carried| carried.item)
	}

	/// Whether `item` can get onto the run now: the entry is free and no filtering port refuses it.
	pub(super) fn accepts(&self, item: &ItemId) -> bool {
		let free = self.items.back().is_none_or(|last| last.at >= self.spacing);
		free && self.filter.as_ref().is_none_or(|only| only == item)
	}

	pub(super) fn push(&mut self, item: ItemId) {
		*self.entered.entry(item.clone()).or_default() += 1;
		self.items.push_back(Carried { item, at: 0 });
	}

	pub(super) fn carried(&self) -> impl Iterator<Item = &Carried> {
		self.items.iter()
	}

	/// The conduit that holds position `at`, and where that conduit starts.
	pub(super) fn segment_at(&self, at: i32) -> Option<Segment> {
		self.segments
			.iter()
			.rev()
			.find(|segment| segment.start <= at)
			.copied()
	}

	/// The stretch of the run that carries `conduit`.
	pub(super) fn segment(&self, conduit: ConduitId) -> Option<Segment> {
		self.segments
			.iter()
			.find(|segment| segment.conduit == conduit)
			.copied()
	}

	/// Whether the run goes through `conduit`.
	pub(super) fn holds(&self, conduit: ConduitId) -> bool {
		self.segment(conduit).is_some()
	}

	/// Adds the counts of items `old` put on its runs to this run's.
	pub(super) fn add_entered(&mut self, old: &Track) {
		for (item, &count) in &old.entered {
			*self.entered.entry(item.clone()).or_default() += count;
		}
	}

	/// Takes the items carried on `old` onto this run where the conduit under them survives: an item
	/// keeps its distance from that conduit's start, and is dropped when the conduit is gone, when that
	/// distance lies past the new end, or when the changed run would put it closer than a spacing to the
	/// item kept ahead of it.
	pub(super) fn admit<'a>(&mut self, old: impl Iterator<Item = &'a Track>) {
		let mut carried = Vec::new();
		for track in old {
			for item in &track.items {
				let Some(segment) = track.segment_at(item.at) else {
					continue;
				};
				let Some(into) = self.segment(segment.conduit) else {
					continue;
				};
				let at = into.start + (item.at - segment.start);
				if at <= self.length {
					carried.push(Carried {
						item: item.item.clone(),
						at,
					});
				}
			}
		}
		carried.sort_by_key(|item| std::cmp::Reverse(item.at));
		let mut limit = self.length;
		for item in carried {
			if item.at > limit {
				continue;
			}
			limit = item.at - self.spacing;
			self.items.push_back(item);
		}
	}
}

/// Where a facility's next hand-out to an output starts on each layer. A belt and a pipe output
/// rotate independently, so an item on one layer does not skip the other layer's turn.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct HandOut {
	next: [usize; 2],
}

impl HandOut {
	fn of(&mut self, layer: Layer) -> &mut usize {
		&mut self.next[match layer {
			Layer::Belt => 0,
			Layer::Pipe => 1,
		}]
	}
}

/// Puts `item` on the next run of `layer` among `outs` that takes it, starting after the one served
/// last; each layer keeps its own hand-out position. This is how a splitter hands out evenly and how
/// a machine gives several buffered products to several outputs in parallel.
pub(super) fn hand_out(
	tracks: &mut [Track],
	outs: &[usize],
	next: &mut HandOut,
	layer: Layer,
	item: &ItemId,
) -> bool {
	let open: Vec<usize> = outs
		.iter()
		.copied()
		.filter(|&wire| tracks[wire].layer() == layer)
		.collect();
	let next = next.of(layer);
	for step in 0..open.len() {
		let slot = (*next + step) % open.len();
		if tracks[open[slot]].accepts(item) {
			tracks[open[slot]].push(item.clone());
			*next = slot + 1;
			return true;
		}
	}
	false
}

pub(super) const fn tiles(units: i32) -> f64 {
	units as f64 / UNITS_PER_TILE as f64
}
