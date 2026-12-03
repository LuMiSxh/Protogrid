// SPDX-License-Identifier: MPL-2.0
//! Copy and paste of a set of facilities with the conduits and underground pairs between them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::catalog::{Catalog, Layer};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::geometry::{Placement, Rect, Tile};
use crate::model::{
	Blueprint, Conduit, ConduitId, Facility, FacilityId, PortRef, Sheet, SheetId, Underground,
};
use crate::op::Outcome;
use crate::path::TilePath;

/// A port of the clip facility at index `facility` of [`Clip::facilities`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipPort {
	pub facility: usize,
	pub port: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipConduit {
	pub layer: Layer,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub from: Option<ClipPort>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub to: Option<ClipPort>,
	pub path: TilePath,
}

/// What of a conduit a copy takes: all of it, or the one tile of it that was selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConduitPart {
	Line(ConduitId),
	Tile(ConduitId, Tile),
}

impl ConduitPart {
	fn conduit(self) -> ConduitId {
		match self {
			Self::Line(id) | Self::Tile(id, _) => id,
		}
	}
}

/// An underground pair of a clip, with both ends on the clip's facilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipUnderground {
	pub inlet: ClipPort,
	pub outlet: ClipPort,
}

/// Facilities with the conduits and underground pairs whose ends are among them, positioned as copied.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Clip {
	pub facilities: Vec<Facility>,
	pub conduits: Vec<ClipConduit>,
	#[serde(default)]
	pub undergrounds: Vec<ClipUnderground>,
	/// Source rates of the copied facilities, by index into `facilities`.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub sources: BTreeMap<usize, f64>,
	/// Primed starts of the copied machines, by index into `facilities`.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub primes: BTreeMap<usize, crate::sim::Prime>,
}

impl Clip {
	/// The clip turned `turns` quarter turns clockwise about the centre of its facilities, so a paste
	/// ghost can follow the pointer the way a placed building does.
	pub fn rotated(&self, catalog: &Catalog, turns: u8) -> Clip {
		(0..turns % 4).fold(self.clone(), |clip, _| clip.turned_once(catalog))
	}

	fn turned_once(&self, catalog: &Catalog) -> Clip {
		let Some(bounds) = self.bounds(catalog) else {
			return self.clone();
		};
		let (bx, by, bh) = (bounds.min.x, bounds.min.y, bounds.h);
		let map = |tile: Tile| Tile::new(bx + bh - 1 - (tile.y - by), by + (tile.x - bx));
		let facilities: Option<Vec<Facility>> = self
			.facilities
			.iter()
			.map(|facility| {
				let def = catalog.building(&facility.building)?;
				let footprint = Placement {
					def,
					at: facility.at,
					rotation: facility.rotation,
				}
				.footprint();
				Some(Facility {
					at: Tile::new(
						bx + bh - (facility.at.y - by) - footprint.h,
						by + (facility.at.x - bx),
					),
					rotation: facility.rotation.turned(1),
					..facility.clone()
				})
			})
			.collect();
		let Some(facilities) = facilities else {
			return self.clone();
		};
		Clip {
			facilities,
			conduits: self
				.conduits
				.iter()
				.map(|conduit| ClipConduit {
					path: TilePath::new(conduit.path.tiles().iter().map(|&tile| map(tile)).collect())
						.expect("a quarter turn keeps a path adjacent and distinct"),
					..conduit.clone()
				})
				.collect(),
			undergrounds: self.undergrounds.clone(),
			sources: self.sources.clone(),
			primes: self.primes.clone(),
		}
	}

	/// The box that holds every facility footprint, or `None` when one of them is not in the catalog.
	fn bounds(&self, catalog: &Catalog) -> Option<Rect> {
		let rects: Vec<Rect> = self
			.facilities
			.iter()
			.map(|facility| {
				let def = catalog.building(&facility.building)?;
				Some(
					Placement {
						def,
						at: facility.at,
						rotation: facility.rotation,
					}
					.footprint(),
				)
			})
			.collect::<Option<_>>()?;
		let x0 = rects.iter().map(|rect| rect.min.x).min()?;
		let y0 = rects.iter().map(|rect| rect.min.y).min()?;
		let x1 = rects.iter().map(|rect| rect.min.x + rect.w).max()?;
		let y1 = rects.iter().map(|rect| rect.min.y + rect.h).max()?;
		Some(Rect {
			min: Tile::new(x0, y0),
			w: x1 - x0,
			h: y1 - y0,
		})
	}
}

