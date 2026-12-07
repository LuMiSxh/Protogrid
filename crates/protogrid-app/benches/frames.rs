// SPDX-License-Identifier: MPL-2.0
//! Headless frame cost of a ~770-facility sheet: `Runtime::frame` runs the view (when state changed),
//! layout and paint into instances, with Rune's phase clocks (`frame-profile`) splitting them.
//! GPU upload and presentation are not included. Run: `cargo bench -p protogrid-app --bench frames`.

use std::hint::black_box;
use std::time::Instant;

use protogrid_app::app::{PANE_SIZE, State, WINDOW, poll, view};
use protogrid_app::camera::{DEFAULT_GRID, TILE, WorldRect, tile_rect};
use protogrid_app::editor::{Editor, bundled_session};
use protogrid_app::scene::Scene;
use protogrid_core::catalog::{BuildingId, Layer};
use protogrid_core::{FacilityId, Op, Origin, PortRef, Rotation, Session, SheetId, Tile, TilePath};
use protogrid_mcp::SharedSession;
use rune::{Env, MagnifyEvent, PointerButton, Runtime, WheelEvent};

const FRAMES: usize = 200;
const WARMUP: usize = 10;
const DT: f64 = 1.0 / 60.0;
/// `rune::take_frame_phases` order: View, Commit, Layout, Text, Paint, Apply (wall ms, then CPU ms).
const VIEW: usize = 0;
const LAYOUT: usize = 2;
const PAINT: usize = 4;

type Rt = Runtime<State>;

struct Frame {
	total: f64,
	phases: [f64; 12],
}

type BenchResult<T> = Result<T, Box<dyn std::error::Error>>;

fn place(session: &mut Session, sheet: SheetId, building: &str, x: i32, y: i32) -> BenchResult<FacilityId> {
	let outcome = session.call(
		Origin::User,
		Op::Place {
			sheet,
			building: BuildingId(building.to_owned()),
			at: Tile::new(x, y),
			rotation: Rotation::Deg0,
			recipe: None,
		},
	)?;
	Ok(outcome
		.facilities
		.first()
		.copied()
		.ok_or("place created no facility")?)
}

fn connect(
	session: &mut Session,
	layer: Layer,
	(from, to): (PortRef, PortRef),
	path: [(i32, i32); 2],
) -> BenchResult<()> {
	let tiles = path.iter().map(|&(x, y)| Tile::new(x, y)).collect();
	session.call(
		Origin::User,
		Op::Connect {
			layer,
			from,
			to,
			path: TilePath::new(tiles)?,
		},
	)?;
	Ok(())
}

/// A row of fluid tanks piped end to end, under a grid of refining units chained belt-to-belt
/// down each column with a control port in every gap: 770 facilities and 380 conduits.
fn populate(session: &mut Session, sheet: SheetId) -> BenchResult<()> {
	let port = |facility, port| PortRef { facility, port };
	let mut previous = None;
	for i in 0..16 {
		let x = 5 * i;
		let tank = place(session, sheet, "fluid_tank", x, 0)?;
		if let Some(before) = previous {
			let ends = (port(before, 1), port(tank, 0));
			connect(session, Layer::Pipe, ends, [(x - 2, 1), (x - 1, 1)])?;
		}
		previous = Some(tank);
	}
	let mut above: Vec<Option<FacilityId>> = vec![None; 26];
	for y in (5..=75).step_by(5) {
		for (column, slot) in above.iter_mut().enumerate() {
			let x = 3 * column as i32;
			let unit = place(session, sheet, "refining_unit_solid", x, y)?;
			if let Some(upstream) = *slot {
				place(session, sheet, "item_control_port", x + 1, y - 2)?;
				let ends = (port(upstream, 3), port(unit, 0));
				connect(session, Layer::Belt, ends, [(x, y - 2), (x, y - 1)])?;
			}
			*slot = Some(unit);
		}
	}
	Ok(())
}

fn new_runtime() -> BenchResult<Rt> {
	let (mut session, sheet) = bundled_session()?;
	populate(&mut session, sheet)?;
	let (shared, changes) = SharedSession::new(session, || {});
	let mut rt = Runtime::new(
		State::with_editor(Editor::new(shared, sheet, PANE_SIZE), changes),
		view,
		WINDOW,
		Env::new(true, 1.0),
	);
	rt.poll = Some(poll);
	rt.frame(0.0);
	Ok(rt)
}

