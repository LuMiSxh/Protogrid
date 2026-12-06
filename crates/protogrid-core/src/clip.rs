// SPDX-License-Identifier: MPL-2.0
//! Copy and paste of a set of facilities with the conduits and underground pairs between them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::catalog::{Catalog, Flow, Layer};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::geometry::{Placement, Rect, Tile};
use crate::model::{
	Blueprint, Comment, CommentId, Conduit, ConduitEnd, ConduitId, Facility, FacilityId, PortRef, Sheet,
	SheetId, Underground,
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

/// A free end of a paste that would wire to a port already on the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteConnection {
	/// Index into [`Clip::conduits`].
	pub conduit: usize,
	pub end: ConduitEnd,
	pub port: PortRef,
	/// The tile outside the port, where the run ends.
	pub tile: Tile,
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
	/// The free ends of the clip that a paste at `(dx, dy)` would wire to a port already on `sheet`:
	/// a free start finds an output, a free end an input, on the same layer and the same outside tile.
	/// A port an existing run uses stays out, and an ambiguous tile stays free.
	pub fn connections(&self, sheet: &Sheet, catalog: &Catalog, dx: i32, dy: i32) -> Vec<PasteConnection> {
		let ports: Vec<(PortRef, crate::geometry::PortPlacement)> = sheet
			.facilities
			.iter()
			.filter_map(|(&facility, placed)| {
				let def = catalog.building(&placed.building)?;
				let placement = Placement {
					def,
					at: placed.at,
					rotation: placed.rotation,
				};
				Some(
					placement
						.ports()
						.enumerate()
						.map(|(port, placement)| (PortRef { facility, port }, placement))
						.collect::<Vec<_>>(),
				)
			})
			.flatten()
			.collect();
		let mut taken: BTreeSet<PortRef> = sheet.conduits.values().flat_map(Conduit::ports).collect();
		let mut found = Vec::new();
		for (index, conduit) in self.conduits.iter().enumerate() {
			let path = conduit.path.shifted(dx, dy);
			let tiles = path.tiles();
			for (end, port, flow, tile) in [
				(ConduitEnd::From, conduit.from, Flow::Output, tiles.first()),
				(ConduitEnd::To, conduit.to, Flow::Input, tiles.last()),
			] {
				if port.is_some() {
					continue;
				}
				let Some(&tile) = tile else {
					continue;
				};
				let mut candidates = ports
					.iter()
					.filter(|(port, placement)| {
						placement.layer == conduit.layer
							&& placement.flow == flow
							&& placement.outside() == tile
							&& !taken.contains(port)
					})
					.map(|&(port, _)| port);
				let Some(port) = candidates.next() else {
					continue;
				};
				if candidates.next().is_some() {
					continue;
				}
				taken.insert(port);
				found.push(PasteConnection {
					conduit: index,
					end,
					port,
					tile,
				});
			}
		}
		found
	}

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
	/// when its facility is copied too; a conduit whose two ends are both on copied facilities comes
	/// along unasked, while one with a free end or a building left behind stays behind.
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
		// A run between two copied facilities comes along unasked. A run with a free end or an end on a
		// facility left behind stays behind: copying a machine must not drag a stub or a long line from
		// somewhere the user did not select.
		let on_copied = |port: PortRef| index.contains_key(&port.facility);
		let attached = sheet.conduits.iter().filter(|(id, c)| {
			!lines.contains(id) && c.from.is_some_and(on_copied) && c.to.is_some_and(on_copied)
		});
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
		let tiles = stretches(sheet, parts, &whole_runs, &index);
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

	/// Adds a sheet named `name` holding a copy of `source` with fresh ids, through the same clip a
	/// copy and paste uses.
	pub(crate) fn duplicate_sheet(
		&mut self,
		catalog: &Catalog,
		source: SheetId,
		name: &str,
	) -> Result<Outcome> {
		let original = self.sheet(source).ok_or(Error::UnknownSheet(source))?;
		let ids: Vec<FacilityId> = original.facilities.keys().copied().collect();
		let parts: Vec<ConduitPart> = original
			.conduits
			.keys()
			.map(|&id| ConduitPart::Line(id))
			.collect();
		let comments: Vec<Comment> = original.comments.values().cloned().collect();
		let mut copy = Sheet::new(name.to_owned(), original.w, original.h);
		copy.margin = original.margin;
		copy.depot = original.depot;
		let clip = self.copy_parts(&ids, &parts)?;
		let id = SheetId(self.alloc());
		self.sheets.insert(id, copy);
		let mut outcome = self.paste(catalog, id, 0, 0, &clip)?;
		outcome.sheets.push(id);
		outcome.comments = self.add_comments(id, comments, 0, 0)?;
		Ok(outcome)
	}

	/// Pastes what lies inside `area` of `from` onto `to`, shifted by `(dx, dy)`: facilities with their
	/// whole footprint inside, the runs between them and the runs lying wholly inside, and the comments inside.
	pub(crate) fn copy_area(
		&mut self,
		catalog: &Catalog,
		from: SheetId,
		area: Rect,
		to: SheetId,
		dx: i32,
		dy: i32,
	) -> Result<Outcome> {
		let source = self.sheet(from).ok_or(Error::UnknownSheet(from))?;
		let ids: Vec<FacilityId> = source
			.facilities
			.iter()
			.filter(|(_, facility)| {
				catalog.building(&facility.building).is_some_and(|def| {
					area.contains_rect(
						Placement {
							def,
							at: facility.at,
							rotation: facility.rotation,
						}
						.footprint(),
					)
				})
			})
			.map(|(&id, _)| id)
			.collect();
		let parts: Vec<ConduitPart> = source
			.conduits
			.iter()
			.filter(|(_, conduit)| conduit.path.tiles().iter().all(|&tile| area.contains(tile)))
			.map(|(&id, _)| ConduitPart::Line(id))
			.collect();
		let comments: Vec<Comment> = source
			.comments
			.values()
			.filter(|comment| area.contains(comment.at))
			.cloned()
			.collect();
		let clip = self.copy_parts(&ids, &parts)?;
		let mut outcome = self.paste(catalog, to, dx, dy, &clip)?;
		outcome.comments = self.add_comments(to, comments, dx, dy)?;
		Ok(outcome)
	}

	fn add_comments(
		&mut self,
		sheet: SheetId,
		comments: Vec<Comment>,
		dx: i32,
		dy: i32,
	) -> Result<Vec<CommentId>> {
		let ids: Vec<CommentId> = comments.iter().map(|_| CommentId(self.alloc())).collect();
		let target = self.sheet_mut(sheet)?;
		for (&id, comment) in ids.iter().zip(comments) {
			target.comments.insert(
				id,
				Comment {
					at: comment.at.shifted(dx, dy),
					..comment
				},
			);
		}
		Ok(ids)
	}

	/// Inserts `clip` shifted by `(dx, dy)` with fresh ids. Free ends that land on an existing port's
	/// outside tile are wired to it.
	pub(crate) fn paste(
		&mut self,
		catalog: &Catalog,
		sheet: SheetId,
		dx: i32,
		dy: i32,
		clip: &Clip,
	) -> Result<Outcome> {
		self.sheet_mut(sheet)?;
		let connections = clip.connections(&self.sheets[&sheet], catalog, dx, dy);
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
		for (index, (&id, c)) in conduit_ids.iter().zip(&clip.conduits).enumerate() {
			let path = c.path.shifted(dx, dy);
			let connection = |end: ConduitEnd| {
				connections
					.iter()
					.find(|connection| connection.conduit == index && connection.end == end)
					.map(|connection| connection.port)
			};
			conduits.push((
				id,
				Conduit {
					layer: c.layer,
					from: resolve(c.from)?.or_else(|| connection(ConduitEnd::From)),
					to: resolve(c.to)?.or_else(|| connection(ConduitEnd::To)),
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
/// A stretch that still reaches an end of the original run keeps that end's port when its facility is
/// copied; runs in `whole` already come along entire, so their tiles are not copied again.
fn stretches(
	sheet: &Sheet,
	parts: &[ConduitPart],
	whole: &BTreeSet<ConduitId>,
	index: &HashMap<FacilityId, usize>,
) -> Vec<ClipConduit> {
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
		let path = conduit.path.tiles();
		let (first, last) = (path.first(), path.last());
		let clip_port = |port: Option<PortRef>| -> Option<ClipPort> {
			let port = port?;
			index.get(&port.facility).map(|&facility| ClipPort {
				facility,
				port: port.port,
			})
		};
		let mut stretch: Vec<Tile> = Vec::new();
		for &tile in path {
			if selected.contains(&tile) {
				stretch.push(tile);
			} else {
				stretches.extend(stretch_run(
					conduit,
					first,
					last,
					&clip_port,
					std::mem::take(&mut stretch),
				));
			}
		}
		stretches.extend(stretch_run(conduit, first, last, &clip_port, stretch));
	}
	stretches
}

/// Tiles of one layer as a run, wired at an end that still reaches the original port when that
/// port's facility is copied and free elsewhere.
fn stretch_run(
	conduit: &Conduit,
	first: Option<&Tile>,
	last: Option<&Tile>,
	clip_port: &impl Fn(Option<PortRef>) -> Option<ClipPort>,
	tiles: Vec<Tile>,
) -> Option<ClipConduit> {
	if tiles.is_empty() {
		return None;
	}
	Some(ClipConduit {
		layer: conduit.layer,
		from: (tiles.first() == first)
			.then(|| clip_port(conduit.from))
			.flatten(),
		to: (tiles.last() == last).then(|| clip_port(conduit.to)).flatten(),
		path: TilePath::new(tiles).expect("a stretch of a conduit path stays a path"),
	})
}

/// Ids in a set, ignoring order and duplicates.
pub(crate) fn id_set<T: Copy + Ord>(ids: &[T]) -> BTreeSet<T> {
	ids.iter().copied().collect()
}
