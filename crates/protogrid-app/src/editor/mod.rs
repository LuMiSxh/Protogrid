// SPDX-License-Identifier: MPL-2.0
//! The editor's gesture state machine. It holds the shared session, camera, selection and the armed tool,
//! takes toolkit-free [`Event`]s and answers with how much of the view they invalidated. Every
//! blueprint change leaves through [`Session::call`], so errors become a status message, not a panic.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, MutexGuard};
use std::time::Duration;

use protogrid_core::catalog::{
	BuildingId, Catalog, CatalogError, Flow, ItemId, Layer, Logistics, RecipeId, Side,
};
use protogrid_core::sim::{DEFAULT_SEED, TickSim};
use protogrid_core::{
	Clip, ClipPort, CommentId, Conduit, ConduitId, ConduitPart, Error, ErrorInfo, FacilityId, Op, Origin,
	Outcome, Placement, PortPlacement, PortRef, Rect, Rotation, Session, Settings, SheetId, StorageMode,
	Tile,
};
use protogrid_mcp::SharedSession;

use crate::camera::{self, Camera, DEFAULT_GRID, WorldRect, ZoomGoal, rect_world, tile_at};
use crate::input::{Button, Command, Effect, Event, Key, Mods, Overlay};
use crate::keymap::Keymap;
use crate::layers::layer_of;
use crate::palette;
use crate::scene::{Run, Scene};
use crate::selection::{Item, SelectMode, Selection};
use crate::sim;
use crate::ticks::TickRun;

mod clipboard;
mod command;
mod comment;
mod draw;
mod gesture;
mod pair;
mod view;

pub use comment::CommentTarget;
pub use pair::{PairPreview, PairTarget};

use draw::Stroke;

/// Screen points a box selection must span before it counts as a box and not a click.
const BOX_MIN: f32 = 3.0;
/// Pane points left around what the camera frames for the agent's edits or the whole blueprint.
const FOLLOW_MARGIN: f32 = 96.0;
/// A lone facility is framed no closer than this, so the neighbourhood stays in view.
const FOLLOW_MAX_SCALE: f32 = 2.0;
/// Longest gap between two presses on one tile that still makes a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
/// How long the green port tiles of a fresh direct connection stay lit, in seconds.
const CONNECTION_FLASH: f32 = 0.9;
/// Zoom factor per point of a notched wheel.
const WHEEL_ZOOM: f32 = 0.002;
/// How far from a port's edge midpoint, in tiles, a press still starts a conduit; deeper in the tile
/// it grabs the facility.
const PORT_GRAB: f32 = 0.35;
/// How far from a port's edge midpoint a release still lands on that port: anywhere on its tile.
const PORT_DROP: f32 = 1.0;

#[derive(Debug, thiserror::Error)]
pub enum StartError {
	#[error(transparent)]
	Catalog(#[from] CatalogError),
	#[error(transparent)]
	Session(#[from] Error),
	#[error("a new blueprint has no sheet")]
	NoSheet,
}

/// A session on a fresh `DEFAULT_GRID` x `DEFAULT_GRID` sheet whose creation is not an undo step.
pub fn blank_session(catalog: Arc<Catalog>) -> Result<(Session, SheetId), StartError> {
	let mut session = Session::new(Arc::clone(&catalog));
	let size = u16::try_from(DEFAULT_GRID).unwrap_or(u16::MAX);
	session.call(
		Origin::User,
		Op::AddSheet {
			name: "Sheet 1".to_owned(),
			w: size,
			h: size,
			margin: None,
		},
	)?;
	let sheet = *session
		.blueprint()
		.sheets()
		.keys()
		.next()
		.ok_or(StartError::NoSheet)?;
	Ok((Session::open(catalog, session.document())?, sheet))
}

pub fn bundled_session() -> Result<(Session, SheetId), StartError> {
	blank_session(Arc::new(Catalog::bundled()?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
	Default,
	Grab,
	Grabbing,
	/// Drawing a belt or pipe: a crosshair over the sheet, so the tool reads as active.
	Crosshair,
}

/// What a click would put on the sheet, and whether the session would take it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
	pub shown: Vec<Shown>,
	pub valid: bool,
	/// The clip's belts and pipes, shifted with the facilities, so a paste shows the whole design.
	pub conduits: Vec<ConduitGhost>,
	/// The tiles where a pasted run would wire to a port already on the sheet.
	pub connections: Vec<Tile>,
}

/// A belt or pipe a ghost draws, as the polyline its pieces are laid along.
#[derive(Clone, Debug, PartialEq)]
pub struct ConduitGhost {
	pub layer: Layer,
	pub points: Vec<[f32; 2]>,
}

/// A facility a ghost shows: where it would stand, what it is and how it is turned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
	pub rect: Rect,
	pub building: BuildingId,
	pub rotation: Rotation,
}

/// How a conduit being dragged out of a port would end if released now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
	/// Heading for open ground; releasing cancels.
	Open,
	/// Over a port that accepts it; releasing connects.
	Valid,
	Invalid(String),
}

/// The most controls [`Editor::cues`] lists, which the controls panel makes room for.
pub const MAX_CUES: usize = 5;

/// One control: the keys or pointer gestures to use together, and what they do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cue {
	pub keys: &'static [&'static str],
	pub does: String,
}

