// SPDX-License-Identifier: MPL-2.0
//! Drawing belts and pipes: a drag from a port, from open ground or from the open end of a conduit.
//! The core routes it (`route_from`, `route_ground`, `route_open_end`) and decides what it may be;
//! the editor turns the pointer into one op and the verdict shown while dragging. A right-click while
//! drawing pins the path so far; the router then runs from the last pin, so the pinned tile is a corner.

use protogrid_core::catalog::{Flow, Layer};
use protogrid_core::{
	ConduitEnd, ConduitId, ErrorInfo, FacilityId, Op, PortPlacement, PortRef, Tile, TilePath,
};

use super::{Editor, Gesture, PORT_DROP, Preview, Tool, Verdict};
use crate::pieces::polyline;
use crate::selection::{Item, SelectMode};

/// Where a drag started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stroke {
	Port(PortRef),
	/// A free tile: the run has no port there.
	Ground(Tile),
	/// The open end of a conduit, which the run extends.
	Open(ConduitId, ConduitEnd),
	/// A press inside a facility that has ports of the layer: the port is picked by the pointer's
	/// direction from the press tile, so it is settled at every plan and pinned with the first pin.
	Inside(FacilityId, Tile),
}

/// The open end of another conduit that the run ends on.
type Onto = (ConduitId, ConduitEnd);

const MID_RUN: &str = "Join a conduit at an open end; mid-run only a straight tile can be crossed";
const HEAD_ON: &str = "The flows meet head on";

/// What lies under the pointer for a run that ends on no port.
enum Landing {
	Clear,
	/// An open end of another conduit: releasing joins them when the flows line up.
	Join(Onto),
	/// A tile of a conduit that is no open end: no join, and no bridge where the pointer stops.
	Mid(Tile),
}

/// What releasing the pointer now would do.
struct Plan {
	tiles: Vec<Tile>,
	/// Tiles that get a bridge, which the preview shows as sprites.
	bridges: Vec<Tile>,
	verdict: Verdict,
	/// The edit a release makes; `None` cancels.
	op: Option<Op>,
}

impl Plan {
	fn cancel(tiles: Vec<Tile>) -> Self {
		Self {
			tiles,
			bridges: Vec::new(),
			verdict: Verdict::Open,
			op: None,
		}
	}

	fn refused(reason: String) -> Self {
		Self::refused_at(Vec::new(), reason)
	}

	/// A refusal that marks `tiles` red.
	fn refused_at(tiles: Vec<Tile>, reason: String) -> Self {
		Self {
			tiles,
			bridges: Vec::new(),
			verdict: Verdict::Invalid(reason),
			op: None,
		}
	}
}

impl Editor {
	/// Starts a run where Route is pressed: on a port, on the open end of a conduit of the layer,
	/// inside a facility that has such a port, or on a free tile. A press on a port of the other layer
	/// takes that layer for the whole run.
	pub(super) fn begin_draw(&mut self, world: [f32; 2], layer: Layer, tile: Tile) {
		let pressed = self.port_at(world, PORT_DROP, Flow::Output);
		let layer = pressed.and_then(|port| self.port_layer(port)).unwrap_or(layer);
		self.medium = layer;
		if !self.draw_armed(layer) {
			self.tool = Tool::Draw(layer);
		}
		let port = pressed.filter(|&port| self.port_layer(port) == Some(layer));
		let stroke = match port {
			Some(port) => Some(Stroke::Port(port)),
			None => self
				.open_end_at(layer, tile)
				.map(|(conduit, end)| Stroke::Open(conduit, end))
				.or_else(|| match self.facility_at(tile) {
					None => Some(Stroke::Ground(tile)),
					Some(facility) => self
						.port_inside(facility, layer, tile)
						.map(|_| Stroke::Inside(facility, tile)),
				}),
		};
		if let Some(stroke) = stroke {
			self.gesture = Gesture::Conduit {
				stroke,
				layer,
				pinned: Vec::new(),
			};
		}
	}

	/// Starts a run from the port pressed on, with no tool armed.
	pub(super) fn begin_conduit(&mut self, from: PortRef) {
		if let Some(layer) = self.port_layer(from) {
			self.gesture = Gesture::Conduit {
				stroke: Stroke::Port(from),
				layer,
				pinned: Vec::new(),
			};
		}
	}

