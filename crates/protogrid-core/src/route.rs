// SPDX-License-Identifier: MPL-2.0
//! Port validation and Manhattan routing for belts and pipes.
//!
//! The router is A* over (tile, heading) states: a step costs [`STEP`], a turn one more [`TURN`], so
//! the shortest route wins and, among those, the one with the fewest bends. Ties break on tile order
//! and then on the heading order north, east, south, west, so the same blueprint always yields the
//! same path. The search stays within [`MARGIN`] tiles of the start and goal, which keeps a walled-in
//! goal from flooding the whole sheet.
//!
//! A route may cross the other layer freely and run straight through a same-layer bridge on an axis
//! no conduit uses yet; such a jump over one or more bridges counts one step per tile.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::catalog::{Catalog, Flow, Layer, Side};
use crate::error::{Error, Result};
use crate::geometry::{Placement, Rect, Rotation, Tile};
use crate::model::{Blueprint, ConduitEnd, ConduitId, PortRef, Sheet, SheetId};
use crate::op::Op;
use crate::path::TilePath;
use crate::support::{Overlap, heading, overlap};

const STEP: u32 = 8;
const TURN: u32 = 1;
const MARGIN: i32 = 24;
/// The heading of a path start that has no port behind it, so its first step costs no turn.
const FREE_HEADING: usize = 4;
const HEADINGS: [Side; 4] = Side::ALL;

/// A validated, routed link from an output port to an input port; [`Op::Connect`] commits it.
#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
	pub layer: Layer,
	pub from: PortRef,
	pub to: PortRef,
	pub path: TilePath,
	/// The bridges that go on the same-layer conduits the path crosses, placed before the link.
	pub bridges: Vec<Op>,
}

impl From<Connection> for Op {
	fn from(connection: Connection) -> Self {
		let connect = Self::Connect {
			layer: connection.layer,
			from: connection.from,
			to: connection.to,
			path: connection.path,
		};
		if connection.bridges.is_empty() {
			return connect;
		}
		let mut ops = connection.bridges;
		ops.push(connect);
		Self::Batch { ops }
	}
}

impl Blueprint {
	/// Links two ports, given in either order, with the shortest route; a crossing of a same-layer
	/// conduit gets a bridge. The ports must share a layer, have opposite flow and be unused.
	pub fn connection(&self, catalog: &Catalog, a: PortRef, b: PortRef) -> Result<Connection> {
		self.connection_via(catalog, a, b, &[], None)
	}

	/// Like [`Self::connection`], but the route passes through `waypoints` in flow order, each leg the
	/// shortest that reuses no tile of an earlier one. A route of more than `max_length` tiles is
	/// refused with [`Error::RouteTooLong`].
	pub fn connection_via(
		&self,
		catalog: &Catalog,
		a: PortRef,
		b: PortRef,
		waypoints: &[Tile],
		max_length: Option<u32>,
	) -> Result<Connection> {
		let sheet_id = self.sheet_of(a.facility)?;
		if self.sheet_of(b.facility)? != sheet_id {
			return Err(Error::MixedSheets);
		}
		let sheet = self.sheet(sheet_id).ok_or(Error::UnknownSheet(sheet_id))?;
		let (pa, pb) = (sheet.resolve_port(catalog, a)?, sheet.resolve_port(catalog, b)?);
		if pa.layer != pb.layer {
			return Err(Error::LayerMismatch { first: a, second: b });
		}
		let ((from, out), (to, inp)) = match (pa.flow, pb.flow) {
			(Flow::Output, Flow::Input) => ((a, pa), (b, pb)),
			(Flow::Input, Flow::Output) => ((b, pb), (a, pa)),
			_ => return Err(Error::SameFlow { first: a, second: b }),
		};
		sheet.require_unused(from)?;
		sheet.require_unused(to)?;
		let path = sheet.route_via(
			catalog,
			out.layer,
			out.outside(),
			Some(out.side),
			waypoints,
			inp.outside(),
		)?;
		let length = u32::try_from(path.tiles().len()).unwrap_or(u32::MAX);
		if let Some(max) = max_length.filter(|&max| length > max) {
			return Err(Error::RouteTooLong {
				from: path.first(),
				to: path.last(),
				length,
				max,
			});
		}
		let bridges = self.bridge_ops(catalog, sheet_id, out.layer, path.tiles())?;
		Ok(Connection {
			layer: out.layer,
			from,
			to,
			path,
			bridges,
		})
	}

