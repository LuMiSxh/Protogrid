// SPDX-License-Identifier: MPL-2.0
//! The editor state machine, headless: events in, exact ops out. The camera is 1:1 (scale 1, no
//! pan), so a tile `(x, y)` is the screen square `16x..16x+16` by `16y..16y+16`.

use std::cell::Cell;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use protogrid_app::app::State;
use protogrid_app::camera::Camera;
use protogrid_app::editor::{
	CommentTarget, Editor, Ghost, Pointer, PortArrow, Shown, Verdict, bundled_session,
};
use protogrid_app::input::{Button, Command, Effect, Event, Key, Mods, Overlay};
use protogrid_app::pieces::{Piece, pieces};
use protogrid_app::ticks::Speed;
use protogrid_app::toolbar;
use protogrid_app::toolbar::{Amount, Delivery, Side};
use protogrid_app::topbar;
use protogrid_core::catalog::{
	BuildingDef, BuildingId, Depot, ItemId, Layer, RecipeId, Side as PortSide, Size,
};
use protogrid_core::{
	Clip, CommentId, ConduitEnd, ConduitId, ConduitPart, Facility, FacilityId, Op, Origin, Placement,
	PortRef, Rect, Rotation, Settings, SheetId, Tile, TilePath,
};
use protogrid_mcp::{AgentTools, Change, SharedSession};
use serde_json::json;

mod agents;
mod comments;
mod drawing;
mod editing;
mod focus;
mod placing;
mod selecting;
mod sim;
mod status;
mod toolbar_tests;
mod underground;
mod view;

const SHEET: SheetId = SheetId(1);
const IRON_ORE: &str = "ferrium_ore";
const NONE: Mods = Mods {
	shift: false,
	alt: false,
	cmd: false,
	ctrl: false,
};
const SHIFT: Mods = Mods { shift: true, ..NONE };
const ALT: Mods = Mods { alt: true, ..NONE };
const CMD: Mods = Mods { cmd: true, ..NONE };
/// The first facility a test places: ids 1 is the sheet.
const A: FacilityId = FacilityId(2);
const B: FacilityId = FacilityId(3);
/// The pipe that `connect_pump_to_loader` makes: the sheet is id 1, the two buildings 2 and 3.
const CONDUIT: ConduitId = ConduitId(4);

fn building(id: &str) -> BuildingId {
	BuildingId(id.to_owned())
}

fn editor() -> Editor {
	editor_with_changes().0
}

fn editor_with_changes() -> (Editor, Receiver<Change>) {
	let (session, sheet) = bundled_session().expect("bundled catalog starts a session");
	assert_eq!(sheet, SHEET);
	let (shared, changes) = SharedSession::new(session, || {});
	(Editor::new(shared, sheet, [1280.0, 1280.0]), changes)
}

/// The centre of a tile in screen points.
fn px(x: i32, y: i32) -> [f32; 2] {
	[x as f32 * 16.0 + 8.0, y as f32 * 16.0 + 8.0]
}

fn tile_rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
	Rect {
		min: Tile::new(x, y),
		w,
		h,
	}
}