impl Cue {
	fn new(keys: &'static [&'static str], does: impl Into<String>) -> Cue {
		Cue {
			keys,
			does: does.into(),
		}
	}
}

/// What the status bar says of the armed tool: its name, and the medium it draws or places with the
/// layer whose colour marks that medium, when it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveTool {
	pub name: &'static str,
	pub medium: Option<(String, Option<Layer>)>,
}

/// The routed path of a conduit being dragged from a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
	pub layer: Layer,
	/// Empty when no route exists.
	pub tiles: Vec<Tile>,
	/// Tiles where release places a bridge over a conduit of the layer.
	pub bridges: Vec<Tile>,
	pub verdict: Verdict,
}

/// Where a port's arrow sits and which way it points: on the tile just outside the port, with an
/// input pointing back into the facility and an output pointing away from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortArrow {
	pub tile: Tile,
	pub heading: Side,
}

impl PortArrow {
	pub fn of(port: PortPlacement) -> Self {
		Self {
			tile: port.outside(),
			heading: match port.flow {
				Flow::Input => port.side.opposite(),
				Flow::Output => port.side,
			},
		}
	}
}

/// How much of a conduit a press takes: the tile pressed, or its whole line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
	Tile,
	Line,
}

enum Tool {
	None,
	Place {
		building: BuildingId,
		rotation: Rotation,
		/// The recipe a pipette carried over from the hovered facility.
		recipe: Option<RecipeId>,
	},
	Paste {
		clip: Clip,
		/// Quarter turns clockwise applied to the clip before it lands.
		turns: u8,
	},
	Comment,
	Pair,
	/// Drags out belts or pipes from any port of the layer, so the tile of a port is enough.
	Draw(Layer),
	/// Marks a temporary rectangle for agents; a click without a drag clears it.
	Focus,
}

struct Drag {
	ids: Vec<FacilityId>,
	/// The runs and run tiles that move along, or are copied.
	parts: Vec<ConduitPart>,
	press: Tile,
	offset: (i32, i32),
	duplicate: bool,
	/// Quarter turns clockwise that the carried facilities take, from their own rotation.
	turns: u8,
	/// A click that did not move narrows a multi-selection to this facility.
	collapse_to: Option<FacilityId>,
}

impl Drag {
	fn offset_to(&self, tile: Tile) -> (i32, i32) {
		(tile.x - self.press.x, tile.y - self.press.y)
	}
}

enum Gesture {
	Idle,
	Pan {
		anchor: [f32; 2],
		from: Camera,
	},
	/// A selection box between two world points, so it survives a camera change.
	Box {
		from: [f32; 2],
		to: [f32; 2],
		mode: SelectMode,
		/// The conduit tile or line pressed on: a click without a drag selects it.
		clicked: Option<ConduitPart>,
	},
	Drag(Drag),
	/// A belt or pipe of `layer` being drawn from where `stroke` started.
	Conduit {
		stroke: Stroke,
		layer: Layer,
		/// The path fixed by right-clicks, from the start up to the last pin.
		pinned: Vec<Tile>,
	},
	/// A comment pressed on: moved by dragging; a click on one already selected edits it.
	Note {
		id: CommentId,
		press: Tile,
		offset: (i32, i32),
		was_selected: bool,
	},
	/// A link dragged out of an underground unit of role `role`.
	Pair {
		source: FacilityId,
		role: Logistics,
		targets: Vec<PairTarget>,
	},
	/// A temporary focus rectangle dragged between two tiles.
	Focus {
		from: Tile,
		to: Tile,
	},
}