impl Blueprint {
	/// Copies `ids`, which must all lie on one sheet.
	pub fn copy(&self, ids: &[FacilityId]) -> Result<Clip> {
		self.copy_parts(ids, &[])
	}

	/// Copies `ids` and `parts`, which must all lie on one sheet. A conduit among `parts` keeps a port only
	/// when its facility is copied too; a conduit whose ports are all among `ids` comes along unasked.
	pub fn copy_parts(&self, ids: &[FacilityId], parts: &[ConduitPart]) -> Result<Clip> {
		let anchor = match (ids.first(), parts.first()) {
			(Some(&facility), _) => self.sheet_of(facility)?,
			(None, Some(part)) => self.sheet_of_conduit(part.conduit())?,
			(None, None) => return Ok(Clip::default()),
		};
		let sheet = &self.sheets[&anchor];
		for part in parts {
			if !sheet.conduits.contains_key(&part.conduit()) {
				self.sheet_of_conduit(part.conduit())?;
				return Err(Error::MixedSheets);
			}
		}
		let mut order: Vec<FacilityId> = Vec::new();
		for &id in ids {
			if !sheet.facilities.contains_key(&id) {
				self.sheet_of(id)?;
				return Err(Error::MixedSheets);
			}
			if !order.contains(&id) {
				order.push(id);
			}
		}
		let index: HashMap<FacilityId, usize> = order.iter().enumerate().map(|(i, &id)| (id, i)).collect();
		let clip_port = |port: PortRef| ClipPort {
			facility: index[&port.facility],
			port: port.port,
		};
		let clip_end = |port: Option<PortRef>| {
			let port = port.filter(|port| index.contains_key(&port.facility))?;
			Some(clip_port(port))
		};
		let whole = |c: &Conduit| ClipConduit {
			layer: c.layer,
			from: clip_end(c.from),
			to: clip_end(c.to),
			path: c.path.clone(),
		};
		let lines: BTreeSet<ConduitId> = parts
			.iter()
			.filter(|part| matches!(part, ConduitPart::Line(_)))
			.map(|part| part.conduit())
			.collect();
		// A run with a port on a copied facility comes along unasked, wired at that end and free at the
		// other when its other facility stays behind.
		let attached = sheet
			.conduits
			.iter()
			.filter(|(id, c)| !lines.contains(id) && c.ports().any(|p| index.contains_key(&p.facility)));
		// A run that comes along whole must not also come along as separate free tiles of its own.
		let whole_runs: BTreeSet<ConduitId> = attached
			.clone()
			.map(|(id, _)| *id)
			.chain(lines.iter().copied())
			.collect();
		let selected = parts.iter().filter_map(|part| match *part {
			ConduitPart::Line(id) => sheet.conduits.get_key_value(&id),
			ConduitPart::Tile(..) => None,
		});
		let tiles = stretches(sheet, parts, &whole_runs);
		Ok(Clip {
			facilities: order.iter().map(|id| sheet.facilities[id].clone()).collect(),
			conduits: attached
				.chain(selected)
				.map(|(_, c)| whole(c))
				.chain(tiles)
				.collect(),
			undergrounds: sheet
				.undergrounds
				.iter()
				.filter(|pair| {
					index.contains_key(&pair.inlet.facility) && index.contains_key(&pair.outlet.facility)
				})
				.map(|pair| ClipUnderground {
					inlet: clip_port(pair.inlet),
					outlet: clip_port(pair.outlet),
				})
				.collect(),
			sources: order
				.iter()
				.enumerate()
				.filter_map(|(at, id)| Some((at, *self.scenario.sources.get(id)?)))
				.collect(),
			primes: order
				.iter()
				.enumerate()
				.filter_map(|(at, id)| Some((at, self.scenario.primes.get(id)?.clone())))
				.collect(),
		})
	}