	pub(super) fn port_layer(&self, port: PortRef) -> Option<Layer> {
		self.scene
			.get(port.facility)
			.and_then(|placed| placed.ports.get(port.port))
			.map(|placement| placement.layer)
	}

	fn open_end_at(&self, layer: Layer, tile: Tile) -> Option<(ConduitId, ConduitEnd)> {
		let session = self.shared.lock();
		session.blueprint().sheet(self.sheet)?.open_end_at(layer, tile)
	}

	/// What a run of `layer` that began at `stroke` meets at the pointer's tile.
	fn landing(&self, stroke: Stroke, layer: Layer) -> Landing {
		let tile = self.tile_under(self.pointer);
		match self.open_end_at(layer, tile) {
			Some((conduit, end)) if stroke == Stroke::Open(conduit, end) => Landing::Clear,
			Some(onto) => Landing::Join(onto),
			None => {
				let session = self.shared.lock();
				let on_run = session.blueprint().sheet(self.sheet).is_some_and(|sheet| {
					sheet
						.conduits
						.values()
						.any(|run| run.layer == layer && run.path.tiles().contains(&tile))
				});
				if on_run {
					Landing::Mid(tile)
				} else {
					Landing::Clear
				}
			}
		}
	}

	/// The port of `facility` that a press on `press` inside it starts from: an output if it has one,
	/// then the port whose side faces the pointer's direction from the press, then the nearest.
	fn port_inside(&self, facility: FacilityId, layer: Layer, press: Tile) -> Option<PortRef> {
		let ports = &self.scene.get(facility)?.ports;
		let of_layer = || ports.iter().enumerate().filter(|(_, port)| port.layer == layer);
		let flow = if of_layer().any(|(_, port)| port.flow == Flow::Output) {
			Flow::Output
		} else {
			Flow::Input
		};
		let pointer = self.tile_under(self.pointer);
		let (dx, dy) = (pointer.x - press.x, pointer.y - press.y);
		let facing = |port: &PortPlacement| {
			let out = port.outside();
			(out.x - port.tile.x) * dx + (out.y - port.tile.y) * dy
		};
		of_layer()
			.filter(|(_, port)| port.flow == flow)
			.min_by_key(|(_, port)| (-facing(port), distance(port.tile, press)))
			.map(|(port, _)| PortRef { facility, port })
	}

	/// The stroke with a press inside a facility settled to the port the pointer now points at.
	fn settled(&self, stroke: Stroke, layer: Layer) -> Stroke {
		match stroke {
			Stroke::Inside(facility, press) => self
				.port_inside(facility, layer, press)
				.map_or(stroke, Stroke::Port),
			Stroke::Port(_) | Stroke::Ground(_) | Stroke::Open(..) => stroke,
		}
	}

	/// The tile a run began on, which a drop beside a facility faces.
	fn start_tile(&self, stroke: Stroke) -> Option<Tile> {
		match stroke {
			Stroke::Port(port) => self.port_outside(port),
			Stroke::Ground(tile) | Stroke::Inside(_, tile) => Some(tile),
			Stroke::Open(conduit, end) => {
				let tiles = &self.scene.conduit(conduit)?.tiles;
				match end {
					ConduitEnd::From => tiles.first(),
					ConduitEnd::To => tiles.last(),
				}
				.copied()
			}
		}
	}

	/// The port of `layer` under the pointer that is not where the drag started. With the Belt or Pipe tool, over
	/// a facility's body it is the free input port whose outside is nearest the start, so a drop beside an input joins it.
	fn target_port(&self, stroke: Stroke, layer: Layer) -> Option<PortRef> {
		self.port_at(self.camera.to_world(self.pointer), PORT_DROP, Flow::Input)
			.filter(|&port| stroke != Stroke::Port(port) && self.port_layer(port) == Some(layer))
			.or_else(|| {
				matches!(self.tool, Tool::Draw(_))
					.then(|| self.free_input_beneath_pointer(stroke, layer))
					.flatten()
			})
	}

