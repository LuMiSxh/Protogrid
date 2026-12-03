// SPDX-License-Identifier: MPL-2.0
//! Edits of a single conduit that do not route: drawing a free run, extending an open end and
//! cutting tiles out of a run.

use std::collections::HashSet;

use crate::catalog::{BuildingDef, BuildingId, Catalog, Flow, Layer};
use crate::error::{Error, Result};
use crate::geometry::{Placement, Rotation, Tile};
use crate::model::{
	Blueprint, Conduit, ConduitEnd, ConduitId, Facility, FacilityId, PortRef, Settings, SheetId,
};
use crate::op::Outcome;
use crate::path::TilePath;

/// A stretch of a cut conduit's path, and whether it still holds the original first and last tile.
struct Run {
	tiles: Vec<Tile>,
	has_first: bool,
	has_last: bool,
}

/// The stretches of `path` left after removing `cut`, in flow order.
fn runs_without(path: &TilePath, cut: &HashSet<Tile>) -> Vec<Run> {
	let tiles = path.tiles();
	let last = tiles.len() - 1;
	let mut runs: Vec<Run> = Vec::new();
	let mut open = false;
	for (index, &tile) in tiles.iter().enumerate() {
		if cut.contains(&tile) {
			open = false;
			continue;
		}
		if open && let Some(run) = runs.last_mut() {
			run.tiles.push(tile);
		} else {
			runs.push(Run {
				tiles: vec![tile],
				has_first: index == 0,
				has_last: false,
			});
			open = true;
		}
		if index == last
			&& let Some(run) = runs.last_mut()
		{
			run.has_last = true;
		}
	}
	runs
}

impl Blueprint {
	pub(crate) fn draw(&mut self, sheet: SheetId, conduit: Conduit) -> Result<Outcome> {
		let id = ConduitId(self.alloc());
		self.sheet_mut(sheet)?.conduits.insert(id, conduit);
		Ok(Outcome {
			conduits: vec![id],
			..Outcome::default()
		})
	}

	/// Appends `tiles` beyond the open `end` of a conduit, in the order the pointer travelled away
	/// from it, and attaches `port` there when given.
	pub(crate) fn extend(
		&mut self,
		id: ConduitId,
		end: ConduitEnd,
		tiles: &[Tile],
		port: Option<PortRef>,
	) -> Result<()> {
		let conduit = self.conduit_mut(id)?;
		if conduit.port(end).is_some() {
			return Err(Error::EndOccupied { conduit: id, end });
		}
		let old = conduit.path.tiles().iter().copied();
		let path: Vec<Tile> = match end {
			ConduitEnd::To => old.chain(tiles.iter().copied()).collect(),
			ConduitEnd::From => tiles.iter().rev().copied().chain(old).collect(),
		};
		conduit.path = TilePath::new(path)?;
		match end {
			ConduitEnd::To => conduit.to = port,
			ConduitEnd::From => conduit.from = port,
		}
		Ok(())
	}

	/// Appends the conduit `second` to `first`, which takes its path and its `To` port; `second` is gone.
	pub(crate) fn join(&mut self, first: ConduitId, second: ConduitId) -> Result<()> {
		if first == second {
			return Err(Error::SelfJoin(first));
		}
		let sheet = self.sheet_of_conduit(first)?;
		let conduits = &mut self.sheet_mut(sheet)?.conduits;
		let tail = conduits.remove(&second).ok_or(Error::UnknownConduit(second))?;
		let head = conduits.get_mut(&first).ok_or(Error::UnknownConduit(first))?;
		if head.layer != tail.layer {
			return Err(Error::JoinLayers { first, second });
		}
		if head.to.is_some() {
			return Err(Error::EndOccupied {
				conduit: first,
				end: ConduitEnd::To,
			});
		}
		if tail.from.is_some() {
			return Err(Error::EndOccupied {
				conduit: second,
				end: ConduitEnd::From,
			});
		}
		let tiles = head
			.path
			.tiles()
			.iter()
			.chain(tail.path.tiles())
			.copied()
			.collect();
		head.path = TilePath::new(tiles)?;
		head.to = tail.to;
		Ok(())
	}

	/// Removes `tiles` from a conduit. The stretches left are conduits of their own: the first keeps the
	/// id, and each keeps a port only while it still holds the tile beside it.
	pub(crate) fn cut_tiles(&mut self, id: ConduitId, tiles: &[Tile]) -> Result<Outcome> {
		let sheet = self.sheet_of_conduit(id)?;
		let conduit = self
			.sheet_mut(sheet)?
			.conduits
			.remove(&id)
			.ok_or(Error::UnknownConduit(id))?;
		let cut: HashSet<Tile> = tiles.iter().copied().collect();
		if let Some(&tile) = cut.iter().find(|tile| !conduit.path.tiles().contains(tile)) {
			return Err(Error::NotOnConduit { conduit: id, tile });
		}
		let mut outcome = Outcome::default();
		for (index, run) in runs_without(&conduit.path, &cut).into_iter().enumerate() {
			let piece = Conduit {
				layer: conduit.layer,
				from: conduit.from.filter(|_| run.has_first),
				to: conduit.to.filter(|_| run.has_last),
				path: TilePath::new(run.tiles)?,
			};
			let piece_id = if index == 0 { id } else { ConduitId(self.alloc()) };
			if index > 0 {
				outcome.conduits.push(piece_id);
			}
			self.sheet_mut(sheet)?.conduits.insert(piece_id, piece);
		}
		Ok(outcome)
	}

