use crate::catalog::{ItemId, Layer};
use crate::sim::graph::Node;

use super::super::Tally;
use super::super::machine::Machine;
use super::super::track::{HandOut, Track, hand_out};

/// The materials a crucible forwards without reacting: one solid and up to two fluids.
#[derive(Debug)]
pub(in crate::sim::tick) struct PassthroughState {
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
	pub(super) fn take(&mut self, node: &Node, tracks: &mut [Track], machines: &[Machine]) {
		for &(_, wire) in node.ins() {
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
	pub(super) fn give(&mut self, node: &Node, tracks: &mut [Track], next: &mut HandOut, tally: &mut Tally) {
		let mut index = 0;
		while let Some((item, layer)) = self.pending.get(index).cloned() {
			if hand_out(tracks, node.outs_on(layer), next, layer, &item) {
				self.pending.remove(index);
				tally.passed += 1;
			} else {
				index += 1;
			}
		}
	}
}