	/// The route between the tile outside `from` and `goal` in flow order, for previewing a drag that
	/// has not reached a port yet: out of an output port, or into an input port.
	pub fn route_from(&self, catalog: &Catalog, from: PortRef, goal: Tile) -> Result<TilePath> {
		let sheet_id = self.sheet_of(from.facility)?;
		let sheet = self.sheet(sheet_id).ok_or(Error::UnknownSheet(sheet_id))?;
		let port = sheet.resolve_port(catalog, from)?;
		sheet.require_unused(from)?;
		match port.flow {
			Flow::Output => sheet.route(
				catalog,
				port.layer,
				port.outside(),
				Some(port.side),
				goal,
				Leg::bridging(None),
			),
			// Flow order runs from the free end into the port, as in a committed connection.
			Flow::Input => sheet.route(
				catalog,
				port.layer,
				goal,
				None,
				port.outside(),
				Leg::bridging(None),
			),
		}
	}

	/// The route over free ground from `start` to `goal` for a run with no port at either end.
	pub fn route_ground(
		&self,
		catalog: &Catalog,
		sheet_id: SheetId,
		layer: Layer,
		start: Tile,
		goal: Tile,
	) -> Result<TilePath> {
		let sheet = self.sheet(sheet_id).ok_or(Error::UnknownSheet(sheet_id))?;
		sheet.route(catalog, layer, start, None, goal, Leg::bridging(None))
	}

	/// The ops that put a bridge on each tile of `tiles` that lies on a same-layer conduit, to run
	/// before the op that draws `tiles` over them.
	pub fn bridge_ops(
		&self,
		catalog: &Catalog,
		sheet_id: SheetId,
		layer: Layer,
		tiles: &[Tile],
	) -> Result<Vec<Op>> {
		let sheet = self.sheet(sheet_id).ok_or(Error::UnknownSheet(sheet_id))?;
		let building = layer.bridge_building();
		Ok(sheet
			.crossed(catalog, layer, tiles)?
			.into_iter()
			.map(|at| Op::Place {
				sheet: sheet_id,
				building: building.clone(),
				at,
				rotation: Rotation::default(),
				recipe: None,
			})
			.collect())
	}

	/// The tiles that continue a conduit past its open `end` towards `goal`, listed away from that end,
	/// for [`Op::Extend`]. Empty when `goal` is the end tile itself.
	pub fn route_open_end(
		&self,
		catalog: &Catalog,
		id: ConduitId,
		end: ConduitEnd,
		goal: Tile,
	) -> Result<Vec<Tile>> {
		let sheet_id = self.sheet_of_conduit(id)?;
		let sheet = self.sheet(sheet_id).ok_or(Error::UnknownSheet(sheet_id))?;
		let conduit = sheet.conduits.get(&id).ok_or(Error::UnknownConduit(id))?;
		if conduit.port(end).is_some() {
			return Err(Error::EndOccupied { conduit: id, end });
		}
		let tiles = conduit.path.tiles();
		let (tip, inner) = match end {
			ConduitEnd::From => (tiles[0], tiles.get(1)),
			ConduitEnd::To => (conduit.path.last(), tiles.len().checked_sub(2).map(|i| &tiles[i])),
		};
		let heading = inner.map(|&inner| heading(inner, tip));
		let route = sheet.route(
			catalog,
			conduit.layer,
			tip,
			heading,
			goal,
			Leg::bridging(Some(tip)),
		)?;
		Ok(route.tiles()[1..].to_vec())
	}
}

