// SPDX-License-Identifier: MPL-2.0
//! The tick simulation against the bundled game catalog: exact item motion, and rates that match the
//! steady-state solver once the layout has warmed up.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::catalog::{BuildingDef, BuildingId, Catalog, Depot, ItemId, RecipeId, Side};
use protogrid_core::sim::{STARVE_AFTER_TICKS, Status, TICKS_PER_SECOND, TickSim};
use protogrid_core::{
	ConduitId, FacilityId, Op, Origin, Placement, PortRef, Rotation, Scenario, Session, Settings, SheetId,
	Tile,
};

const SHEET: SheetId = SheetId(1);
const POWDER: &str = "item_carbon_enr_powder";
const BAR: &str = "item_carbon_enr";
const IRON: &str = "item_iron_powder";
/// One run takes a powder and makes a bar in two seconds: 30 a minute at full speed.
const RECIPE: &str = "furnance_carbon_enr_1";
/// Three flour per rye, so a clogged output holds 48, not 50.
const FLOUR_RECIPE: &str = "grinder_Ingredient_flour_1";
/// One ore and one water make one nugget and one sewage in two seconds.
const COPPER_RECIPE: &str = "furnance_copper_nugget_1";
/// Two gases make two clean gas and one turbid byproduct in two seconds.
const GAS_RECIPE: &str = "gas_reactor_gas_copper_bright_clear_1";
const COPPER_ORE: &str = "item_copper_ore";
const WATER: &str = "item_liquid_water";
const NUGGET: &str = "item_copper_nugget";
const SEWAGE: &str = "item_liquid_sewage";
const RYE: &str = "item_plant_sp_1";
const FLOUR: &str = "item_Ingredient_flour_1";
const CLEAN_GAS: &str = "item_gas_copper_bright_clear";
const TURBID_GAS: &str = "item_gas_copper_bright_turbid";
const GAS_A: &str = "item_gas_copper_enr_heng";
const GAS_B: &str = "item_gas_xiranite_enr_heng";
/// Two furnace recipes that differ in the plant they take and make the same carbon material.
const MOSS_RECIPE: &str = "furnance_carbon_material_1";
const MOSS_RECIPE_2: &str = "furnance_carbon_material_2";
const MOSS: &str = "item_plant_moss_1";
const MOSS_2: &str = "item_plant_moss_2";
const CARBON: &str = "item_carbon_mtl";

const UNLOADER_OUT: usize = 0;
const LOADER_IN: usize = 0;
const MACHINE_IN: usize = 0;
const MACHINE_OUT: usize = 4;
const UNIT_IN: usize = 0;
const UNIT_OUT: usize = 1;
const SPLITTER_E: usize = 1;
const SPLITTER_W: usize = 3;
const CONVERGER_OUT: usize = 3;
const CONVERGER_N: usize = 1;
const CONVERGER_W: usize = 0;
const SPAWNER_PIPE_OUT: usize = 1;

const WARM_UP: u64 = 6000;
/// Two minutes of game time.
const WINDOW: u64 = 6000;

/// The 4x4 bus a depot part attaches to in these fixtures.
const BUS: &str = "log_hongs_bus_source";

/// Places `building` on [`SHEET`]; a depot loader or unloader brings its own bus in the same batch.
fn place_building(session: &mut Session, building: &str, at: Tile, rotation: Rotation) -> FacilityId {
	place_on(session, SHEET, building, at, rotation)
}

