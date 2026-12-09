// SPDX-License-Identifier: MPL-2.0
//! Bridges, splitters and convergers: which crossings are legal and what the router may cross.
//!
//! Every scenario runs on a 12x12 sheet. Ids come from one counter, so facilities are numbered in
//! placement order.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::catalog::{
	BuildingDef, BuildingId, Catalog, Category, Flow, Layer, Logistics, PortDef, Side, Size,
};
use protogrid_core::{Error, FacilityId, Op, Origin, PortRef, Rotation, Session, SheetId, Tile, TilePath};

const SHEET: SheetId = SheetId(1);
const N: Side = Side::North;
const S: Side = Side::South;
const SIDES: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

macro_rules! assert_matches {
	($value:expr, $pattern:pat $(if $guard:expr)?) => {
		let value = &$value;
		assert!(matches!(value, $pattern $(if $guard)?), "unexpected {value:?}");
	};
}

fn def(id: &str, logistics: Option<Logistics>, ports: Vec<PortDef>) -> (BuildingId, BuildingDef) {
	let id = BuildingId(id.to_owned());
	(
		id.clone(),
		BuildingDef {
			name: id.0.clone(),
			id,
			size: Size { w: 1, h: 1 },
			item: None,
			ports,
			power_draw: 0,
			power_supply: 0,
			power_reach: 0,
			depot: None,
			extraction: None,
			environment: None,
			activation: None,
			passthrough: None,
			cache_slots: None,
			formation_slots: None,
			category: Category::Production,
			sim_only: false,
			outside_only: false,
			logistics,
			storage: None,
			rebuilding: None,
		},
	)
}

fn port(side: Side, flow: Flow, layer: Layer) -> PortDef {
	PortDef {
		side,
		offset: 0,
		flow,
		layer,
	}
}

/// One port per side, in the order north, east, south, west.
fn all_sides(flow: Flow, layer: Layer) -> Vec<PortDef> {
	SIDES.map(|side| port(side, flow, layer)).to_vec()
}

/// The shapes of the game's units: a bridge passes straight on both axes, a splitter takes north
/// and gives east, south and west, a converger takes west, north and east and gives south.
fn unit_ports(role: Logistics, layer: Layer) -> Vec<PortDef> {
	let (i, o) = (Flow::Input, Flow::Output);
	let spec: [(Side, Flow); 4] = match role {
		Logistics::Splitter => [
			(Side::North, i),
			(Side::East, o),
			(Side::South, o),
			(Side::West, o),
		],
		Logistics::Converger => [
			(Side::West, i),
			(Side::North, i),
			(Side::East, i),
			(Side::South, o),
		],
		_ => [
			(Side::North, i),
			(Side::South, o),
			(Side::West, i),
			(Side::East, o),
		],
	};
	spec.map(|(side, flow)| port(side, flow, layer)).to_vec()
}

fn catalog() -> Arc<Catalog> {
	let mut buildings = vec![
		def("src", None, all_sides(Flow::Output, Layer::Belt)),
		def("sink", None, all_sides(Flow::Input, Layer::Belt)),
		def("psrc", None, all_sides(Flow::Output, Layer::Pipe)),
		def("psink", None, all_sides(Flow::Input, Layer::Pipe)),
		def("wall", None, vec![port(Side::North, Flow::Input, Layer::Belt)]),
		def(
			"item_control_port",
			None,
			vec![
				port(N, Flow::Input, Layer::Belt),
				port(S, Flow::Output, Layer::Belt),
			],
		),
		def(
			"pipe_control_port",
			None,
			vec![
				port(N, Flow::Input, Layer::Pipe),
				port(S, Flow::Output, Layer::Pipe),
			],
		),
	];
	for (name, role) in [
		("bridge", Logistics::Bridge),
		("splitter", Logistics::Splitter),
		("converger", Logistics::Converger),
	] {
		buildings.push(def(name, Some(role), unit_ports(role, Layer::Belt)));
		buildings.push(def(
			&format!("p{name}"),
			Some(role),
			unit_ports(role, Layer::Pipe),
		));
	}
	Arc::new(Catalog {
		version: "test@1".to_owned(),
		buildings: BTreeMap::from_iter(buildings),
		items: BTreeMap::new(),
		recipes: BTreeMap::new(),
		formation: None,
	})
}