impl Sheet {
	/// The conduit of `layer` that has a free end on `tile`, and which end.
	pub fn open_end_at(&self, layer: Layer, tile: Tile) -> Option<(ConduitId, ConduitEnd)> {
		self.conduits.iter().find_map(|(&id, conduit)| {
			let end = [
				(ConduitEnd::From, conduit.path.first()),
				(ConduitEnd::To, conduit.path.last()),
			]
			.into_iter()
			.find(|&(end, at)| at == tile && conduit.port(end).is_none())?
			.0;
			(conduit.layer == layer).then_some((id, end))
		})
	}

	fn require_unused(&self, port: PortRef) -> Result<()> {
		match self
			.conduits
			.iter()
			.find(|(_, conduit)| conduit.ports().any(|used| used == port))
		{
			Some((&existing, _)) => Err(Error::PortOccupied { port, existing }),
			None => Ok(()),
		}
	}

	/// The route from `start` through each of `waypoints` to `goal`, found leg by leg. A leg may use
	/// neither a tile of the legs before it nor a stop still to come; a waypoint on `start`, on `goal`
	/// or on an earlier waypoint is [`Error::RepeatedWaypoint`].
	fn route_via(
		&self,
		catalog: &Catalog,
		layer: Layer,
		start: Tile,
		heading: Option<Side>,
		waypoints: &[Tile],
		goal: Tile,
	) -> Result<TilePath> {
		let mut seen = HashSet::from([start, goal]);
		if let Some(&repeat) = waypoints.iter().find(|&&waypoint| !seen.insert(waypoint)) {
			return Err(Error::RepeatedWaypoint { tile: repeat });
		}
		let stops: Vec<Tile> = waypoints.iter().copied().chain([goal]).collect();
		let mut tiles = vec![start];
		let mut heading = heading;
		for (index, &stop) in stops.iter().enumerate() {
			let from = tiles[tiles.len() - 1];
			let mut avoid: HashSet<Tile> = tiles[..tiles.len() - 1].iter().copied().collect();
			avoid.extend(stops[index + 1..].iter().copied().filter(|&later| later != stop));
			let leg = Leg { exempt: None, avoid };
			let route = self.route(catalog, layer, from, heading, stop, leg)?;
			tiles.extend_from_slice(&route.tiles()[1..]);
			if let [.., before, last] = tiles[..] {
				heading = Some(self::heading(before, last));
			}
		}
		Ok(TilePath::new(tiles)?)
	}

	fn route(
		&self,
		catalog: &Catalog,
		layer: Layer,
		start: Tile,
		heading: Option<Side>,
		goal: Tile,
		leg: Leg,
	) -> Result<TilePath> {
		let no_route = Error::NoRoute {
			from: start,
			to: goal,
		};
		let bounds = self.search_bounds(start, goal);
		let mut terrain = self.terrain(catalog, layer, bounds)?;
		for tile in &leg.avoid {
			terrain.bridges.remove(tile);
			terrain.crossable.remove(tile);
			terrain.blocked.insert(*tile);
		}
		if let Some(tile) = leg.exempt {
			terrain.blocked.remove(&tile);
		}
		if self.open_end_at(layer, goal).is_some() {
			terrain.blocked.remove(&goal);
		}
		if !terrain.is_free(start) || !terrain.is_free(goal) {
			return Err(no_route);
		}
		let first = heading
			.and_then(|heading| HEADINGS.iter().position(|&side| side == heading))
			.unwrap_or(FREE_HEADING);
		let corners = search(&terrain, start, first, goal).ok_or(no_route)?;
		Ok(TilePath::new(fill_jumps(&corners))?)
	}