/// Places `building` on `sheet`; a depot loader or unloader brings its own bus in the same batch, so
/// the part keeps its id and the batch is only valid once both are down.
fn place_on(
	session: &mut Session,
	sheet: SheetId,
	building: &str,
	at: Tile,
	rotation: Rotation,
) -> FacilityId {
	let id = BuildingId(building.to_owned());
	let def = session
		.catalog()
		.building(&id)
		.expect("building is in the catalog");
	let part = Op::Place {
		sheet,
		building: id,
		at,
		rotation,
		recipe: None,
	};
	if !matches!(def.depot, Some(Depot::Loader | Depot::Unloader)) {
		return session.call(Origin::User, part).expect("place").facilities[0];
	}
	for bus_at in bus_spots(def, at, rotation) {
		let bus = Op::Place {
			sheet,
			building: BuildingId(BUS.to_owned()),
			at: bus_at,
			rotation: Rotation::Deg0,
			recipe: None,
		};
		let batch = Op::Batch {
			ops: vec![part.clone(), bus],
		};
		if let Ok(outcome) = session.call(Origin::User, batch) {
			return outcome.facilities[0];
		}
	}
	panic!("no free Depot Bus spot for {building} at {at:?}");
}

/// The first spot tried is behind the part's port, then east and west and the remaining sides.
fn bus_spots(def: &BuildingDef, at: Tile, rotation: Rotation) -> Vec<Tile> {
	let placement = Placement { def, at, rotation };
	let footprint = placement.footprint();
	let port_side = placement.ports().next().map(|port| port.side);
	let mut sides = Vec::new();
	if let Some(behind) = port_side.map(Side::opposite) {
		sides.push(behind);
	}
	for side in [Side::East, Side::West, Side::North, Side::South] {
		if Some(side) != port_side && !sides.contains(&side) {
			sides.push(side);
		}
	}
	sides
		.into_iter()
		.map(|side| match side {
			Side::North => Tile::new(footprint.min.x - 1, footprint.min.y - 4),
			Side::South => Tile::new(footprint.min.x - 1, footprint.min.y + footprint.h),
			Side::East => Tile::new(footprint.min.x + footprint.w, footprint.min.y - 1),
			Side::West => Tile::new(footprint.min.x - 4, footprint.min.y - 1),
		})
		.collect()
}

struct Rig {
	session: Session,
}

impl Rig {
	fn new() -> Self {
		let mut session = Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")));
		let sheet = Op::AddSheet {
			name: "main".to_owned(),
			w: 60,
			h: 60,
		};
		session.call(Origin::User, sheet).expect("add sheet");
		Self { session }
	}

	fn place(&mut self, building: &str, (x, y): (i32, i32), rotation: Rotation) -> FacilityId {
		place_building(&mut self.session, building, Tile::new(x, y), rotation)
	}

	fn place_at(&mut self, building: &str, at: (i32, i32)) -> FacilityId {
		self.place(building, at, Rotation::Deg0)
	}

	fn run(&mut self, facility: FacilityId, recipe: &str) {
		let op = Op::SetRecipe {
			facility,
			recipe: Some(RecipeId(recipe.to_owned())),
		};
		self.session.call(Origin::User, op).expect("set recipe");
	}

	fn filter(&mut self, port: FacilityId, item: &str) {
		self.configure(port, Some(item));
	}

	fn limit(&mut self, port: FacilityId, limit: u8) {
		let settings = Settings {
			item: None,
			limit: Some(limit),
			environment: None,
			..Settings::default()
		};
		let op = Op::Configure {
			facility: port,
			settings,
		};
		self.session.call(Origin::User, op).expect("configure limit");
	}

	fn configure(&mut self, facility: FacilityId, item: Option<&str>) {
		let settings = Settings {
			item: item.map(|item| ItemId(item.to_owned())),
			limit: None,
			environment: None,
			..Settings::default()
		};
		let op = Op::Configure { facility, settings };
		self.session.call(Origin::User, op).expect("configure");
	}

	fn link(&mut self, (from, out): (FacilityId, usize), (to, inn): (FacilityId, usize)) {
		let from = PortRef {
			facility: from,
			port: out,
		};
		let to = PortRef {
			facility: to,
			port: inn,
		};
		let connection = self
			.session
			.blueprint()
			.connection(self.session.catalog(), from, to)
			.expect("route");
		self.session
			.call(Origin::User, Op::from(connection))
			.expect("connect");
	}