	fn free_input_beneath_pointer(&self, stroke: Stroke, layer: Layer) -> Option<PortRef> {
		let facility = self.facility_at(self.tile_under(self.pointer))?;
		let start = self.start_tile(stroke)?;
		let ports = &self.scene.get(facility)?.ports;
		ports
			.iter()
			.enumerate()
			.filter(|(_, port)| port.layer == layer && port.flow == Flow::Input)
			.map(|(port, placement)| (PortRef { facility, port }, placement))
			.filter(|&(port, _)| stroke != Stroke::Port(port) && !self.port_taken(port))
			.min_by_key(|(_, placement)| distance(placement.outside(), start))
			.map(|(port, _)| port)
	}

	fn port_taken(&self, port: PortRef) -> bool {
		let session = self.shared.lock();
		session.blueprint().sheet(self.sheet).is_some_and(|sheet| {
			sheet.conduits.values().any(|conduit| {
				[ConduitEnd::From, ConduitEnd::To]
					.into_iter()
					.any(|end| conduit.port(end) == Some(port))
			})
		})
	}

	/// The draft's preview data and the ghost's polyline: the route through tile centres, reaching
	/// into the port tile at each end that the edit keeps.
	pub(super) fn conduit_preview(&self) -> Option<(Preview, Vec<[f32; 2]>)> {
		let Gesture::Conduit {
			stroke,
			layer,
			pinned,
		} = &self.gesture
		else {
			return None;
		};
		let (stroke, layer) = (*stroke, *layer);
		let stroke = self.settled(stroke, layer);
		let (start, finish) = self.preview_ends(stroke, self.target_port(stroke, layer));
		let Plan {
			tiles,
			bridges,
			verdict,
			..
		} = self.plan_stroke(stroke, layer, pinned);
		let points = polyline(&tiles, start, finish);
		Some((
			Preview {
				layer,
				tiles,
				bridges,
				verdict,
			},
			points,
		))
	}

	/// The port tiles the ghost's polyline reaches: the output it starts at, and the input it ends on.
	fn preview_ends(&self, stroke: Stroke, target: Option<PortRef>) -> (Option<Tile>, Option<Tile>) {
		let (mut start, mut finish) = (None, None);
		if let Stroke::Port(port) = stroke {
			match self.port_flow(port) {
				Some(Flow::Output) => start = self.port_tile(port),
				Some(Flow::Input) => finish = self.port_tile(port),
				None => {}
			}
		}
		if let Some(port) = target {
			finish = self.port_tile(port);
		}
		(start, finish)
	}

	/// The tile a port sits on, behind the path's end.
	fn port_tile(&self, port: PortRef) -> Option<Tile> {
		Some(self.scene.get(port.facility)?.ports.get(port.port)?.tile)
	}

	/// Commits what releasing would do; a refusal shows as the status error.
	pub(super) fn finish_conduit(&mut self, stroke: Stroke, layer: Layer, pinned: &[Tile]) {
		// A press and release still on the port it started from is a click, not a draw: the port may
		// already feed a conduit, so routing from it would only report that and leave nothing selected.
		// A target on another facility, or on the same edge as a bridge's in-out pair, still links; a free
		// input on another edge of the same facility, which the draw tools would pick, does not.
		if let Stroke::Port(port) = stroke
			&& self.clicked_in_place(port)
			&& self
				.target_port(stroke, layer)
				.is_none_or(|target| self.is_elsewhere_on_facility(port, target))
		{
			if !matches!(self.tool, Tool::Draw(_)) {
				self.selection
					.apply(&[Item::Facility(port.facility)], SelectMode::Replace);
			}
			self.refresh_ghost();
			return;
		}
		let plan = self.plan_stroke(stroke, layer, pinned);
		match (plan.op, plan.verdict) {
			(Some(op), _) => {
				if self.apply(op).is_some() {
					self.shown.insert(layer.into());
				}
			}
			(None, Verdict::Invalid(reason)) => {
				self.error = Some(
					ErrorInfo::new("InvalidRoute", reason)
						.with_hint("Check the route: an output joins an input on the same layer."),
				)
			}
			(None, _) => {}
		}
	}

