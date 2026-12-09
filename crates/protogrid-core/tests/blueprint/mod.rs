// SPDX-License-Identifier: MPL-2.0
//! Black-box tests of the blueprint model through `Session`.
//!
//! Ids are allocated from one counter starting at 1, so each scenario's ids are fixed.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::catalog::{
	BuildingDef, BuildingId, Catalog, Category, Flow, Layer, Logistics, PortDef, RecipeDef, RecipeId, Side,
	Size,
};
use protogrid_core::{Error, FacilityId, Op, Origin, PortRef, Rotation, Session, SheetId, Tile, TilePath};

const SHEET: SheetId = SheetId(1);

macro_rules! assert_matches {
	($value:expr, $pattern:pat $(if $guard:expr)?) => {
		let value = &$value;
		assert!(matches!(value, $pattern $(if $guard)?), "unexpected {value:?}");
	};
}

fn port(side: Side, offset: u8, flow: Flow, layer: Layer) -> PortDef {
	PortDef {
		side,
		offset,
		flow,
		layer,
	}
}

fn building(id: &str, w: u8, h: u8, ports: Vec<PortDef>) -> (BuildingId, BuildingDef) {
	let id = BuildingId(id.to_owned());
	(
		id.clone(),
		BuildingDef {
			id,
			name: format!("{w}x{h}"),
			item: None,
			size: Size { w, h },
			ports,
			power_draw: 0,
			power_supply: 0,
			power_reach: 0,
			extraction: None,
			environment: None,
			activation: None,
			passthrough: None,
			cache_slots: None,
			formation_slots: None,
			category: Category::Production,
			sim_only: false,
			outside_only: false,
			logistics: None,
			depot: None,
			storage: None,
			rebuilding: None,
		},
	)
}

fn support_building(
	id: &str,
	w: u8,
	h: u8,
	ports: Vec<PortDef>,
	logistics: Logistics,
) -> (BuildingId, BuildingDef) {
	let (id, mut def) = building(id, w, h, ports);
	def.logistics = Some(logistics);
	(id, def)
}

fn catalog() -> Arc<Catalog> {
	let buildings = [
		// Ports: 0 = belt in on the west, 1 = belt out on the east.
		building(
			"crusher",
			3,
			2,
			vec![
				port(Side::West, 1, Flow::Input, Layer::Belt),
				port(Side::East, 0, Flow::Output, Layer::Belt),
			],
		),
		building("pump", 1, 1, vec![port(Side::East, 0, Flow::Output, Layer::Pipe)]),
		building("tank", 2, 1, vec![port(Side::West, 0, Flow::Input, Layer::Pipe)]),
		building("bin", 1, 1, vec![port(Side::West, 0, Flow::Input, Layer::Belt)]),
		// Three belt inputs west and three belt outputs east, so a body beside it can block one
		// pair while both sides keep a spare port.
		building(
			"duo",
			2,
			3,
			vec![
				port(Side::West, 0, Flow::Input, Layer::Belt),
				port(Side::West, 1, Flow::Input, Layer::Belt),
				port(Side::West, 2, Flow::Input, Layer::Belt),
				port(Side::East, 0, Flow::Output, Layer::Belt),
				port(Side::East, 1, Flow::Output, Layer::Belt),
				port(Side::East, 2, Flow::Output, Layer::Belt),
			],
		),
		support_building(
			"splitter",
			1,
			1,
			vec![
				port(Side::West, 0, Flow::Input, Layer::Belt),
				port(Side::East, 0, Flow::Output, Layer::Belt),
			],
			Logistics::Splitter,
		),
		// A belt bridge owns both channels on its one tile: a run may pass straight through
		// on each axis.
		support_building(
			"belt_bridge",
			1,
			1,
			vec![
				port(Side::North, 0, Flow::Input, Layer::Belt),
				port(Side::South, 0, Flow::Input, Layer::Belt),
				port(Side::West, 0, Flow::Input, Layer::Belt),
				port(Side::East, 0, Flow::Input, Layer::Belt),
				port(Side::South, 0, Flow::Output, Layer::Belt),
				port(Side::North, 0, Flow::Output, Layer::Belt),
				port(Side::East, 0, Flow::Output, Layer::Belt),
				port(Side::West, 0, Flow::Output, Layer::Belt),
			],
			Logistics::Bridge,
		),
	];
	let crush = RecipeDef {
		id: RecipeId("crush_ore".to_owned()),
		building: BuildingId("crusher".to_owned()),
		inputs: Vec::new(),
		outputs: Vec::new(),
		byproduct: None,
		required_environment: None,
		duration_seconds: 1.0,
	};
	Arc::new(Catalog {
		version: "test@1".to_owned(),
		buildings: BTreeMap::from(buildings),
		items: BTreeMap::new(),
		recipes: BTreeMap::from([(crush.id.clone(), crush)]),
		formation: None,
	})
}

fn tile(x: i32, y: i32) -> Tile {
	Tile::new(x, y)
}

fn path(tiles: &[(i32, i32)]) -> TilePath {
	TilePath::new(tiles.iter().map(|&(x, y)| tile(x, y)).collect()).expect("valid path")
}

fn new_session() -> Session {
	let mut session = Session::new(catalog());
	let op = Op::AddSheet {
		name: "main".to_owned(),
		w: 10,
		h: 10,
		margin: None,
	};
	assert_eq!(session.call(Origin::User, op).expect("add sheet").sheets, [SHEET]);
	session
}

fn place_op(building: &str, x: i32, y: i32) -> Op {
	Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: tile(x, y),
		rotation: Rotation::Deg0,
		recipe: None,
	}
}

fn place(session: &mut Session, building: &str, x: i32, y: i32) -> FacilityId {
	session
		.call(Origin::User, place_op(building, x, y))
		.expect("place")
		.facilities[0]
}

fn belt(from: FacilityId, from_port: usize, to: FacilityId, to_port: usize, tiles: &[(i32, i32)]) -> Op {
	Op::Connect {
		layer: Layer::Belt,
		from: PortRef {
			facility: from,
			port: from_port,
		},
		to: PortRef {
			facility: to,
			port: to_port,
		},
		path: path(tiles),
	}
}

fn connected_pair(session: &mut Session) -> (FacilityId, FacilityId) {
	let a = place(session, "crusher", 0, 0);
	let bin = place(session, "bin", 5, 0);
	session
		.call(Origin::User, belt(a, 1, bin, 0, &[(3, 0), (4, 0)]))
		.expect("belt");
	(a, bin)
}

fn out_port(facility: FacilityId, port: usize) -> PortRef {
	PortRef { facility, port }
}

fn place_with_recipe(
	session: &mut Session,
	building: &str,
	x: i32,
	y: i32,
	recipe: &RecipeId,
) -> Result<FacilityId, Error> {
	let op = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: tile(x, y),
		rotation: Rotation::Deg0,
		recipe: Some(recipe.clone()),
	};
	Ok(session.call(Origin::User, op)?.facilities[0])
}

fn recipe_of(session: &Session, facility: FacilityId) -> Option<RecipeId> {
	session
		.blueprint()
		.facility(facility)
		.expect("facility")
		.1
		.recipe
		.clone()
}

mod copies;
mod ops;
mod persistence;
mod placement;
mod routing;
mod sheets;