	fn search_bounds(&self, start: Tile, goal: Tile) -> Rect {
		let min = Tile::new(
			(start.x.min(goal.x) - MARGIN).max(0),
			(start.y.min(goal.y) - MARGIN).max(0),
		);
		let max = Tile::new(
			(start.x.max(goal.x) + MARGIN).min(i32::from(self.w) - 1),
			(start.y.max(goal.y) + MARGIN).min(i32::from(self.h) - 1),
		);
		Rect {
			min,
			w: max.x - min.x + 1,
			h: max.y - min.y + 1,
		}
	}

	/// What a conduit of `layer` can use inside `bounds`: footprints and same-layer conduits block,
	/// bridges can be crossed straight, and the other layer's conduits and support units do not matter.
	/// A conduit tile inside an array area is no crossing, as the area must stay free of facilities.
	fn terrain(&self, catalog: &Catalog, layer: Layer, bounds: Rect) -> Result<Terrain> {
		let mut terrain = Terrain {
			bounds,
			blocked: HashSet::new(),
			bridges: HashSet::new(),
			crossable: HashMap::new(),
		};
		for facility in self.facilities.values() {
			let def = catalog
				.building(&facility.building)
				.ok_or_else(|| Error::UnknownBuilding(facility.building.clone()))?;
			let footprint = Placement {
				def,
				at: facility.at,
				rotation: facility.rotation,
			}
			.footprint();
			match overlap(def, layer) {
				Overlap::Free => {}
				Overlap::Blocked => terrain.blocked.extend(footprint.tiles()),
				Overlap::Bridge => terrain.bridges.extend(footprint.tiles()),
			}
		}
		let arrays = crate::formation::areas(self, catalog);
		for conduit in self.conduits.values().filter(|conduit| conduit.layer == layer) {
			for (index, &tile) in conduit.path.tiles().iter().enumerate() {
				if terrain.bridges.contains(&tile) || terrain.blocked.contains(&tile) {
					continue;
				}
				let in_array = arrays.iter().any(|area| contains(area.rect, tile));
				match straight_axis(&conduit.path, index).filter(|_| !in_array) {
					Some(axis) => {
						terrain.crossable.insert(tile, axis);
					}
					None => {
						terrain.blocked.insert(tile);
					}
				}
			}
		}
		Ok(terrain)
	}

	/// The tiles of `tiles` that lie on a same-layer conduit, where a run drawn over them needs a bridge.
	pub(crate) fn crossed(&self, catalog: &Catalog, layer: Layer, tiles: &[Tile]) -> Result<Vec<Tile>> {
		let whole = Rect {
			min: Tile::new(0, 0),
			w: i32::from(self.w),
			h: i32::from(self.h),
		};
		let terrain = self.terrain(catalog, layer, whole)?;
		Ok(tiles
			.iter()
			.copied()
			.filter(|tile| terrain.crossable.contains_key(tile))
			.collect())
	}
}

/// How a search treats the tiles it starts from and meets.
#[derive(Clone, Debug, Default)]
struct Leg {
	/// A tile of the start's own conduit that stays usable.
	exempt: Option<Tile>,
	/// Tiles the leg may neither stop on nor jump over: those an earlier leg of the route uses.
	avoid: HashSet<Tile>,
}

impl Leg {
	fn bridging(exempt: Option<Tile>) -> Self {
		Self {
			exempt,
			avoid: HashSet::new(),
		}
	}
}

/// The axis a conduit runs along at one tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
	Horizontal,
	Vertical,
}

/// The axis of the path tile at `index` when the path runs straight through it.
fn straight_axis(path: &TilePath, index: usize) -> Option<Axis> {
	let tiles = path.tiles();
	let (before, here, after) = (
		tiles.get(index.checked_sub(1)?)?,
		tiles[index],
		tiles.get(index + 1)?,
	);
	if before.y == here.y && after.y == here.y {
		Some(Axis::Horizontal)
	} else if before.x == here.x && after.x == here.x {
		Some(Axis::Vertical)
	} else {
		None
	}
}