	/// Whether a run is being drawn with the Belt or Pipe tool. Then a right-click pins the path so far,
	/// up to the tile under the pointer, and the pins stack until the release commits the whole run. A
	/// pointer the router cannot reach, or a path that would not change, pins nothing; Esc drops every pin.
	pub(super) fn pin_run(&mut self) -> bool {
		let Gesture::Conduit {
			stroke,
			layer,
			pinned,
		} = &self.gesture
		else {
			return false;
		};
		if !matches!(self.tool, Tool::Draw(_)) {
			return false;
		}
		let (settled, layer) = (self.settled(*stroke, *layer), *layer);
		let plan = self.plan_stroke(settled, layer, pinned);
		if !plan.tiles.is_empty() && !matches!(plan.verdict, Verdict::Invalid(_)) {
			if let Gesture::Conduit { stroke, pinned, .. } = &mut self.gesture {
				*stroke = settled;
				*pinned = plan.tiles;
			}
			self.refresh_ghost();
		}
		true
	}

	fn plan_stroke(&self, stroke: Stroke, layer: Layer, pinned: &[Tile]) -> Plan {
		let stroke = self.settled(stroke, layer);
		let target = self.target_port(stroke, layer);
		let onto = match target.map_or_else(|| self.landing(stroke, layer), |_| Landing::Clear) {
			Landing::Clear => None,
			Landing::Join(onto) => Some(onto),
			Landing::Mid(tile) => return Plan::refused_at(vec![tile], MID_RUN.to_owned()),
		};
		if !pinned.is_empty() {
			return self.plan_pinned(stroke, layer, pinned, target, onto);
		}
		let drawing = matches!(self.tool, Tool::Draw(_));
		match (stroke, target) {
			(Stroke::Port(from), Some(to)) => self.link_ports(from, to),
			(Stroke::Port(from), None) => self.leave_port(from, drawing, onto),
			(Stroke::Ground(start), target) => self.draw_from_ground(layer, start, target, onto),
			(Stroke::Open(conduit, end), target) => self.extend_open_end(conduit, end, target, onto),
			(Stroke::Inside(..), _) => Plan::cancel(Vec::new()),
		}
	}

	/// The pinned path followed by the router's route from the last pin to the pointer (or to the
	/// outside of the port under it). A pointer with no route leaves the pins alone and a release cancels.
	fn plan_pinned(
		&self,
		stroke: Stroke,
		layer: Layer,
		pinned: &[Tile],
		target: Option<PortRef>,
		onto: Option<Onto>,
	) -> Plan {
		let goal = target
			.and_then(|port| self.port_outside(port))
			.unwrap_or_else(|| self.tile_under(self.pointer));
		let last = pinned[pinned.len() - 1];
		let routed =
			self.shared
				.lock()
				.blueprint()
				.route_ground(&self.catalog, self.sheet, layer, last, goal);
		let tail = match routed {
			Ok(path) => path,
			Err(protogrid_core::Error::NoRoute { .. }) => return Plan::cancel(pinned.to_vec()),
			Err(error) => return Plan::refused(error.to_string()),
		};
		let tiles: Vec<Tile> = pinned.iter().chain(&tail.tiles()[1..]).copied().collect();
		let op = match stroke {
			Stroke::Open(conduit, end) => Op::Extend {
				conduit,
				end,
				tiles: tiles.clone(),
				port: target,
			},
			Stroke::Port(_) | Stroke::Ground(_) | Stroke::Inside(..) => match TilePath::new(tiles.clone()) {
				Ok(path) => Op::Draw {
					sheet: self.sheet,
					layer,
					from: match stroke {
						Stroke::Port(from) => Some(from),
						_ => None,
					},
					to: target,
					path,
				},
				Err(error) => return Plan::refused(error.to_string()),
			},
		};
		match self.concluded(layer, &tiles, op, onto) {
			Ok((op, bridges)) => self.judged(tiles, bridges, op, target.is_some() || onto.is_some()),
			Err(reason) => Plan::refused(reason),
		}
	}

	fn link_ports(&self, from: PortRef, to: PortRef) -> Plan {
		let connection = self.shared.lock().blueprint().connection(&self.catalog, from, to);
		match connection {
			Ok(connection) => Plan {
				tiles: connection.path.tiles().to_vec(),
				bridges: Vec::new(),
				verdict: Verdict::Valid,
				op: Some(connection.into()),
			},
			Err(error) => Plan::refused(error.to_string()),
		}
	}

