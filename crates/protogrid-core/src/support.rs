// SPDX-License-Identifier: MPL-2.0
//! How a conduit may share a tile with a placed facility.
//!
//! A bridge is a one-tile facility with an independent channel per axis, so a same-layer conduit
//! may run straight through it. Two conduits on one axis would share the tiles beside the bridge, so
//! tile occupancy already keeps each channel to one conduit. A pipe rides over belt bridges, splitters and
//! convergers, which are anchored on the ground; a belt never rides over their pipe counterparts. A
//! pipe control port is the exception: it is a small pipe-grid unit, so a belt passes under it. Pipes
//! also run over Depot Bus sections, loaders and unloaders; belts never do.

use crate::catalog::{BuildingDef, BuildingId, Catalog, Depot, Flow, Layer, Logistics, Side};
use crate::error::{Error, Result};
use crate::geometry::{Placement, Tile};
use crate::model::{Facility, FacilityId, PortRef, Underground};
use crate::path::TilePath;

/// What a conduit of one layer may do on a facility's tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overlap {
	Blocked,
	/// The conduit passes over the facility.
	Free,
	/// The conduit passes straight through one channel of the facility.
	Bridge,
}

pub(crate) fn overlap(def: &BuildingDef, layer: Layer) -> Overlap {
	let unit_layer = def.ports.first().map(|port| port.layer);
	let belt_unit = unit_layer == Some(Layer::Belt)
		&& (matches!(
			def.logistics,
			Some(Logistics::Bridge | Logistics::Splitter | Logistics::Converger)
		) || def.control_layer() == Some(Layer::Belt));
	match (def.logistics, unit_layer) {
		(Some(Logistics::Bridge), Some(unit)) if unit == layer => Overlap::Bridge,
		// A pipe rides over anything anchored on the belt grid, control ports included.
		_ if belt_unit && layer == Layer::Pipe => Overlap::Free,
		// A belt passes under a pipe control port; pipe bridges, splitters and convergers still block it.
		_ if def.control_layer() == Some(Layer::Pipe) && layer == Layer::Belt => Overlap::Free,
		_ if matches!(def.depot, Some(Depot::Section | Depot::Loader | Depot::Unloader))
			&& layer == Layer::Pipe =>
		{
			Overlap::Free
		}
		_ => Overlap::Blocked,
	}
}

/// A path tile with the headings the conduit enters and leaves it by.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pass {
	pub tile: Tile,
	pub heading_in: Side,
	pub heading_out: Side,
}

impl Pass {
	pub(crate) fn is_straight(&self) -> bool {
		self.heading_in == self.heading_out
	}
}

/// The tiles of `path` with their headings. `enter` is the heading into the first tile (out of the
/// source port) and `leave` the heading out of the last (into the target port). A free end has none and
/// runs on straight, as a one-tile run with no port does northwards.
pub(crate) fn passes(
	path: &TilePath,
	enter: Option<Side>,
	leave: Option<Side>,
) -> impl Iterator<Item = Pass> {
	let tiles = path.tiles();
	let first_out = tiles.get(1).map(|&next| heading(tiles[0], next));
	let last_in = tiles
		.len()
		.checked_sub(2)
		.map(|prev| heading(tiles[prev], path.last()));
	let enter = enter.or(first_out).or(leave).unwrap_or(Side::North);
	let leave = leave.or(last_in).unwrap_or(enter);
	tiles.iter().enumerate().map(move |(index, &tile)| Pass {
		tile,
		heading_in: index
			.checked_sub(1)
			.map_or(enter, |prev| heading(tiles[prev], tile)),
		heading_out: tiles.get(index + 1).map_or(leave, |&next| heading(tile, next)),
	})
}

/// The longest underground run, in straight-line tiles from the tile outside the inlet's port to the
/// tile outside the outlet's. Luca reads the game as 300 m and believes 1 tile = 1 m; neither is verified, so
/// revisit this constant if either proves wrong.
pub(crate) const UNDERGROUND_MAX_LENGTH: u32 = 300;

/// The tier of an underground unit: 2 for the manifold units, 1 for the others.
pub(crate) fn underground_tier(building: &BuildingId) -> u8 {
	if building.0.ends_with("_manifold") { 2 } else { 1 }
}

/// Whether `to` lies within `UNDERGROUND_MAX_LENGTH` tiles of `from` in a straight line. Compares
/// squared distances, so the limit is exact.
pub(crate) fn within_underground_reach(from: Tile, to: Tile) -> bool {
	let (dx, dy) = (u64::from(from.x.abs_diff(to.x)), u64::from(from.y.abs_diff(to.y)));
	let max = u64::from(UNDERGROUND_MAX_LENGTH);
	dx * dx + dy * dy <= max * max
}

/// The lanes of the underground link from the inlet to the outlet: each pipe input of the inlet with
/// the pipe output of the outlet in the same order. The units need the same number of lanes, at least one.
pub(crate) fn underground_lanes(
	catalog: &Catalog,
	(inlet_id, inlet): (FacilityId, &Facility),
	(outlet_id, outlet): (FacilityId, &Facility),
) -> Result<Vec<Underground>> {
	let inlets = pipe_port_indices(catalog, inlet, Flow::Input)?;
	let outlets = pipe_port_indices(catalog, outlet, Flow::Output)?;
	if inlets.is_empty() || inlets.len() != outlets.len() {
		return Err(Error::UndergroundLanes {
			inlet: inlet_id,
			outlet: outlet_id,
		});
	}
	Ok(inlets
		.into_iter()
		.zip(outlets)
		.map(|(inlet_port, outlet_port)| Underground {
			inlet: PortRef {
				facility: inlet_id,
				port: inlet_port,
			},
			outlet: PortRef {
				facility: outlet_id,
				port: outlet_port,
			},
		})
		.collect())
}

/// The indices, among the building's ports, of the pipe ports of the facility with this flow.
fn pipe_port_indices(catalog: &Catalog, facility: &Facility, flow: Flow) -> Result<Vec<usize>> {
	let def = catalog
		.building(&facility.building)
		.ok_or_else(|| Error::UnknownBuilding(facility.building.clone()))?;
	let placement = Placement {
		def,
		at: facility.at,
		rotation: facility.rotation,
	};
	Ok(placement
		.ports()
		.enumerate()
		.filter(|(_, port)| port.flow == flow && port.layer == Layer::Pipe)
		.map(|(index, _)| index)
		.collect())
}

pub(crate) fn heading(from: Tile, to: Tile) -> Side {
	match (to.x - from.x, to.y - from.y) {
		(0, -1) => Side::North,
		(1, 0) => Side::East,
		(0, 1) => Side::South,
		_ => Side::West,
	}
}