/// The tiles a search may use. A bridge tile is never a stop, only a way over, and only straight; a
/// crossable tile is one where a bridge would be placed, passed on the axis across its conduit.
struct Terrain {
	bounds: Rect,
	blocked: HashSet<Tile>,
	bridges: HashSet<Tile>,
	crossable: HashMap<Tile, Axis>,
}

impl Terrain {
	fn is_free(&self, tile: Tile) -> bool {
		contains(self.bounds, tile)
			&& !self.blocked.contains(&tile)
			&& !self.bridges.contains(&tile)
			&& !self.crossable.contains_key(&tile)
	}

	fn jumpable(&self, tile: Tile, side: Side) -> bool {
		let across = match side {
			Side::North | Side::South => Axis::Horizontal,
			Side::East | Side::West => Axis::Vertical,
		};
		self.bridges.contains(&tile) || self.crossable.get(&tile) == Some(&across)
	}

	/// Where a step from `tile` toward `side` lands, with the tiles it covers: the next free tile,
	/// or the first free one behind a run of bridges.
	fn landing(&self, tile: Tile, side: Side) -> Option<(Tile, u32)> {
		let (mut next, mut span) = (tile.neighbor(side), 1);
		while contains(self.bounds, next) && self.jumpable(next, side) {
			next = next.neighbor(side);
			span += 1;
		}
		self.is_free(next).then_some((next, span))
	}
}

fn contains(rect: Rect, tile: Tile) -> bool {
	(rect.min.x..rect.min.x + rect.w).contains(&tile.x) && (rect.min.y..rect.min.y + rect.h).contains(&tile.y)
}

type State = (Tile, usize);

fn search(terrain: &Terrain, start: Tile, heading: usize, goal: Tile) -> Option<Vec<Tile>> {
	let distance = |tile: Tile| STEP * (tile.x.abs_diff(goal.x) + tile.y.abs_diff(goal.y));
	let mut best: HashMap<State, u32> = HashMap::from([((start, heading), 0)]);
	let mut came_from: HashMap<State, State> = HashMap::new();
	let mut open = BinaryHeap::from([Reverse((distance(start), 0, start, heading))]);
	while let Some(Reverse((_, cost, tile, heading))) = open.pop() {
		if tile == goal {
			return Some(unwind(&came_from, (tile, heading)));
		}
		if best.get(&(tile, heading)).is_some_and(|&known| known < cost) {
			continue;
		}
		for (next_heading, &side) in HEADINGS.iter().enumerate() {
			let Some((next, span)) = terrain.landing(tile, side) else {
				continue;
			};
			let turn = if heading == FREE_HEADING || next_heading == heading {
				0
			} else {
				TURN
			};
			let next_cost = cost + STEP * span + turn;
			let state = (next, next_heading);
			if best.get(&state).is_none_or(|&known| next_cost < known) {
				best.insert(state, next_cost);
				came_from.insert(state, (tile, heading));
				open.push(Reverse((
					next_cost + distance(next),
					next_cost,
					next,
					next_heading,
				)));
			}
		}
	}
	None
}

/// Adds the bridge tiles a search jumped over between two consecutive corner tiles.
fn fill_jumps(corners: &[Tile]) -> Vec<Tile> {
	let mut tiles = corners[..1].to_vec();
	for pair in corners.windows(2) {
		let (dx, dy) = ((pair[1].x - pair[0].x).signum(), (pair[1].y - pair[0].y).signum());
		let mut tile = pair[0];
		while tile != pair[1] {
			tile = tile.shifted(dx, dy);
			tiles.push(tile);
		}
	}
	tiles
}

fn unwind(came_from: &HashMap<State, State>, end: State) -> Vec<Tile> {
	let mut tiles = vec![end.0];
	let mut state = end;
	while let Some(&previous) = came_from.get(&state) {
		tiles.push(previous.0);
		state = previous;
	}
	tiles.reverse();
	tiles
}