	/// A drag out of a port that ends on no port: cancelled, unless the Belt or Pipe tool draws it free.
	fn leave_port(&self, from: PortRef, drawing: bool, onto: Option<Onto>) -> Plan {
		let routed =
			self.shared
				.lock()
				.blueprint()
				.route_from(&self.catalog, from, self.tile_under(self.pointer));
		let path = match routed {
			Ok(path) => path,
			Err(protogrid_core::Error::NoRoute { .. }) => return Plan::cancel(Vec::new()),
			Err(error) => return Plan::refused(error.to_string()),
		};
		let tiles = path.tiles().to_vec();
		let (Some(layer), Some(flow)) = (self.port_layer(from), self.port_flow(from)) else {
			return Plan::cancel(tiles);
		};
		let (start, end) = match flow {
			Flow::Output => (Some(from), None),
			Flow::Input => (None, Some(from)),
		};
		let draw = Op::Draw {
			sheet: self.sheet,
			layer,
			from: start,
			to: end,
			path,
		};
		let (op, bridges) = match self.concluded(layer, &tiles, draw, onto) {
			Ok(concluded) => concluded,
			Err(reason) => return Plan::refused(reason),
		};
		Plan {
			tiles,
			bridges,
			verdict: if onto.is_some() {
				Verdict::Valid
			} else {
				Verdict::Open
			},
			op: drawing.then_some(op),
		}
	}

	fn port_flow(&self, port: PortRef) -> Option<Flow> {
		self.scene
			.get(port.facility)
			.and_then(|placed| placed.ports.get(port.port))
			.map(|placement| placement.flow)
	}

	fn draw_from_ground(
		&self,
		layer: Layer,
		start: Tile,
		target: Option<PortRef>,
		onto: Option<Onto>,
	) -> Plan {
		let (goal, port) = match target.and_then(|port| Some((self.port_outside(port)?, port))) {
			Some((outside, port)) => (outside, Some(port)),
			None => (self.tile_under(self.pointer), None),
		};
		let routed =
			self.shared
				.lock()
				.blueprint()
				.route_ground(&self.catalog, self.sheet, layer, start, goal);
		let path = match routed {
			Ok(path) => path,
			Err(protogrid_core::Error::NoRoute { .. }) => return Plan::cancel(Vec::new()),
			Err(error) => return Plan::refused(error.to_string()),
		};
		let tiles = path.tiles().to_vec();
		// A run flows the way it was dragged; an end on an output port stays free rather than turn the run.
		let (to, joined) = match port.and_then(|port| Some((port, self.port_flow(port)?))) {
			Some((port, Flow::Input)) => (Some(port), true),
			_ => (None, false),
		};
		let draw = Op::Draw {
			sheet: self.sheet,
			layer,
			from: None,
			to,
			path,
		};
		match self.concluded(layer, &tiles, draw, onto) {
			Ok((op, bridges)) => self.judged(tiles, bridges, op, joined || onto.is_some()),
			Err(reason) => Plan::refused(reason),
		}
	}

	fn extend_open_end(
		&self,
		conduit: ConduitId,
		end: ConduitEnd,
		target: Option<PortRef>,
		onto: Option<Onto>,
	) -> Plan {
		let goal = match target.and_then(|port| self.port_outside(port)) {
			Some(outside) => outside,
			None => self.tile_under(self.pointer),
		};
		let routed = self
			.shared
			.lock()
			.blueprint()
			.route_open_end(&self.catalog, conduit, end, goal);
		let tiles = match routed {
			Ok(tiles) => tiles,
			Err(protogrid_core::Error::NoRoute { .. }) => return Plan::cancel(Vec::new()),
			Err(error) => return Plan::refused(error.to_string()),
		};
		if tiles.is_empty() && target.is_none() {
			return Plan::cancel(tiles);
		}
		let layer = self.scene.conduit(conduit).map(|run| run.layer);
		let extend = Op::Extend {
			conduit,
			end,
			tiles: tiles.clone(),
			port: target,
		};
		let Some(layer) = layer else {
			return Plan::cancel(tiles);
		};
		match self.concluded(layer, &tiles, extend, onto) {
			Ok((op, bridges)) => self.judged(tiles, bridges, op, target.is_some() || onto.is_some()),
			Err(reason) => Plan::refused(reason),
		}
	}