	/// Places `building` over a conduit, cuts out the tiles it covers and joins each remaining half to the
	/// port of the unit that sits beside its end. The rotation asked for is kept unless another turns more
	/// ports onto the flow; a half whose end meets no port keeps a free end.
	pub(crate) fn insert_unit(
		&mut self,
		catalog: &Catalog,
		id: ConduitId,
		building: &BuildingId,
		at: Tile,
		rotation: Rotation,
	) -> Result<Outcome> {
		let def = catalog
			.building(building)
			.ok_or_else(|| Error::UnknownBuilding(building.clone()))?;
		let sheet = self.sheet_of_conduit(id)?;
		let conduit = self
			.sheet_mut(sheet)?
			.conduits
			.get(&id)
			.ok_or(Error::UnknownConduit(id))?;
		let layer = conduit.layer;
		let fit = Placement { def, at, rotation }
			.ports()
			.any(|port| port.layer == layer)
			.then(|| best_fit(def, at, rotation, layer, conduit.path.tiles()))
			.ok_or_else(|| Error::NotInsertable {
				conduit: id,
				building: building.clone(),
			})?;
		let Some(Fit {
			rotation, covered, ..
		}) = fit
		else {
			return Err(Error::NotOnConduit {
				conduit: id,
				tile: at,
			});
		};
		let placement = Placement { def, at, rotation };
		let unit = FacilityId(self.alloc());
		self.sheet_mut(sheet)?.facilities.insert(
			unit,
			Facility {
				building: building.clone(),
				at,
				rotation,
				recipe: None,
				extra_recipes: Vec::new(),
				settings: Settings::default(),
			},
		);
		let mut outcome = self.cut_tiles(id, &covered)?;
		let halves: Vec<ConduitId> = std::iter::once(id)
			.chain(outcome.conduits.iter().copied())
			.collect();
		let ports: Vec<_> = placement.ports().collect();
		for half in halves {
			let Some(conduit) = self.sheet_mut(sheet)?.conduits.get_mut(&half) else {
				continue;
			};
			let beside = |flow: Flow, tile: Tile| {
				ports
					.iter()
					.position(|port| {
						port.flow == flow && port.layer == conduit.layer && port.outside() == tile
					})
					.map(|port| PortRef { facility: unit, port })
			};
			if conduit.to.is_none() {
				conduit.to = beside(Flow::Input, conduit.path.last());
			}
			if conduit.from.is_none() {
				conduit.from = beside(Flow::Output, conduit.path.first());
			}
		}
		outcome.facilities.push(unit);
		Ok(outcome)
	}

	pub(crate) fn sheet_of_conduit(&self, id: ConduitId) -> Result<SheetId> {
		self.sheets
			.iter()
			.find_map(|(&sheet, s)| s.conduits.contains_key(&id).then_some(sheet))
			.ok_or(Error::UnknownConduit(id))
	}

	fn conduit_mut(&mut self, id: ConduitId) -> Result<&mut Conduit> {
		self.sheets
			.values_mut()
			.find_map(|sheet| sheet.conduits.get_mut(&id))
			.ok_or(Error::UnknownConduit(id))
	}
}

/// A rotation of a unit over a conduit: the path tiles under it and how many of its ports line up with
/// the flow beside them.
struct Fit {
	rotation: Rotation,
	covered: Vec<Tile>,
	joined: usize,
}

/// The fit of `def` at `at` with the most joined ports, trying `first` before the other rotations; `None`
/// when no rotation covers a tile of the path.
fn best_fit(def: &BuildingDef, at: Tile, first: Rotation, layer: Layer, path: &[Tile]) -> Option<Fit> {
	let others = Rotation::ALL.into_iter().filter(|&r| r != first);
	std::iter::once(first)
		.chain(others)
		.filter_map(|rotation| {
			let placement = Placement { def, at, rotation };
			let footprint = placement.footprint();
			let covered: Vec<Tile> = path
				.iter()
				.copied()
				.filter(|tile| footprint.tiles().any(|inside| inside == *tile))
				.collect();
			(!covered.is_empty()).then(|| Fit {
				rotation,
				joined: joined_ports(&placement, layer, path, &covered),
				covered,
			})
		})
		.reduce(|best, next| if next.joined > best.joined { next } else { best })
}

/// The ports that meet the path where it enters `covered` (an input beside the tile before it) or leaves
/// it (an output beside the tile after it).
fn joined_ports(placement: &Placement, layer: Layer, path: &[Tile], covered: &[Tile]) -> usize {
	let ports: Vec<_> = placement.ports().filter(|port| port.layer == layer).collect();
	let meets = |flow: Flow, tile: Tile| {
		ports
			.iter()
			.filter(|port| port.flow == flow && port.outside() == tile)
			.count()
	};
	path.windows(2)
		.map(
			|pair| match (covered.contains(&pair[0]), covered.contains(&pair[1])) {
				(false, true) => meets(Flow::Input, pair[0]),
				(true, false) => meets(Flow::Output, pair[1]),
				_ => 0,
			},
		)
		.sum()
}