/// Zooms about the window centre until the scale reaches `target`.
fn zoom_to(rt: &mut Rt, target: f32) {
	let centre = (WINDOW.0 / 2.0, WINDOW.1 / 2.0);
	for _ in 0..200 {
		let scale = rt.state.editor().camera().scale;
		if (scale - target).abs() / target < 0.02 {
			break;
		}
		let delta = if scale < target { 0.1 } else { -0.1 };
		rt.magnify_event(MagnifyEvent::new(delta).at(centre.0, centre.1));
		rt.frame(DT);
	}
	rt.pointer_move(centre.0, centre.1);
	rt.frame(DT);
}

/// Runs `step` then one frame, `FRAMES` times, timing the frame only.
fn measure(rt: &mut Rt, mut step: impl FnMut(&mut Rt, usize)) -> Vec<Frame> {
	let mut frames = Vec::with_capacity(FRAMES);
	for i in 0..WARMUP + FRAMES {
		step(rt, i);
		rune::take_frame_phases();
		let start = Instant::now();
		rt.frame(DT);
		let total = start.elapsed().as_secs_f64() * 1000.0;
		if i >= WARMUP {
			frames.push(Frame {
				total,
				phases: rune::take_frame_phases(),
			});
		}
	}
	frames
}

fn percentile(mut values: Vec<f64>, p: f64) -> f64 {
	values.sort_by(f64::total_cmp);
	values[((values.len() - 1) as f64 * p).round() as usize]
}

fn report(name: &str, frames: &[Frame]) {
	let col = |f: &dyn Fn(&Frame) -> f64| {
		let v: Vec<f64> = frames.iter().map(f).collect();
		format!("{:6.2} / {:6.2}", percentile(v.clone(), 0.5), percentile(v, 0.95))
	};
	println!(
		"{name:<22} total {} | view {} | layout {} | paint {}",
		col(&|f| f.total),
		col(&|f| f.phases[VIEW]),
		col(&|f| f.phases[LAYOUT]),
		col(&|f| f.phases[PAINT]),
	);
}

/// A screen point over an empty tile, away from the window edges.
fn empty_point(rt: &Rt) -> (f32, f32) {
	let editor = rt.state.editor();
	let camera = editor.camera();
	for y in (0..DEFAULT_GRID).rev() {
		for x in 0..DEFAULT_GRID {
			let tile = Tile::new(x, y);
			let [wx, wy, _, _] = tile_rect(tile);
			let (sx, sy) = (
				camera.pan[0] + (wx + TILE / 2.0) * camera.scale,
				camera.pan[1] + (wy + TILE / 2.0) * camera.scale,
			);
			let inside = (300.0..WINDOW.0 - 300.0).contains(&sx) && (100.0..WINDOW.1 - 300.0).contains(&sy);
			if inside && editor.scene().facility_at(tile).is_none() {
				return (sx, sy);
			}
		}
	}
	(WINDOW.0 / 2.0, WINDOW.1 / 2.0)
}

fn hover(rt: &mut Rt) -> Vec<Frame> {
	let (cx, cy) = (WINDOW.0 / 2.0, WINDOW.1 / 2.0);
	let step = 2.0 * rt.state.editor().camera().scale * TILE;
	measure(rt, |rt, i| rt.pointer_move(cx + (i % 2) as f32 * step, cy))
}

fn pan(rt: &mut Rt) -> Vec<Frame> {
	let (cx, cy) = (WINDOW.0 / 2.0, WINDOW.1 / 2.0);
	rt.pointer_move(cx, cy);
	rt.button_down(cx, cy, PointerButton::Secondary);
	rt.frame(DT);
	let frames = measure(rt, |rt, i| {
		rt.pointer_move(
			cx + 4.0 * (i + 1) as f32 % 300.0 + 8.0,
			cy + 2.0 * (i + 1) as f32 % 150.0,
		)
	});
	rt.button_up(cx, cy, PointerButton::Secondary);
	frames
}

fn wheel_pan(rt: &mut Rt) -> Vec<Frame> {
	measure(rt, |rt, i| {
		let sign = if i % 40 < 20 { 1.0 } else { -1.0 };
		rt.wheel_event(
			WheelEvent::new(6.0 * sign, 3.0 * sign)
				.at(600.0, 400.0)
				.precise(true),
		);
	})
}

fn zoom(rt: &mut Rt) -> Vec<Frame> {
	measure(rt, |rt, i| {
		let delta = if i % 2 == 0 { 0.04 } else { -0.04 };
		rt.magnify_event(MagnifyEvent::new(delta).at(600.0, 400.0));
	})
}

fn wheel_zoom(rt: &mut Rt) -> Vec<Frame> {
	measure(rt, |rt, i| {
		if i % 6 == 0 {
			let sign = if i % 48 < 24 { -1.0 } else { 1.0 };
			rt.wheel_event(WheelEvent::new(0.0, 40.0 * sign).at(600.0, 400.0));
		}
	})
}

