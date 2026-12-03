// SPDX-License-Identifier: MPL-2.0
//! The set of selected facilities and conduits and how a gesture changes it.

use std::collections::BTreeSet;

use protogrid_core::{CommentId, ConduitId, ConduitPart, FacilityId, Tile};

use crate::input::Mods;

/// One thing on the sheet that a selection can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Item {
	Facility(FacilityId),
	/// A whole belt or pipe run.
	Conduit(ConduitId),
	/// One tile of a run.
	Segment(ConduitId, Tile),
	Comment(CommentId),
}

impl Item {
	/// The part of a conduit this item stands for.
	pub fn part(self) -> Option<ConduitPart> {
		match self {
			Self::Conduit(id) => Some(ConduitPart::Line(id)),
			Self::Segment(id, tile) => Some(ConduitPart::Tile(id, tile)),
			Self::Facility(_) | Self::Comment(_) => None,
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectMode {
	Replace,
	Add,
	Subtract,
}

impl SelectMode {
	/// Shift adds to the selection, Alt subtracts, a bare gesture replaces it.
	pub fn from_mods(mods: Mods) -> SelectMode {
		match (mods.shift, mods.alt) {
			(_, true) => SelectMode::Subtract,
			(true, false) => SelectMode::Add,
			(false, false) => SelectMode::Replace,
		}
	}
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection(BTreeSet<Item>);

impl Selection {
	pub fn apply(&mut self, items: &[Item], mode: SelectMode) {
		match mode {
			SelectMode::Replace => self.0 = items.iter().copied().collect(),
			SelectMode::Add => {
				for &item in items {
					self.add(item);
				}
			}
			SelectMode::Subtract => items.iter().for_each(|item| {
				self.0.remove(item);
			}),
		}
	}

	/// A whole run holds its tiles, so a tile of a selected run is not listed again and a run drops
	/// the tiles it takes over.
	fn add(&mut self, item: Item) {
		match item {
			Item::Segment(id, _) if self.0.contains(&Item::Conduit(id)) => {}
			Item::Conduit(id) => {
				self.0
					.retain(|held| !matches!(held, Item::Segment(run, _) if *run == id));
				self.0.insert(item);
			}
			_ => {
				self.0.insert(item);
			}
		}
	}

	pub fn retain(&mut self, keep: impl Fn(Item) -> bool) {
		self.0.retain(|&item| keep(item));
	}

	pub fn contains(&self, item: Item) -> bool {
		self.0.contains(&item)
	}

	pub fn iter(&self) -> impl Iterator<Item = FacilityId> + '_ {
		self.0.iter().filter_map(|item| match *item {
			Item::Facility(id) => Some(id),
			Item::Conduit(_) | Item::Segment(..) | Item::Comment(_) => None,
		})
	}

	/// The selected runs and single tiles of runs.
	pub fn parts(&self) -> Vec<ConduitPart> {
		self.0.iter().filter_map(|item| item.part()).collect()
	}

	pub fn segments(&self) -> impl Iterator<Item = (ConduitId, Tile)> + '_ {
		self.0.iter().filter_map(|item| match *item {
			Item::Segment(id, tile) => Some((id, tile)),
			_ => None,
		})
	}

	pub fn conduits(&self) -> impl Iterator<Item = ConduitId> + '_ {
		self.0.iter().filter_map(|item| match *item {
			Item::Conduit(id) => Some(id),
			Item::Facility(_) | Item::Segment(..) | Item::Comment(_) => None,
		})
	}

	pub fn comments(&self) -> impl Iterator<Item = CommentId> + '_ {
		self.0.iter().filter_map(|item| match *item {
			Item::Comment(id) => Some(id),
			Item::Facility(_) | Item::Conduit(_) | Item::Segment(..) => None,
		})
	}

	pub fn ids(&self) -> Vec<FacilityId> {
		self.iter().collect()
	}

	pub fn len(&self) -> usize {
		self.0.len()
	}

	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}
}

#[cfg(test)]
mod tests;
