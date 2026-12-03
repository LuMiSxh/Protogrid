// SPDX-License-Identifier: MPL-2.0
//! Power budget of one sheet.
//!
//! A building with a power coverage reach (relay tower, pylon) powers every consuming building whose
//! footprint overlaps its footprint grown by that reach on every side. This is the rule of the
//! public planners; the game data gives the reach but no wiring model beyond it.

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::geometry::{Placement, Rect, Tile};
use crate::model::{FacilityId, Sheet};

/// What a sheet draws and which consumers sit inside coverage.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PowerReport {
	/// Combined draw of every consumer, covered or not.
	pub draw: u32,
	/// Consumers inside a coverage area.
	pub powered: BTreeSet<FacilityId>,
	/// Consumers outside every coverage area.
	pub unpowered: BTreeSet<FacilityId>,
}

/// Totals the power of `sheet`. Facilities whose building is not in `catalog` are ignored.
pub fn power_report(sheet: &Sheet, catalog: &Catalog) -> PowerReport {
	let placed: Vec<(FacilityId, Placement<'_>)> = sheet
		.facilities
		.iter()
		.filter_map(|(&id, facility)| {
			let def = catalog.building(&facility.building)?;
			Some((
				id,
				Placement {
					def,
					at: facility.at,
					rotation: facility.rotation,
				},
			))
		})
		.collect();
	let coverage: Vec<Rect> = placed
		.iter()
		.filter_map(|(_, placement)| coverage(placement))
		.collect();

	let mut report = PowerReport::default();
	for (id, placement) in &placed {
		if placement.def.power_draw == 0 {
			continue;
		}
		report.draw += placement.def.power_draw;
		let covered = coverage.iter().any(|area| overlaps(*area, placement.footprint()));
		if covered {
			&mut report.powered
		} else {
			&mut report.unpowered
		}
		.insert(*id);
	}
	report
}

/// The footprint grown by the building's reach, or `None` when it covers nothing.
fn coverage(placement: &Placement<'_>) -> Option<Rect> {
	let reach = i32::from(placement.def.power_reach);
	if reach == 0 {
		return None;
	}
	let Rect { min, w, h } = placement.footprint();
	Some(Rect {
		min: Tile::new(min.x - reach, min.y - reach),
		w: w + 2 * reach,
		h: h + 2 * reach,
	})
}

/// Whether the two rectangles share at least one tile.
fn overlaps(a: Rect, b: Rect) -> bool {
	a.min.x < b.min.x + b.w && b.min.x < a.min.x + a.w && a.min.y < b.min.y + b.h && b.min.y < a.min.y + a.h
}