fn box_select(rt: &mut Rt) -> Vec<Frame> {
	let (sx, sy) = empty_point(rt);
	rt.pointer_move(sx, sy);
	rt.frame(DT);
	rt.button_down(sx, sy, PointerButton::Primary);
	rt.frame(DT);
	let frames = measure(rt, |rt, i| {
		rt.pointer_move(sx + 20.0 + (i % 200) as f32, sy + 20.0 + (i % 100) as f32)
	});
	rt.button_up(sx + 100.0, sy + 50.0, PointerButton::Primary);
	frames
}

/// The window point at the centre of the element with `key`, as of the last frame.
fn centre_of(rt: &Rt, key: &str) -> BenchResult<(f32, f32)> {
	let [x, y, w, h] = rt
		.elements()
		.into_iter()
		.find(|element| element.key.as_deref() == Some(key))
		.ok_or_else(|| format!("no element keyed {key}"))?
		.rect;
	Ok((x + w / 2.0, y + h / 2.0))
}

fn click(rt: &mut Rt, key: &str) -> BenchResult<()> {
	let (x, y) = centre_of(rt, key)?;
	rt.pointer_move(x, y);
	rt.frame(DT);
	rt.button_down(x, y, PointerButton::Primary);
	rt.frame(DT);
	rt.button_up(x, y, PointerButton::Primary);
	rt.frame(DT);
	Ok(())
}

/// Hovers back and forth over the canvas, so every frame rebuilds the view with a right tab open.
fn tab_hover(rt: &mut Rt, tab: &str) -> BenchResult<Vec<Frame>> {
	click(rt, tab)?;
	Ok(hover(rt))
}

/// Simulate mode on and ten game seconds stepped, so the Stats tab has samples to draw.
fn simulate(rt: &mut Rt) -> BenchResult<()> {
	click(rt, "simulate-toggle")?;
	click(rt, "sim-10s")
}

fn time_ns(iterations: usize, mut f: impl FnMut(usize)) -> f64 {
	let start = Instant::now();
	(0..iterations).for_each(&mut f);
	start.elapsed().as_secs_f64() * 1e9 / iterations as f64
}

fn picking(scene: &Scene) {
	let tile = |i: usize| {
		Tile::new(
			(i * 7 % DEFAULT_GRID as usize) as i32,
			(i * 13 % DEFAULT_GRID as usize) as i32,
		)
	};
	let at = time_ns(200_000, |i| {
		black_box(scene.facility_at(tile(i)));
	});
	let rect = |i: usize| -> WorldRect { [(i % 40) as f32 * TILE, (i % 30) as f32 * TILE, 400.0, 300.0] };
	let region = time_ns(20_000, |i| {
		black_box(scene.in_rect(rect(i)));
	});
	println!(
		"pick: facility_at {at:.0} ns/call, in_rect(25x19 tiles) {:.2} us/call",
		region / 1000.0
	);
}

fn main() -> BenchResult<()> {
	let rt = new_runtime()?;
	let scene = rt.state.editor().scene();
	println!(
		"scene: {} facilities, {} conduits, {} drawable items (facilities + labels + conduit segments)",
		scene.facilities().len(),
		scene.conduits().len(),
		scene.item_count()
	);
	println!(
		"frame ms, median / p95, {FRAMES} frames per row, headless, {} build\n",
		if cfg!(debug_assertions) {
			"DEBUG"
		} else {
			"release"
		}
	);

	let start = Instant::now();
	new_runtime()?;
	println!(
		"cold first frame (view + all layers): {:.1} ms\n",
		start.elapsed().as_secs_f64() * 1000.0
	);

	for target in [0.625, 1.0, 2.0, 4.0] {
		let mut rt = new_runtime()?;
		zoom_to(&mut rt, target);
		println!(
			"-- zoom {:.2} ({} GPU instances)",
			rt.state.editor().camera().scale,
			rt.instances.len()
		);
		report("hover (view rebuild)", &hover(&mut rt));
		report("box select drag", &box_select(&mut rt));
		report("right-drag pan (live)", &pan(&mut rt));
		report("precise wheel pan", &wheel_pan(&mut rt));
		report("pinch zoom", &zoom(&mut rt));
		report("wheel zoom (eased)", &wheel_zoom(&mut rt));
	}
	let mut rt = new_runtime()?;
	simulate(&mut rt)?;
	println!("-- right tabs open, simulation stepped");
	report("hover, supply tab", &tab_hover(&mut rt, "tab-supply")?);
	report("hover, stats tab", &tab_hover(&mut rt, "tab-stats")?);
	println!();
	picking(rt.state.editor().scene());
	Ok(())
}