	/// Inserts `clip` shifted by `(dx, dy)` with fresh ids.
	pub(crate) fn paste(&mut self, sheet: SheetId, dx: i32, dy: i32, clip: &Clip) -> Result<Outcome> {
		self.sheet_mut(sheet)?;
		let facility_ids: Vec<FacilityId> =
			clip.facilities.iter().map(|_| FacilityId(self.alloc())).collect();
		let conduit_ids: Vec<ConduitId> = clip.conduits.iter().map(|_| ConduitId(self.alloc())).collect();
		let resolve = |port: Option<ClipPort>| {
			let Some(port) = port else {
				return Ok(None);
			};
			facility_ids
				.get(port.facility)
				.map(|&facility| {
					Some(PortRef {
						facility,
						port: port.port,
					})
				})
				.ok_or(Error::UnknownClipFacility(port.facility))
		};
		let mut conduits = Vec::new();
		for (&id, c) in conduit_ids.iter().zip(&clip.conduits) {
			let path = c.path.shifted(dx, dy);
			conduits.push((
				id,
				Conduit {
					layer: c.layer,
					from: resolve(c.from)?,
					to: resolve(c.to)?,
					path,
				},
			));
		}
		let undergrounds = clip
			.undergrounds
			.iter()
			.map(|pair| -> Result<Underground> {
				Ok(Underground {
					inlet: resolve(Some(pair.inlet))?
						.ok_or(Error::UnknownClipFacility(pair.inlet.facility))?,
					outlet: resolve(Some(pair.outlet))?
						.ok_or(Error::UnknownClipFacility(pair.outlet.facility))?,
				})
			})
			.collect::<Result<Vec<_>>>()?;
		let target = self.sheet_mut(sheet)?;
		for (&id, facility) in facility_ids.iter().zip(&clip.facilities) {
			let at = facility.at.shifted(dx, dy);
			target.facilities.insert(
				id,
				Facility {
					at,
					..facility.clone()
				},
			);
		}
		for (&at, &rate) in &clip.sources {
			let facility = *facility_ids.get(at).ok_or(Error::UnknownClipFacility(at))?;
			self.scenario.sources.insert(facility, rate);
		}
		for (&at, prime) in &clip.primes {
			let facility = *facility_ids.get(at).ok_or(Error::UnknownClipFacility(at))?;
			self.scenario.primes.insert(facility, prime.clone());
		}
		let target = self.sheet_mut(sheet)?;
		target.conduits.extend(conduits);
		target.undergrounds.extend(undergrounds);
		Ok(Outcome {
			facilities: facility_ids,
			conduits: conduit_ids,
			..Outcome::default()
		})
	}
}

/// The selected tiles of each run as stretches in flow order: neighbours of one run stay one
/// conduit, so moving or copying them keeps a belt or pipe to draw instead of loose single tiles.
/// Runs in `whole` already come along entire, so their tiles are not copied again.
fn stretches(sheet: &Sheet, parts: &[ConduitPart], whole: &BTreeSet<ConduitId>) -> Vec<ClipConduit> {
	let mut chosen: BTreeMap<ConduitId, BTreeSet<Tile>> = BTreeMap::new();
	for part in parts {
		if let ConduitPart::Tile(id, tile) = *part
			&& !whole.contains(&id)
		{
			chosen.entry(id).or_default().insert(tile);
		}
	}
	let mut stretches = Vec::new();
	for (id, selected) in chosen {
		let Some(conduit) = sheet.conduits.get(&id) else {
			continue;
		};
		let mut stretch: Vec<Tile> = Vec::new();
		for &tile in conduit.path.tiles() {
			if selected.contains(&tile) {
				stretch.push(tile);
			} else {
				stretches.extend(free_run(conduit.layer, std::mem::take(&mut stretch)));
			}
		}
		stretches.extend(free_run(conduit.layer, stretch));
	}
	stretches
}

/// Tiles of one layer as a run with both ends free, which is how a copied part loses its ports.
fn free_run(layer: Layer, tiles: Vec<Tile>) -> Option<ClipConduit> {
	if tiles.is_empty() {
		return None;
	}
	Some(ClipConduit {
		layer,
		from: None,
		to: None,
		path: TilePath::new(tiles).expect("a stretch of a conduit path stays a path"),
	})
}

/// Ids in a set, ignoring order and duplicates.
pub(crate) fn id_set(ids: &[FacilityId]) -> BTreeSet<FacilityId> {
	ids.iter().copied().collect()
}