thread_local! {
	/// The time of the last press a helper made. Helper presses are a second apart, so none is a double
	/// click unless a test makes one with `double_click`.
	static LAST_PRESS: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

fn press(ed: &mut Editor, at: [f32; 2], button: Button, mods: Mods) {
	press_after(ed, at, button, mods, Duration::from_secs(1));
}

/// A press `gap` after the last press a helper made.
fn press_after(ed: &mut Editor, at: [f32; 2], button: Button, mods: Mods, gap: Duration) {
	let time = LAST_PRESS.with(|last| {
		let time = last.get() + gap;
		last.set(time);
		time
	});
	ed.handle(Event::Press {
		at,
		button,
		mods,
		time,
	});
}

/// Two primary clicks on the tile at `(x, y)`, the second `gap` after the first.
fn double_click(ed: &mut Editor, x: i32, y: i32, gap: Duration) {
	hover(ed, x, y);
	press(ed, px(x, y), Button::Primary, NONE);
	release(ed);
	press_after(ed, px(x, y), Button::Primary, NONE, gap);
	release(ed);
}

fn release(ed: &mut Editor) {
	ed.handle(Event::Release { cancelled: false });
}

fn hover(ed: &mut Editor, x: i32, y: i32) -> Effect {
	ed.handle(Event::Move { at: px(x, y) })
}

fn click(ed: &mut Editor, x: i32, y: i32, mods: Mods) {
	hover(ed, x, y);
	press(ed, px(x, y), Button::Primary, mods);
	release(ed);
}

fn drag(ed: &mut Editor, from: (i32, i32), to: (i32, i32), mods: Mods) {
	hover(ed, from.0, from.1);
	press(ed, px(from.0, from.1), Button::Primary, mods);
	hover(ed, to.0, to.1);
	release(ed);
}

fn key(ed: &mut Editor, key: Key, mods: Mods) -> Effect {
	ed.handle(Event::Key { key, mods })
}

fn command(ed: &mut Editor, command: Command) {
	ed.handle(Event::Command(command));
}

/// Places a 3x3 refining unit centred on tile `(x, y)`, so it covers `x-1..=x+1` by `y-1..=y+1`.
fn place_unit(ed: &mut Editor, x: i32, y: i32) {
	command(ed, Command::Arm(building("refining_unit_solid")));
	click(ed, x, y, NONE);
}

fn last_op(ed: &Editor) -> Option<Op> {
	ed.session().journal().last().map(|entry| entry.op.clone())
}

fn journal_len(ed: &Editor) -> usize {
	ed.session().journal().len()
}

fn selected(ed: &Editor) -> Vec<FacilityId> {
	ed.selection().ids()
}

fn facility_count(ed: &Editor) -> usize {
	ed.scene().facilities().len()
}

fn shown(rect: Rect, id: &str) -> Shown {
	Shown {
		rect,
		building: building(id),
		rotation: Rotation::Deg0,
	}
}

fn furnace(rect: Rect) -> Shown {
	shown(rect, "refining_unit_solid")
}

fn ghost_rects(ed: &Editor) -> Option<Vec<Rect>> {
	ed.ghost()
		.map(|ghost| ghost.shown.iter().map(|facility| facility.rect).collect())
}

fn paste_of(ed: &Editor) -> (Tile, i32, i32) {
	match last_op(ed) {
		Some(Op::Paste { clip, dx, dy, .. }) => (clip.facilities[0].at, dx, dy),
		other => panic!("expected a paste, got {other:?}"),
	}
}

/// Steps the editor's zoom easing, a frame at a time, until it lands.
fn settle(ed: &mut Editor) {
	for _ in 0..600 {
		if ed.advance(1.0 / 60.0) == Effect::Redraw {
			return;
		}
	}
	panic!("zoom never landed");
}

fn place_building(ed: &mut Editor, id: &str, x: i32, y: i32) {
	let building_id = building(id);
	let def = ed
		.catalog()
		.building(&building_id)
		.expect("building present")
		.clone();
	if !matches!(def.depot, Some(Depot::Loader | Depot::Unloader)) {
		command(ed, Command::Arm(building_id));
		click(ed, x, y, NONE);
		return;
	}
	let size = Placement {
		def: &def,
		at: Tile::new(0, 0),
		rotation: Rotation::Deg0,
	}
	.footprint();
	let at = Tile::new(x - size.w / 2, y - size.h / 2);
	let sheet = ed.sheet();
	for bus_at in bus_spots(&def, at, Rotation::Deg0) {
		let ops = vec![
			Op::Place {
				sheet,
				building: building_id.clone(),
				at,
				rotation: Rotation::Deg0,
				recipe: None,
			},
			Op::Place {
				sheet,
				building: building("depot_bus_port"),
				at: bus_at,
				rotation: Rotation::Deg0,
				recipe: None,
			},
		];
		let outcome = {
			let mut session = ed.session();
			session.call(Origin::User, Op::Batch { ops })
		};
		let Ok(outcome) = outcome else {
			continue;
		};
		let bus_tile = {
			let session = ed.session();
			let (_, bus) = session
				.blueprint()
				.facility(outcome.facilities[1])
				.expect("bus placed");
			bus.at
		};
		ed.follow_agent(&[outcome]);
		click(ed, x, y, NONE);
		click(ed, bus_tile.x, bus_tile.y, SHIFT);
		return;
	}
	panic!("no free Depot Bus spot for {id} at ({x}, {y})");
}

/// Places `id` directly with a rotation, without the palette or the bus helper.
fn place_rot(ed: &mut Editor, id: &str, x: i32, y: i32, rotation: Rotation) {
	let op = Op::Place {
		sheet: ed.sheet(),
		building: building(id),
		at: Tile::new(x, y),
		rotation,
		recipe: None,
	};
	let outcome = {
		let mut session = ed.session();
		session.call(Origin::User, op)
	}
	.expect("the building fits");
	ed.follow_agent(&[outcome]);
}

/// The first spot tried is behind the part's port, then east and west and the remaining sides.
fn bus_spots(def: &BuildingDef, at: Tile, rotation: Rotation) -> Vec<Tile> {
	let placement = Placement { def, at, rotation };
	let footprint = placement.footprint();
	let port_side = placement.ports().next().map(|port| port.side);
	let mut sides = Vec::new();
	if let Some(behind) = port_side.map(PortSide::opposite) {
		sides.push(behind);
	}
	for side in [PortSide::East, PortSide::West, PortSide::North, PortSide::South] {
		if Some(side) != port_side && !sides.contains(&side) {
			sides.push(side);
		}
	}
	sides
		.into_iter()
		.map(|side| match side {
			PortSide::North => Tile::new(footprint.min.x - 1, footprint.min.y - 4),
			PortSide::South => Tile::new(footprint.min.x - 1, footprint.min.y + footprint.h),
			PortSide::East => Tile::new(footprint.min.x + footprint.w, footprint.min.y - 1),
			PortSide::West => Tile::new(footprint.min.x - 4, footprint.min.y - 1),
		})
		.collect()
}

/// Pump at tile centre (5, 5): its pipe output sits on tile (6, 5), outside (7, 5). Loader at
/// (12, 5): its pipe input sits on tile (11, 5), outside (10, 5).
fn pump_and_loader() -> Editor {
	let mut ed = editor();
	place_building(&mut ed, "fluid_pump", 5, 5);
	place_building(&mut ed, "conduit_inlet", 12, 5);
	ed
}

/// The right edge of the pump's port tile, inside the port's grab zone.
const PUMP_PORT: [f32; 2] = [110.0, 88.0];

fn tiles(path: &[(i32, i32)]) -> Vec<Tile> {
	path.iter().map(|&(x, y)| Tile::new(x, y)).collect()
}

/// The world centre of each tile, as `px` maps them at scale 1 with no pan.
fn centres(path: &[(i32, i32)]) -> Vec<[f32; 2]> {
	path.iter().map(|&(x, y)| px(x, y)).collect()
}

fn selected_conduits(ed: &Editor) -> Vec<ConduitId> {
	ed.selection().conduits().collect()
}

fn selected_tiles(ed: &Editor) -> Vec<(ConduitId, Tile)> {
	ed.selection().segments().collect()
}

/// Drags a pipe from the pump's output to the loader's input, then clears the selection the
/// placements left behind.
fn connect_pump_to_loader(ed: &mut Editor) {
	press(ed, PUMP_PORT, Button::Primary, NONE);
	hover(ed, 11, 5);
	release(ed);
	command(ed, Command::Cancel);
}

/// The oven with four recipes, and its powder recipe: 2 carbon and 1 water every 2 seconds.
const OVEN: &str = "forge_of_the_sky";
const POWDER: &str = "xiranite_from_stabilized_carbon_and_clean_water";

fn unpowered(ed: &Editor) -> Vec<FacilityId> {
	ed.scene().unpowered().map(|placed| placed.id).collect()
}

fn warned(ed: &Editor) -> Vec<FacilityId> {
	ed.scene().warned_facilities().map(|placed| placed.id).collect()
}

fn recipe(id: &str) -> Option<RecipeId> {
	Some(RecipeId(id.to_owned()))
}

const NOTE: CommentId = CommentId(2);

/// Starts a comment on tile (x, y) with the tool, saving `text`.
fn comment_at(ed: &mut Editor, x: i32, y: i32, text: &str) {
	command(ed, Command::ArmComment);
	click(ed, x, y, NONE);
	ed.commit_comment(text.to_owned());
}

fn note_texts(ed: &Editor) -> Vec<(CommentId, Tile, String)> {
	ed.scene()
		.notes()
		.iter()
		.map(|note| (note.id, note.at, note.text.clone()))
		.collect()
}

/// A tier-1 loader at (5, 5), a tier-1 unloader at (20, 5) and a tier-2 one at (30, 5).
fn underground_row() -> Editor {
	let mut ed = editor();
	place_building(&mut ed, "conduit_inlet", 5, 5);
	place_building(&mut ed, "conduit_outlet", 20, 5);
	place_building(&mut ed, "conduit_outlet_manifold", 30, 5);
	ed
}

const LOADER: FacilityId = FacilityId(2);
const UNLOADER: FacilityId = FacilityId(3);
const UNLOADER_T2: FacilityId = FacilityId(4);

fn dangling_tiles(ed: &Editor) -> Vec<Tile> {
	let session = ed.session();
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	protogrid_core::analysis::analyze(sheet, session.catalog())
		.warnings
		.into_iter()
		.filter_map(|warning| match warning {
			protogrid_core::analysis::Warning::DanglingEnd { tile, .. } => Some(tile),
			_ => None,
		})
		.collect()
}

fn draw_run(ed: &mut Editor, from: (i32, i32), to: (i32, i32)) {
	hover(ed, from.0, from.1);
	press(ed, px(from.0, from.1), Button::Primary, NONE);
	hover(ed, to.0, to.1);
	release(ed);
}

fn drawn_tiles(ed: &Editor) -> Vec<Tile> {
	match last_op(ed) {
		Some(Op::Draw { path, .. }) => path.tiles().to_vec(),
		other => panic!("expected a Draw, got {other:?}"),
	}
}

fn conduit_paths(ed: &Editor) -> Vec<Vec<Tile>> {
	ed.scene()
		.conduits()
		.iter()
		.map(|run| run.tiles.clone())
		.collect()
}

fn belt_editor() -> Editor {
	let mut ed = editor();
	key(&mut ed, Key::Char('f'), NONE);
	ed
}

fn delivery(ed: &Editor) -> Delivery {
	let bar = toolbar::toolbar(ed).expect("a selected facility");
	bar.sim
		.and_then(|card| card.delivery)
		.expect("a source in Simulate mode")
}

fn pick_item(ed: &mut Editor, facility: FacilityId, item: Option<&str>) {
	let settings = Settings {
		item: item.map(|id| ItemId(id.to_owned())),
		limit: None,
		environment: None,
		..Settings::default()
	};
	command(ed, Command::Configure { facility, settings });
}

/// An agent places a unit with its top left at tile (50, 30) on a state whose follow switch is `follow`.
fn camera_after_agent_places(follow: bool) -> Camera {
	let (mut ed, changes) = editor_with_changes();
	assert!(!ed.following());
	if follow {
		command(&mut ed, Command::ToggleFollow);
	}
	let agent = AgentTools::new(ed.shared().clone());
	let mut state = State::with_editor(ed, changes);
	let place = json!({"ops": [{"op": "place", "sheet": 1, "building": "refining_unit_solid", "at": {"x": 50, "y": 30}}]});
	agent.call("apply_ops", place).expect("agent applies");
	assert!(state.follow_agents());
	state.editor().camera()
}

/// The tiles of a run that its pieces do not draw: a straight covers its row or column stretch, a
/// corner its own tile. A tile here is in `run.tiles`, so a box selection picks it, but nothing draws
/// it: the invisible but selectable ghost. Every run must also draw at least one piece.
fn ghost_tiles(ed: &Editor) -> Vec<Tile> {
	let covers = |run: &protogrid_app::scene::Run, tile: Tile| {
		let centre = [tile.x as f32 * 16.0 + 8.0, tile.y as f32 * 16.0 + 8.0];
		let on = |value: f32, at: f32| (value - at).abs() < 1.0;
		pieces(&run.points).iter().any(|piece| match *piece {
			Piece::Straight { from, to, .. } => {
				let (x0, x1) = (from[0].min(to[0]), from[0].max(to[0]));
				let (y0, y1) = (from[1].min(to[1]), from[1].max(to[1]));
				(x0..=x1).contains(&centre[0]) && (y0..=y1).contains(&centre[1])
			}
			Piece::Corner { centre: at, .. } => on(at[0], centre[0]) && on(at[1], centre[1]),
		})
	};
	ed.scene()
		.conduits()
		.iter()
		.flat_map(|run| {
			assert!(!pieces(&run.points).is_empty(), "run {:?} draws nothing", run.id);
			run.tiles.iter().copied().filter(|&tile| !covers(run, tile))
		})
		.collect()
}

/// The arrows the editor would draw, as `(facility, tile, heading)`.
fn port_arrows(ed: &Editor) -> Vec<(FacilityId, Tile, PortSide)> {
	ed.port_arrows()
		.into_iter()
		.map(|(id, port, _)| {
			let arrow = PortArrow::of(port);
			(id, arrow.tile, arrow.heading)
		})
		.collect()
}

/// The arrows of one building placed at `at`, as `(tile, heading)`.
fn building_arrows(
	def: &protogrid_core::catalog::BuildingDef,
	at: Tile,
	rotation: Rotation,
) -> Vec<(Tile, PortSide)> {
	Placement { def, at, rotation }
		.ports()
		.map(|port| {
			let arrow = PortArrow::of(port);
			(arrow.tile, arrow.heading)
		})
		.collect()
}