struct World {
	session: Session,
}

impl World {
	fn new() -> Self {
		let mut session = Session::new(catalog());
		let op = Op::AddSheet {
			name: "main".to_owned(),
			w: 12,
			h: 12,
			margin: None,
		};
		session.call(Origin::User, op).expect("add sheet");
		Self { session }
	}

	fn place(&mut self, building: &str, x: i32, y: i32) -> FacilityId {
		let op = Op::Place {
			sheet: SHEET,
			building: BuildingId(building.to_owned()),
			at: Tile::new(x, y),
			rotation: Rotation::Deg0,
			recipe: None,
		};
		self.session.call(Origin::User, op).expect("place").facilities[0]
	}

	/// Connects output port `from_side` of `from` to input port `to_side` of `to`; the units
	/// above list their ports in their own order, so the index is looked up by side and flow.
	fn connect(
		&mut self,
		layer: Layer,
		(from, from_side): (FacilityId, Side),
		(to, to_side): (FacilityId, Side),
		tiles: &[(i32, i32)],
	) -> Result<(), Error> {
		let op = Op::Connect {
			layer,
			from: self.port(from, from_side, Flow::Output),
			to: self.port(to, to_side, Flow::Input),
			path: TilePath::new(tiles.iter().map(|&(x, y)| Tile::new(x, y)).collect()).expect("path"),
		};
		self.session.call(Origin::User, op).map(|_| ())
	}

	fn port(&self, facility: FacilityId, side: Side, flow: Flow) -> PortRef {
		let (_, placed) = self.session.blueprint().facility(facility).expect("facility");
		let def = self
			.session
			.catalog()
			.building(&placed.building)
			.expect("building");
		let port = def
			.ports
			.iter()
			.position(|port| port.side == side && port.flow == flow)
			.expect("port");
		PortRef { facility, port }
	}

	fn route(&self, from: (FacilityId, Side), to: (FacilityId, Side)) -> Result<Vec<(i32, i32)>, Error> {
		let (a, b) = (
			self.port(from.0, from.1, Flow::Output),
			self.port(to.0, to.1, Flow::Input),
		);
		let connection = self
			.session
			.blueprint()
			.connection(self.session.catalog(), a, b)?;
		Ok(connection.path.tiles().iter().map(|t| (t.x, t.y)).collect())
	}
}

const E: Side = Side::East;
const W: Side = Side::West;

/// A belt west to east along row 5 and a belt north to south along column 5, crossing at (5, 5).
fn cross_belts(world: &mut World, crossing: &str) -> (Result<(), Error>, Result<(), Error>) {
	let hl = world.place("src", 3, 5);
	let hr = world.place("sink", 7, 5);
	let vt = world.place("src", 5, 3);
	let vb = world.place("sink", 5, 7);
	if !crossing.is_empty() {
		world.place(crossing, 5, 5);
	}
	let first = world.connect(Layer::Belt, (hl, E), (hr, W), &[(4, 5), (5, 5), (6, 5)]);
	let second = world.connect(Layer::Belt, (vt, S), (vb, N), &[(5, 4), (5, 5), (5, 6)]);
	(first, second)
}

#[test]
fn belts_cross_through_a_belt_bridge() {
	let mut world = World::new();
	let (first, second) = cross_belts(&mut world, "bridge");
	assert_matches!(first, Ok(()));
	assert_matches!(second, Ok(()));
}

#[test]
fn belts_cannot_cross_without_a_bridge() {
	let mut world = World::new();
	let (first, second) = cross_belts(&mut world, "");
	assert_matches!(first, Ok(()));
	assert_matches!(
		second,
		Err(Error::TileOccupied { layer: Layer::Belt, tile, .. }) if *tile == Tile::new(5, 5)
	);
}

