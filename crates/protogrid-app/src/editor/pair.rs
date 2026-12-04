// SPDX-License-Identifier: MPL-2.0
//! The pairing tool: dragging from an underground unit to the unit it should link with. The core
//! decides what a link may be; the editor asks it about every unit when the drag starts, so the
//! rejected ones show before the pointer reaches them.

use protogrid_core::catalog::Logistics;
use protogrid_core::{ErrorInfo, FacilityId, Op, Rect, Tile};

use super::{Editor, Gesture, Verdict};
use crate::camera::{rect_world, tile_at};

/// One underground unit a link could end at, with why the core would refuse it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairTarget {
	pub facility: FacilityId,
	pub rect: Rect,
	pub rejected: Option<String>,
}

/// A link being dragged from an underground unit: every unit it could end at, and how releasing
/// now would end.
#[derive(Clone, Debug, PartialEq)]
pub struct PairPreview {
	pub source: Rect,
	/// World points from the source's centre to the pointer, or to the centre of the unit under it.
	pub line: [[f32; 2]; 2],
	pub targets: Vec<PairTarget>,
	pub verdict: Verdict,
}

/// The op that links `source` (of `role`) with `other`, whichever end the drag started at.
fn pair_op(source: FacilityId, role: Logistics, other: FacilityId) -> Op {
	if role == Logistics::UndergroundOutlet {
		Op::PairUnderground {
			inlet: other,
			outlet: source,
		}
	} else {
		Op::PairUnderground {
			inlet: source,
			outlet: other,
		}
	}
}

fn centre([x, y, w, h]: [f32; 4]) -> [f32; 2] {
	[x + w / 2.0, y + h / 2.0]
}

impl Editor {
	pub(super) fn begin_pair(&mut self, tile: Tile) {
		let Some(placed) = self.facility_at(tile).and_then(|id| self.scene.get(id)) else {
			return;
		};
		let Some(role) = placed.logistics.filter(|_| placed.is_underground()) else {
			self.error = Some(
				ErrorInfo::new(
					"NothingToPair",
					"Press on an underground inlet or outlet to link it",
				)
				.with_hint("Start a link from an underground inlet or outlet."),
			);
			return;
		};
		let source = placed.id;
		let targets = self.pair_targets(source, role);
		self.gesture = Gesture::Pair {
			source,
			role,
			targets,
		};
	}

	/// Every other underground unit, each with the core's verdict on linking it to `source`.
	fn pair_targets(&self, source: FacilityId, role: Logistics) -> Vec<PairTarget> {
		let session = self.shared.lock();
		self.scene
			.facilities()
			.iter()
			.filter(|placed| placed.id != source && placed.is_underground() && self.is_visible(placed.id))
			.map(|placed| PairTarget {
				facility: placed.id,
				rect: placed.rect,
				rejected: session
					.check(&pair_op(source, role, placed.id))
					.err()
					.map(|error| error.to_string()),
			})
			.collect()
	}

	fn facility_under_pointer(&self) -> Option<FacilityId> {
		self.facility_at(tile_at(self.camera.to_world(self.pointer)))
	}

	/// Links to the unit under the pointer, if it is one the drag listed; anywhere else cancels. A
	/// rejected unit is tried anyway, so the status bar names the rule it breaks.
	pub(super) fn finish_pair(&mut self, source: FacilityId, role: Logistics, targets: &[PairTarget]) {
		let hovered = self.facility_under_pointer();
		if let Some(target) = targets.iter().find(|target| Some(target.facility) == hovered) {
			self.apply(pair_op(source, role, target.facility));
		}
	}

	pub(super) fn pair_preview(&self) -> Option<PairPreview> {
		let Gesture::Pair { source, targets, .. } = &self.gesture else {
			return None;
		};
		let source_rect = self.scene.get(*source)?.rect;
		let hovered = self.facility_under_pointer().filter(|id| id != source);
		let target = hovered.and_then(|id| targets.iter().find(|target| target.facility == id));
		let verdict = match (hovered, target) {
			(None, _) => Verdict::Open,
			(Some(_), None) => Verdict::Invalid("Not an underground unit".to_owned()),
			(Some(_), Some(target)) => target.rejected.clone().map_or(Verdict::Valid, Verdict::Invalid),
		};
		let end = target.map_or(self.camera.to_world(self.pointer), |target| {
			centre(rect_world(target.rect))
		});
		Some(PairPreview {
			source: source_rect,
			line: [centre(rect_world(source_rect)), end],
			targets: targets.clone(),
			verdict,
		})
	}
}