/// An edit the next click or release would make, with the footprints it would occupy.
struct Pending {
	op: Op,
	shown: Vec<Shown>,
	conduits: Vec<ConduitGhost>,
	/// The tiles where the edit would wire a run to a port already on the sheet.
	connections: Vec<Tile>,
	/// How many conduits the op pastes at the end of its outcome.
	pasted: usize,
}

pub struct Editor {
	shared: SharedSession,
	catalog: Arc<Catalog>,
	sheet: SheetId,
	scene: Rc<Scene>,
	/// Counts blueprint changes; layers rebuild when it moves.
	revision: u64,
	camera: Camera,
	/// The zoom the camera is easing towards, if any.
	zoom: Option<ZoomGoal>,
	viewport: [f32; 2],
	pointer: [f32; 2],
	hover: Option<Tile>,
	/// The last primary press: when it came and on which tile, for telling a double click.
	last_press: Option<(Duration, Tile)>,
	/// Port tiles a placement just wired, drawn green while `connection_left` runs down.
	connections: Vec<Tile>,
	connection_left: f32,
	selection: Selection,
	tool: Tool,
	/// The layer Route arms on next, and the one its chip shows while idle.
	medium: Layer,
	gesture: Gesture,
	ghost: Option<Ghost>,
	preview: Option<Preview>,
	/// The drafted ghost's polyline, which reaches into the port tile at each end.
	preview_points: Vec<[f32; 2]>,
	pair: Option<PairPreview>,
	/// The comment being typed, while its text field is open.
	comment: Option<CommentTarget>,
	space: bool,
	keymap: Keymap,
	clipboard: Option<Clip>,
	error: Option<ErrorInfo>,
	/// The layers and overlays the canvas shows; the layers start shown.
	shown: BTreeSet<Overlay>,
	/// The dropdown of the facility toolbar that is open.
	picker: Option<Picker>,
	/// The tick simulation, while Simulate mode is on; an edit updates it in place, and only
	/// [`Command::TickReset`](crate::input::Command::TickReset) starts it over.
	ticks: Option<TickRun>,
	/// The run seed every simulation of this editor rolls from; it outlives Simulate mode.
	tick_seed: u64,
	/// Whether the camera moves to the agent's edits; off until switched on.
	follow: bool,
}

/// What a picker dropdown lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picker {
	Recipe {
		extra: bool,
	},
	/// The items a control port may let through or a source be set to.
	Item {
		facility: FacilityId,
	},
	/// The item one output port of a Depot Store delivers.
	PortItem {
		facility: FacilityId,
		port: usize,
	},
	/// The item a machine holds when a fresh run starts.
	Prime {
		facility: FacilityId,
	},
	/// The gas environment around a facility in the simulation.
	Environment {
		facility: FacilityId,
	},
	/// The array kind of one formation slot on a forge of luminance.
	Formation {
		facility: FacilityId,
		slot: u8,
	},
}

impl Editor {
	/// Port tiles a placement just wired directly, drawn green for a moment.
	pub fn connection_tiles(&self) -> &[Tile] {
		&self.connections
	}

	/// How much of the connection flash is left, from 1 at the drop to 0 as it clears.
	pub fn connection_fraction(&self) -> f32 {
		(self.connection_left / CONNECTION_FLASH).clamp(0.0, 1.0)
	}

	pub fn connection_flash_active(&self) -> bool {
		self.connection_left > 0.0
	}

	/// Runs the connection flash down by `dt`; true when the frame still had something to draw.
	pub fn advance_connections(&mut self, dt: f32) -> bool {
		if !self.connection_flash_active() {
			return false;
		}
		self.connection_left -= dt;
		if self.connection_left <= 0.0 {
			self.connection_left = 0.0;
			self.connections.clear();
		}
		true
	}