/// Draws a free belt run along `tiles`.
fn draw(world: &mut World, tiles: &[(i32, i32)]) -> Result<(), Error> {
	let op = Op::Draw {
		sheet: SHEET,
		layer: Layer::Belt,
		from: None,
		to: None,
		path: TilePath::new(tiles.iter().map(|&(x, y)| Tile::new(x, y)).collect()).expect("path"),
	};
	world.session.call(Origin::User, op).map(|_| ())
}

#[test]
fn two_belts_cannot_share_a_bridge_axis() {
	let mut world = World::new();
	world.place("bridge", 5, 5);
	assert_matches!(draw(&mut world, &[(4, 5), (5, 5)]), Ok(()));
	assert_matches!(
		draw(&mut world, &[(5, 5), (6, 5)]),
		Err(Error::BridgeAxisTaken { first, second, tile })
			if (first.0, second.0, *tile) == (3, 4, Tile::new(5, 5))
	);
}

#[test]
fn a_bridge_passes_one_belt_per_axis() {
	let mut world = World::new();
	world.place("bridge", 5, 5);
	assert_matches!(draw(&mut world, &[(4, 5), (5, 5)]), Ok(()));
	assert_matches!(draw(&mut world, &[(5, 4), (5, 5)]), Ok(()));
}

#[test]
fn a_belt_cannot_turn_on_a_bridge() {
	let mut world = World::new();
	let src = world.place("src", 3, 5);
	let sink = world.place("sink", 5, 7);
	world.place("bridge", 5, 5);
	let bent = world.connect(Layer::Belt, (src, E), (sink, N), &[(4, 5), (5, 5), (5, 6)]);
	assert_matches!(bent, Err(Error::BridgeBend { tile, .. }) if *tile == Tile::new(5, 5));
}

#[test]
fn a_belt_cannot_run_over_a_belt_splitter() {
	let mut world = World::new();
	let src = world.place("src", 3, 5);
	let sink = world.place("sink", 7, 5);
	let splitter = world.place("splitter", 5, 5);
	let result = world.connect(Layer::Belt, (src, E), (sink, W), &[(4, 5), (5, 5), (6, 5)]);
	assert_matches!(
		result,
		Err(Error::BlockedByFacility { facility, tile, .. }) if *facility == splitter && *tile == Tile::new(5, 5)
	);
}

#[test]
fn a_belt_and_a_pipe_share_a_free_tile() {
	let mut world = World::new();
	let (src, sink) = (world.place("src", 3, 5), world.place("sink", 7, 5));
	let (psrc, psink) = (world.place("psrc", 5, 3), world.place("psink", 5, 7));
	let belt = world.connect(Layer::Belt, (src, E), (sink, W), &[(4, 5), (5, 5), (6, 5)]);
	let pipe = world.connect(Layer::Pipe, (psrc, S), (psink, N), &[(5, 4), (5, 5), (5, 6)]);
	assert_matches!(belt, Ok(()));
	assert_matches!(pipe, Ok(()));
}

#[test]
fn a_pipe_runs_over_belt_units_straight_and_bent() {
	for unit in ["bridge", "splitter", "converger", "item_control_port"] {
		let mut world = World::new();
		let (psrc, psink) = (world.place("psrc", 3, 5), world.place("psink", 7, 5));
		world.place(unit, 5, 5);
		let straight = world.connect(Layer::Pipe, (psrc, E), (psink, W), &[(4, 5), (5, 5), (6, 5)]);
		assert_matches!(straight, Ok(()));
	}
	for unit in ["bridge", "splitter", "converger", "item_control_port"] {
		let mut world = World::new();
		let (psrc, psink) = (world.place("psrc", 3, 5), world.place("psink", 5, 7));
		world.place(unit, 5, 5);
		let bent = world.connect(Layer::Pipe, (psrc, E), (psink, N), &[(4, 5), (5, 5), (5, 6)]);
		assert!(bent.is_ok(), "{unit}: {bent:?}");
	}
}