	/// A powered refining unit running [`RECIPE`]; a depot loader takes what it makes unless `drained` is
	/// false.
	fn furnace(&mut self, (x, y): (i32, i32), drained: bool) -> FacilityId {
		let furnace = self.place_at("furnance_1", (x, y));
		self.run(furnace, RECIPE);
		self.place_at("power_pole_2", (x + 4, y));
		if drained {
			let loader = self.place_at("loader_1", (x - 1, y + 5));
			self.link((furnace, MACHINE_OUT), (loader, LOADER_IN));
		}
		furnace
	}

	fn conduit_to(&self, facility: FacilityId, port: usize) -> ConduitId {
		let sheet = self.session.blueprint().sheet(SHEET).expect("sheet");
		let to = Some(PortRef { facility, port });
		*sheet
			.conduits
			.iter()
			.find(|(_, c)| c.to == to)
			.expect("conduit")
			.0
	}

	fn conduit_from(&self, facility: FacilityId, port: usize) -> ConduitId {
		let sheet = self.session.blueprint().sheet(SHEET).expect("sheet");
		let from = Some(PortRef { facility, port });
		*sheet
			.conduits
			.iter()
			.find(|(_, c)| c.from == from)
			.expect("conduit")
			.0
	}

	fn tiles_of(&self, conduit: ConduitId) -> usize {
		let sheet = self.session.blueprint().sheet(SHEET).expect("sheet");
		sheet.conduits[&conduit].path.tiles().len()
	}

	/// Sets each source to its item and returns what it delivers.
	fn scenario(&mut self, sources: &[(FacilityId, &str, f64)]) -> Scenario {
		for &(facility, item, _) in sources {
			self.configure(facility, Some(item));
		}
		let sources = sources
			.iter()
			.map(|&(facility, _, rate)| (facility, rate))
			.collect();
		Scenario {
			sources,
			..Scenario::default()
		}
	}

	fn ticks(&mut self, sources: &[(FacilityId, &str, f64)]) -> TickSim {
		let scenario = self.scenario(sources);
		TickSim::new(self.session.blueprint(), self.session.catalog(), &scenario)
	}

	/// The rate per conduit and item per minute over [`WINDOW`] after [`WARM_UP`].
	fn measured(&mut self, sources: &[(FacilityId, &str, f64)]) -> BTreeMap<(ConduitId, ItemId), f64> {
		measured_after(&mut self.ticks(sources), WARM_UP, WINDOW)
	}
}

/// The rate per conduit and item per minute over `ticks` after `warm_up` ticks.
fn measured_after(sim: &mut TickSim, warm_up: u64, ticks: u64) -> BTreeMap<(ConduitId, ItemId), f64> {
	sim.run(warm_up);
	let before = sim.state();
	sim.run(ticks);
	let after = sim.state();
	let minutes = ticks as f64 / (60.0 * f64::from(TICKS_PER_SECOND));
	after
		.conduits
		.iter()
		.flat_map(|(conduit, state)| {
			state.entered.iter().map(|(item, &count)| {
				(
					(*conduit, item.clone()),
					(count - before.conduits[conduit].entered.get(item).copied().unwrap_or(0)) as f64
						/ minutes,
				)
			})
		})
		.collect()
}

/// Asserts the measured rate of `item` on `conduit` is `expected` within one a minute.
fn assert_rate(rates: &BTreeMap<(ConduitId, ItemId), f64>, conduit: ConduitId, item: &str, expected: f64) {
	let rate = rates
		.get(&(conduit, ItemId(item.to_owned())))
		.copied()
		.unwrap_or(0.0);
	assert!(
		(rate - expected).abs() <= 1.0,
		"conduit {conduit:?} item {item}: {rate} a minute, expected {expected}"
	);
}

mod buffers;
mod depot;
mod environment;
mod formation;
mod machines;
mod movement;
mod outputs;
mod splitters;
mod starvation;
mod storage;
mod updates;
