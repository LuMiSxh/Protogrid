// SPDX-License-Identifier: MPL-2.0
//! Per-sheet index of where every port stands, built on demand from a sheet and its catalog.

use std::collections::{BTreeMap, HashMap};

use crate::catalog::{Catalog, Flow};
use crate::geometry::{Placement, PortPlacement, Tile};
use crate::model::{FacilityId, PortRef, Sheet};

/// The placed facilities and ports of one sheet, a snapshot that is rebuilt after an edit.
pub struct Topology<'a> {
	placements: BTreeMap<FacilityId, Placement<'a>>,
	ports: HashMap<Tile, Vec<(PortRef, PortPlacement)>>,
}

impl<'a> Topology<'a> {
	/// Indexes the ports of every facility on `sheet` whose building `catalog` knows.
	pub fn new(sheet: &Sheet, catalog: &'a Catalog) -> Self {
		let mut placements = BTreeMap::new();
		let mut ports: HashMap<Tile, Vec<(PortRef, PortPlacement)>> = HashMap::new();
		for (&facility, placed) in &sheet.facilities {
			let Some(def) = catalog.building(&placed.building) else {
				continue;
			};
			let placement = Placement {
				def,
				at: placed.at,
				rotation: placed.rotation,
			};
			for (port, at) in placement.ports().enumerate() {
				ports
					.entry(at.tile)
					.or_default()
					.push((PortRef { facility, port }, at));
			}
			placements.insert(facility, placement);
		}
		Self { placements, ports }
	}

	/// Where `facility` stands, or `None` when it is not on the sheet or its building is unknown.
	pub fn placement(&self, facility: FacilityId) -> Option<Placement<'a>> {
		self.placements.get(&facility).copied()
	}

	/// Every indexed facility with its placement, by id.
	pub fn placements(&self) -> impl Iterator<Item = (FacilityId, Placement<'a>)> {
		self.placements
			.iter()
			.map(|(&facility, &placement)| (facility, placement))
	}

	/// The ports that stand on `tile`.
	pub fn ports_at(&self, tile: Tile) -> &[(PortRef, PortPlacement)] {
		self.ports.get(&tile).map_or(&[], Vec::as_slice)
	}

	/// Every pair of ports that would wire without a conduit: an output and an input facing each other
	/// across a shared edge on one layer, with no conduit between them. Sorted by the two ports. Only a
	/// support unit or underground end may stand on that shared tile; validation rejects the rest.
	pub fn touching_links(&self) -> Vec<(PortRef, PortRef)> {
		let mut links = Vec::new();
		for (port, at) in self.ports.values().flatten() {
			if at.flow != Flow::Output {
				continue;
			}
			for (other, other_at) in self.ports_at(at.outside()) {
				if at.faces(other_at) {
					links.push((*port, *other));
				}
			}
		}
		links.sort_unstable();
		links
	}
}