#[test]
fn a_belt_cannot_run_over_pipe_units() {
	for unit in ["pbridge", "psplitter", "pconverger"] {
		let mut world = World::new();
		let (src, sink) = (world.place("src", 3, 5), world.place("sink", 7, 5));
		let facility = world.place(unit, 5, 5);
		let result = world.connect(Layer::Belt, (src, E), (sink, W), &[(4, 5), (5, 5), (6, 5)]);
		assert_matches!(
			result,
			Err(Error::BlockedByFacility { facility: blocker, tile, .. })
				if *blocker == facility && *tile == Tile::new(5, 5)
		);
	}
}

#[test]
fn pipes_cross_through_a_pipe_bridge_and_not_over_a_pipe_splitter() {
	let mut world = World::new();
	let (ha, hb) = (world.place("psrc", 3, 5), world.place("psink", 7, 5));
	let (va, vb) = (world.place("psrc", 5, 3), world.place("psink", 5, 7));
	world.place("pbridge", 5, 5);
	let horizontal = world.connect(Layer::Pipe, (ha, E), (hb, W), &[(4, 5), (5, 5), (6, 5)]);
	let vertical = world.connect(Layer::Pipe, (va, S), (vb, N), &[(5, 4), (5, 5), (5, 6)]);
	assert_matches!(horizontal, Ok(()));
	assert_matches!(vertical, Ok(()));

	let mut world = World::new();
	let (a, b) = (world.place("psrc", 3, 5), world.place("psink", 7, 5));
	let splitter = world.place("psplitter", 5, 5);
	let blocked = world.connect(Layer::Pipe, (a, E), (b, W), &[(4, 5), (5, 5), (6, 5)]);
	assert_matches!(blocked, Err(Error::BlockedByFacility { facility, .. }) if *facility == splitter);
}

#[test]
fn a_splitter_feeds_two_outputs_and_a_converger_merges_two_inputs() {
	let mut world = World::new();
	let src = world.place("src", 5, 3);
	let splitter = world.place("splitter", 5, 5);
	let (east, south) = (world.place("sink", 7, 5), world.place("sink", 5, 7));
	assert_matches!(
		world.connect(Layer::Belt, (src, S), (splitter, N), &[(5, 4)]),
		Ok(())
	);
	assert_matches!(
		world.connect(Layer::Belt, (splitter, E), (east, W), &[(6, 5)]),
		Ok(())
	);
	assert_matches!(
		world.connect(Layer::Belt, (splitter, S), (south, N), &[(5, 6)]),
		Ok(())
	);

	let mut world = World::new();
	let (west, north) = (world.place("src", 3, 5), world.place("src", 5, 3));
	let converger = world.place("converger", 5, 5);
	let sink = world.place("sink", 5, 7);
	assert_matches!(
		world.connect(Layer::Belt, (west, E), (converger, W), &[(4, 5)]),
		Ok(())
	);
	assert_matches!(
		world.connect(Layer::Belt, (north, S), (converger, N), &[(5, 4)]),
		Ok(())
	);
	assert_matches!(
		world.connect(Layer::Belt, (converger, S), (sink, N), &[(5, 6)]),
		Ok(())
	);
}

/// The conduits of the sheet as `(from port, to port, tiles)`, ordered by their first tile.
type Pieces = Vec<(Option<PortRef>, Option<PortRef>, Vec<(i32, i32)>)>;

fn pieces(world: &World) -> Pieces {
	let sheet = world.session.blueprint().sheet(SHEET).expect("sheet");
	let mut pieces: Pieces = sheet
		.conduits
		.values()
		.map(|c| (c.from, c.to, c.path.tiles().iter().map(|t| (t.x, t.y)).collect()))
		.collect();
	pieces.sort_by_key(|(_, _, tiles)| tiles[0]);
	pieces
}