	/// `op` turned into a join when the run ends on an open end, preceded by a bridge on every tile of
	/// `tiles` that crosses a conduit of the layer; with the tiles that get a bridge.
	fn concluded(
		&self,
		layer: Layer,
		tiles: &[Tile],
		op: Op,
		onto: Option<Onto>,
	) -> Result<(Op, Vec<Tile>), String> {
		let op = match onto {
			Some(onto) => joined(op, onto)?,
			None => op,
		};
		let mut ops = self
			.shared
			.lock()
			.blueprint()
			.bridge_ops(&self.catalog, self.sheet, layer, tiles)
			.map_err(|error| error.to_string())?;
		let bridges = ops
			.iter()
			.filter_map(|op| match op {
				Op::Place { at, .. } => Some(*at),
				_ => None,
			})
			.collect();
		ops.push(op);
		let op = match ops.len() {
			1 => ops.remove(0),
			_ => Op::Batch { ops },
		};
		Ok((op, bridges))
	}

	fn port_outside(&self, port: PortRef) -> Option<Tile> {
		self.scene
			.get(port.facility)
			.and_then(|placed| placed.ports.get(port.port))
			.map(protogrid_core::PortPlacement::outside)
	}

	/// Whether `target` is a port of `port`'s facility on another edge, which a click in place on `port`
	/// must not link to.
	fn is_elsewhere_on_facility(&self, port: PortRef, target: PortRef) -> bool {
		let edge = |port: PortRef| {
			self.scene
				.get(port.facility)
				.and_then(|placed| placed.ports.get(port.port))
				.map(|placement| (placement.tile, placement.side))
		};
		target.facility == port.facility && edge(target) != edge(port)
	}

	/// Whether the pointer still sits on `port`'s tile or the tile just outside it, so the press and
	/// release were a click rather than a drag away from the port.
	fn clicked_in_place(&self, port: PortRef) -> bool {
		let tile = self.tile_under(self.pointer);
		self.scene
			.get(port.facility)
			.and_then(|placed| placed.ports.get(port.port))
			.is_some_and(|placement| placement.tile == tile || placement.outside() == tile)
	}

	/// A run must pass the core's checks; one that ends on no port stays open, awaiting its end.
	fn judged(&self, tiles: Vec<Tile>, bridges: Vec<Tile>, op: Op, on_port: bool) -> Plan {
		match self.shared.lock().check(&op) {
			Ok(()) => Plan {
				tiles,
				bridges,
				verdict: if on_port { Verdict::Valid } else { Verdict::Open },
				op: Some(op),
			},
			Err(error) => Plan::refused_at(tiles, error.to_string()),
		}
	}
}

/// The op that ends a run on the open end `onto` of another conduit, whose tile the run's last tile is.
/// The run flows the way it was dragged, except one that began at an input port or the start of a
/// conduit; the two flows must meet end to start. A run from ground or an output port extends the
/// other conduit backwards, taking over its port; one from an open end is merged with it by a join.
fn joined(op: Op, (other, at): Onto) -> Result<Op, String> {
	match (op, at) {
		(
			Op::Draw {
				from, to: None, path, ..
			},
			ConduitEnd::From,
		) => {
			let mut tiles = path.tiles().to_vec();
			tiles.pop();
			tiles.reverse();
			Ok(Op::Extend {
				conduit: other,
				end: ConduitEnd::From,
				tiles,
				port: from,
			})
		}
		(
			Op::Draw {
				to: Some(port), path, ..
			},
			ConduitEnd::To,
		) => Ok(Op::Extend {
			conduit: other,
			end: ConduitEnd::To,
			tiles: path.tiles()[1..].to_vec(),
			port: Some(port),
		}),
		(
			Op::Extend {
				conduit,
				end,
				mut tiles,
				..
			},
			at,
		) if end != at => {
			tiles.pop();
			let (first, second) = match end {
				ConduitEnd::To => (conduit, other),
				ConduitEnd::From => (other, conduit),
			};
			Ok(Op::Batch {
				ops: vec![
					Op::Extend {
						conduit,
						end,
						tiles,
						port: None,
					},
					Op::Join { first, second },
				],
			})
		}
		_ => Err(HEAD_ON.to_owned()),
	}
}

fn distance(a: Tile, b: Tile) -> i32 {
	(a.x - b.x).abs() + (a.y - b.y).abs()
}