	/// The ghost's ports that would face a placed port as the drop lands, so the preview can mark them.
	pub fn ghost_connection_tiles(&self) -> Vec<Tile> {
		let Some(ghost) = self.ghost.as_ref().filter(|ghost| ghost.valid) else {
			return Vec::new();
		};
		let ghost_ports: Vec<PortPlacement> = ghost
			.shown
			.iter()
			.filter_map(|shown| {
				let def = self.catalog.building(&shown.building)?;
				Some(
					Placement {
						def,
						at: shown.rect.min,
						rotation: shown.rotation,
					}
					.ports()
					.collect::<Vec<_>>(),
				)
			})
			.flatten()
			.collect();
		let mut tiles: BTreeSet<Tile> = ghost.connections.iter().copied().collect();
		for port in &ghost_ports {
			let faced = self
				.scene
				.facilities()
				.iter()
				.flat_map(|placed| &placed.ports)
				.find(|other| port.faces(other));
			if let Some(other) = faced {
				tiles.insert(port.tile);
				tiles.insert(other.tile);
			}
		}
		tiles.into_iter().collect()
	}

	/// Lights the port tiles of `facilities` that face another port, after a drop wired them.
	fn mark_connections(&mut self, facilities: &[FacilityId]) {
		let mut tiles = BTreeSet::new();
		for &facility in facilities {
			let Some(placed) = self.scene.get(facility) else {
				continue;
			};
			for port in &placed.ports {
				let faced = self
					.scene
					.facilities()
					.iter()
					.flat_map(|placed| &placed.ports)
					.find(|other| port.faces(other));
				if let Some(other) = faced {
					tiles.insert(port.tile);
					tiles.insert(other.tile);
				}
			}
		}
		if !tiles.is_empty() {
			self.connections = tiles.into_iter().collect();
			self.connection_left = CONNECTION_FLASH;
		}
	}

	pub fn new(shared: SharedSession, sheet: SheetId, viewport: [f32; 2]) -> Editor {
		let (catalog, scene, bounds, error) = {
			let session = shared.lock();
			let catalog = session.shared_catalog();
			let scene = Rc::new(Scene::build(session.blueprint(), &catalog, sheet));
			let bounds = scene.bounds();
			let error = session.validation_error().map(|error| error.info());
			(catalog, scene, bounds, error)
		};
		Editor {
			shared,
			catalog,
			sheet,
			scene,
			revision: 0,
			camera: Camera::fitted_to(rect_world(bounds), viewport),
			zoom: None,
			viewport,
			pointer: [0.0; 2],
			hover: None,
			last_press: None,
			connections: Vec::new(),
			connection_left: 0.0,
			selection: Selection::default(),
			tool: Tool::None,
			medium: Layer::Belt,
			gesture: Gesture::Idle,
			ghost: None,
			preview: None,
			preview_points: Vec::new(),
			pair: None,
			comment: None,
			space: false,
			keymap: Keymap::default(),
			clipboard: None,
			error,
			shown: [
				Overlay::Underground,
				Overlay::Gas,
				Overlay::Arrays,
				Overlay::Belts,
				Overlay::Facilities,
				Overlay::Pipes,
			]
			.into_iter()
			.collect(),
			picker: None,
			ticks: None,
			tick_seed: DEFAULT_SEED,
			follow: false,
		}
	}

	/// The current sheet's total buildable rectangle; empty when it is gone.
	pub fn sheet_bounds(&self) -> Rect {
		let session = self.shared.lock();
		session.blueprint().sheet(self.sheet).map_or_else(
			|| Rect {
				min: Tile::new(0, 0),
				w: 0,
				h: 0,
			},
			|sheet| Rect {
				min: Tile::new(0, 0),
				w: i32::from(sheet.w),
				h: i32::from(sheet.h),
			},
		)
	}

	/// The current sheet's total buildable rectangle in world units.
	pub fn sheet_world(&self) -> WorldRect {
		rect_world(self.sheet_bounds())
	}

	/// Shows `camera` at once, stopping any zoom still easing towards its own goal.
	pub(crate) fn set_camera(&mut self, camera: Camera) {
		self.zoom = None;
		self.camera = camera;
	}

	/// Whether `tile` lies inside the current sheet's total buildable rectangle.
	pub fn contains(&self, tile: Tile) -> bool {
		self.shared
			.lock()
			.blueprint()
			.sheet(self.sheet)
			.is_some_and(|sheet| sheet.contains(tile))
	}