/// A run of `layer` conduit between two end buildings on row 5, drawn from `from` to `to` over
/// the tiles between them, then `unit` dropped on tile (5, 5). Returns the unit, the end facilities
/// and the pieces before the drop.
fn drop_on_run(
	layer: Layer,
	(source, sink): (&str, &str),
	((from_x, to_x), unit): ((i32, i32), &str),
) -> (World, FacilityId, [FacilityId; 2], Pieces) {
	let mut world = World::new();
	let (a, b) = (world.place(source, from_x, 5), world.place(sink, to_x, 5));
	let (out, inn) = if from_x < to_x { (E, W) } else { (W, E) };
	let step = (to_x - from_x).signum();
	let tiles: Vec<(i32, i32)> = (1..(to_x - from_x).abs())
		.map(|i| (from_x + i * step, 5))
		.collect();
	world.connect(layer, (a, out), (b, inn), &tiles).expect("connect");
	let before = pieces(&world);
	let conduit = *world
		.session
		.blueprint()
		.sheet(SHEET)
		.expect("sheet")
		.conduits
		.keys()
		.next()
		.expect("conduit");
	let op = Op::Insert {
		conduit,
		building: BuildingId(unit.to_owned()),
		at: Tile::new(5, 5),
		rotation: Rotation::Deg0,
	};
	let placed = world.session.call(Origin::User, op).expect("insert").facilities[0];
	(world, placed, [a, b], before)
}

fn link(facility: FacilityId, port: usize) -> Option<PortRef> {
	Some(PortRef { facility, port })
}

#[test]
fn a_control_port_dropped_on_a_belt_joins_both_halves_along_the_flow() {
	let (mut world, unit, [src, sink], before) =
		drop_on_run(Layer::Belt, ("src", "sink"), ((3, 7), "item_control_port"));
	assert_eq!(
		pieces(&world),
		[
			(link(src, 1), link(unit, 0), vec![(4, 5)]),
			(link(unit, 1), link(sink, 3), vec![(6, 5)]),
		]
	);
	world.session.undo().expect("undo");
	assert_eq!(pieces(&world), before);
	assert!(world.session.blueprint().facility(unit).is_none());
}

#[test]
fn a_bridge_dropped_on_a_westward_belt_lets_the_run_pass_through() {
	let (world, unit, [src, sink], _) = drop_on_run(Layer::Belt, ("src", "sink"), ((7, 3), "bridge"));
	assert_eq!(
		pieces(&world),
		[
			(link(unit, 1), link(sink, 1), vec![(4, 5)]),
			(link(src, 3), link(unit, 0), vec![(6, 5)]),
		]
	);
}

#[test]
fn a_pipe_splitter_dropped_on_a_pipe_takes_its_input_from_upstream() {
	let (world, unit, [src, sink], _) = drop_on_run(Layer::Pipe, ("psrc", "psink"), ((3, 7), "psplitter"));
	assert_eq!(
		pieces(&world),
		[
			(link(src, 1), link(unit, 0), vec![(4, 5)]),
			(link(unit, 2), link(sink, 3), vec![(6, 5)]),
		]
	);
}

#[test]
fn a_belt_unit_cannot_be_dropped_on_a_pipe() {
	let mut world = World::new();
	let (a, b) = (world.place("psrc", 3, 5), world.place("psink", 7, 5));
	world
		.connect(Layer::Pipe, (a, E), (b, W), &[(4, 5), (5, 5), (6, 5)])
		.expect("connect");
	let conduit = *world
		.session
		.blueprint()
		.sheet(SHEET)
		.expect("sheet")
		.conduits
		.keys()
		.next()
		.expect("conduit");
	let op = Op::Insert {
		conduit,
		building: BuildingId("bridge".to_owned()),
		at: Tile::new(5, 5),
		rotation: Rotation::Deg0,
	};
	assert_matches!(
		world.session.call(Origin::User, op),
		Err(Error::NotInsertable { .. })
	);
}

#[test]
fn the_router_goes_through_a_bridge_on_its_free_axis() {
	let mut world = World::new();
	let (top, bottom) = (world.place("src", 5, 2), world.place("sink", 5, 8));
	let (src, sink) = (world.place("src", 3, 5), world.place("sink", 7, 5));
	world.place("bridge", 5, 5);
	let down = world.connect(
		Layer::Belt,
		(top, S),
		(bottom, N),
		&[(5, 3), (5, 4), (5, 5), (5, 6), (5, 7)],
	);
	assert_matches!(down, Ok(()));
	assert_eq!(
		world.route((src, E), (sink, W)).expect("route"),
		[(4, 5), (5, 5), (6, 5)]
	);
}

#[test]
fn the_router_jumps_a_run_of_adjacent_bridges() {
	let mut world = World::new();
	let (src, sink) = (world.place("src", 3, 5), world.place("sink", 8, 5));
	world.place("bridge", 5, 5);
	world.place("bridge", 6, 5);
	assert_eq!(
		world.route((src, E), (sink, W)).expect("route"),
		[(4, 5), (5, 5), (6, 5), (7, 5)]
	);
}

#[test]
fn the_router_crosses_the_other_layer_but_not_pipe_units() {
	let mut world = World::new();
	let (src, sink) = (world.place("src", 3, 5), world.place("sink", 7, 5));
	let (psrc, psink) = (world.place("psrc", 5, 2), world.place("psink", 5, 8));
	world
		.connect(
			Layer::Pipe,
			(psrc, S),
			(psink, N),
			&[(5, 3), (5, 4), (5, 5), (5, 6), (5, 7)],
		)
		.expect("pipe");
	assert_eq!(
		world.route((src, E), (sink, W)).expect("route"),
		[(4, 5), (5, 5), (6, 5)]
	);

	let mut world = World::new();
	let (src, sink) = (world.place("src", 3, 5), world.place("sink", 7, 5));
	world.place("psplitter", 5, 5);
	let detour = world.route((src, E), (sink, W)).expect("route");
	assert_eq!(detour.len(), 5);
	assert!(!detour.contains(&(5, 5)), "{detour:?}");
}

#[test]
fn the_router_passes_a_pipe_over_a_belt_splitter() {
	let mut world = World::new();
	let (psrc, psink) = (world.place("psrc", 3, 5), world.place("psink", 7, 5));
	world.place("splitter", 5, 5);
	assert_eq!(
		world.route((psrc, E), (psink, W)).expect("route"),
		[(4, 5), (5, 5), (6, 5)]
	);
}

#[test]
fn the_bundled_catalog_marks_the_logistics_units() {
	let catalog = Catalog::bundled().expect("bundled catalog");
	let role = |id: &str| {
		catalog
			.building(&BuildingId(id.to_owned()))
			.unwrap_or_else(|| panic!("{id} in catalog"))
			.logistics
	};
	assert_eq!(role("belt_bridge"), Some(Logistics::Bridge));
	assert_eq!(role("pipe_bridge"), Some(Logistics::Bridge));
	assert_eq!(role("splitter"), Some(Logistics::Splitter));
	assert_eq!(role("pipe_splitter"), Some(Logistics::Splitter));
	assert_eq!(role("converger"), Some(Logistics::Converger));
	assert_eq!(role("pipe_converger"), Some(Logistics::Converger));
	assert_eq!(role("conduit_inlet"), Some(Logistics::UndergroundInlet));
	assert_eq!(
		role("conduit_outlet_manifold"),
		Some(Logistics::UndergroundOutlet)
	);
	assert_eq!(role("item_control_port"), None);
	assert_eq!(role("refining_unit"), None);
}

#[test]
fn a_belt_runs_under_a_pipe_control_port() {
	let mut world = World::new();
	let (src, sink) = (world.place("src", 3, 5), world.place("sink", 7, 5));
	world.place("pipe_control_port", 5, 5);
	let result = world.connect(Layer::Belt, (src, E), (sink, W), &[(4, 5), (5, 5), (6, 5)]);
	assert_matches!(result, Ok(()));
}