	/// The temporary agent focus when it belongs to the current sheet.
	pub fn focus_area(&self) -> Option<Rect> {
		self.shared
			.lock()
			.focus()
			.filter(|&(sheet, _)| sheet == self.sheet)
			.map(|(_, area)| area)
	}

	/// The tile rectangle around everything on the current sheet, in tiles.
	pub fn content_bounds(&self) -> Option<Rect> {
		let tiles = self
			.scene
			.facilities()
			.iter()
			.map(|placed| placed.rect)
			.chain(self.scene.conduits().iter().flat_map(|run| {
				run.tiles.iter().map(|&tile| Rect {
					min: tile,
					w: 1,
					h: 1,
				})
			}))
			.chain(self.scene.notes().iter().map(|note| Rect {
				min: note.at,
				w: 1,
				h: 1,
			}));
		tiles.reduce(|a, b| {
			let x0 = a.min.x.min(b.min.x);
			let y0 = a.min.y.min(b.min.y);
			let x1 = (a.min.x + a.w).max(b.min.x + b.w);
			let y1 = (a.min.y + a.h).max(b.min.y + b.h);
			Rect {
				min: Tile::new(x0, y0),
				w: x1 - x0,
				h: y1 - y0,
			}
		})
	}
}

/// The single op for `ops`: the op itself, a batch of several, or none when there are none.
fn batch(mut ops: Vec<Op>) -> Option<Op> {
	match ops.len() {
		0 => None,
		1 => ops.pop(),
		_ => Some(Op::Batch { ops }),
	}
}

fn part_item(part: ConduitPart) -> Item {
	match part {
		ConduitPart::Line(id) => Item::Conduit(id),
		ConduitPart::Tile(id, tile) => Item::Segment(id, tile),
	}
}

/// The ops that remove runs and run tiles: a run goes whole, tiles of the other runs are cut out.
fn removal_ops(parts: &[ConduitPart]) -> Vec<Op> {
	let lines: BTreeSet<ConduitId> = parts
		.iter()
		.filter_map(|part| match part {
			ConduitPart::Line(id) => Some(*id),
			ConduitPart::Tile(..) => None,
		})
		.collect();
	let mut cuts: BTreeMap<ConduitId, Vec<Tile>> = BTreeMap::new();
	for part in parts {
		if let ConduitPart::Tile(id, tile) = part
			&& !lines.contains(id)
		{
			cuts.entry(*id).or_default().push(*tile);
		}
	}
	let disconnects = lines.into_iter().map(|conduit| Op::Disconnect { conduit });
	let cut = cuts
		.into_iter()
		.map(|(conduit, tiles)| Op::CutTiles { conduit, tiles });
	disconnects.chain(cut).collect()
}

fn facility_items(ids: &[FacilityId]) -> Vec<Item> {
	ids.iter().copied().map(Item::Facility).collect()
}

fn spanning(a: [f32; 2], b: [f32; 2]) -> WorldRect {
	[
		a[0].min(b[0]),
		a[1].min(b[1]),
		(a[0] - b[0]).abs(),
		(a[1] - b[1]).abs(),
	]
}

fn turned(rotation: Rotation, quarter_turns: u8) -> Rotation {
	rotation.turned(quarter_turns)
}

fn shifted(shown: &[Shown], dx: i32, dy: i32) -> Vec<Shown> {
	shown
		.iter()
		.map(|facility| Shown {
			rect: Rect {
				min: facility.rect.min.shifted(dx, dy),
				..facility.rect
			},
			..facility.clone()
		})
		.collect()
}

/// The world point at the centre of `tile`.
fn centre(tile: Tile) -> [f32; 2] {
	let [x, y, w, h] = camera::tile_rect(tile);
	[x + w / 2.0, y + h / 2.0]
}

fn bounds(shown: &[Shown]) -> Option<Rect> {
	let rects = || shown.iter().map(|facility| facility.rect);
	let x0 = rects().map(|r| r.min.x).min()?;
	let y0 = rects().map(|r| r.min.y).min()?;
	let x1 = rects().map(|r| r.min.x + r.w).max()?;
	let y1 = rects().map(|r| r.min.y + r.h).max()?;
	Some(Rect {
		min: Tile::new(x0, y0),
		w: x1 - x0,
		h: y1 - y0,
	})
}
