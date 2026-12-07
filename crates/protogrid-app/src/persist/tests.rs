// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::editor::bundled_session;
use protogrid_core::catalog::{BuildingDef, BuildingId, Depot, ItemId, Layer, Side};
use protogrid_core::{
	FacilityId, Op, Origin, Placement, PortRef, Rotation, Scenario, Settings, Tile, TilePath,
};
use tempfile::tempdir;

/// The 4x4 bus a depot part attaches to in these fixtures.
const BUS: &str = "depot_bus_port";

fn place(session: &mut Session, sheet: SheetId, building: &str, x: i32, y: i32) -> FacilityId {
	let id = BuildingId(building.to_owned());
	let def = session
		.catalog()
		.building(&id)
		.expect("building is in the catalog");
	let at = Tile::new(x, y);
	let part = Op::Place {
		sheet,
		building: id,
		at,
		rotation: Rotation::Deg0,
		recipe: None,
	};
	if !matches!(def.depot, Some(Depot::Loader | Depot::Unloader)) {
		let outcome = session.call(Origin::User, part).expect("the building fits");
		return outcome.facilities[0];
	}
	for bus_at in bus_spots(def, at, Rotation::Deg0) {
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

#[test]
fn a_saved_blueprint_opens_with_its_facilities_and_conduit() {
	let (mut session, sheet) = bundled_session().expect("the bundled catalog starts a session");
	let pump = place(&mut session, sheet, "fluid_pump", 4, 4);
	let loader = place(&mut session, sheet, "conduit_inlet", 11, 4);
	let tiles = [(7, 5), (8, 5), (9, 5), (10, 5)].map(|(x, y)| Tile::new(x, y));
	let connect = Op::Connect {
		layer: Layer::Pipe,
		from: PortRef {
			facility: pump,
			port: 0,
		},
		to: PortRef {
			facility: loader,
			port: 0,
		},
		path: TilePath::new(tiles.to_vec()).expect("a straight path"),
	};
	session
		.call(Origin::User, connect)
		.expect("the pump and the loader connect");
	let dir = tempdir().expect("a temp dir");
	let path = dir.path().join("blueprint.json");
	save(&path, &session.document()).expect("saved");

	let (opened, opened_sheet) = load(&path, session.shared_catalog()).expect("opened");
	assert_eq!(opened_sheet, sheet);
	assert_eq!(opened.blueprint(), session.blueprint());
	let saved_sheet = opened.blueprint().sheet(sheet).expect("the sheet");
	assert_eq!(saved_sheet.facilities.len(), 2);
	assert_eq!(saved_sheet.conduits.len(), 1);
}

#[test]
fn a_scenario_round_trips_through_a_save_and_an_old_save_loads_empty() {
	let (mut session, sheet) = bundled_session().expect("the bundled catalog starts a session");
	let source = place(&mut session, sheet, "depot_unloader", 4, 4);
	let dir = tempdir().expect("a temp dir");
	let path = dir.path().join("blueprint.json");
	save(&path, &session.document()).expect("saved");
	let (old, _) = load(&path, session.shared_catalog()).expect("opened");
	assert_eq!(*old.blueprint().scenario(), Scenario::default());

	let item = ItemId("ferrium_powder".to_owned());
	let configure = Op::Configure {
		facility: source,
		settings: Settings {
			item: Some(item.clone()),
			limit: None,
			environment: None,
			..Settings::default()
		},
	};
	session.call(Origin::User, configure).expect("an item");
	let rate = Op::SetSourceRate {
		facility: source,
		rate: Some(12.5),
	};
	session.call(Origin::User, rate).expect("a rate");
	save(&path, &session.document()).expect("saved");
	let (opened, _) = load(&path, session.shared_catalog()).expect("opened");
	let expected = Scenario {
		sources: [(source, 12.5)].into(),
		..Scenario::default()
	};
	assert_eq!(*opened.blueprint().scenario(), expected);
	let (_, placed) = opened.blueprint().facility(source).expect("the source");
	assert_eq!(placed.settings.item, Some(item));
}

#[test]
fn a_conduit_without_ports_survives_a_save() {
	let (mut session, sheet) = bundled_session().expect("the bundled catalog starts a session");
	let tiles = [(3, 3), (4, 3)].map(|(x, y)| Tile::new(x, y));
	let draw = Op::Draw {
		sheet,
		layer: Layer::Belt,
		from: None,
		to: None,
		path: TilePath::new(tiles.to_vec()).expect("a straight path"),
	};
	session.call(Origin::User, draw).expect("a free belt");
	let dir = tempdir().expect("a temp dir");
	let path = dir.path().join("blueprint.json");
	save(&path, &session.document()).expect("saved");

	let (opened, _) = load(&path, session.shared_catalog()).expect("opened");
	let conduit = opened
		.blueprint()
		.sheet(sheet)
		.expect("the sheet")
		.conduits
		.values()
		.next()
		.cloned();
	let conduit = conduit.expect("the conduit");
	assert_eq!((conduit.from, conduit.to), (None, None));
	assert_eq!(conduit.path.tiles(), tiles);
}

#[test]
fn a_corrupt_autosave_is_ignored() {
	let dir = tempdir().expect("a temp dir");
	let path = dir.path().join("autosave.json");
	fs::write(&path, r#"{"version": 1, "catalog_version": "#).expect("written");
	let catalog = Arc::new(Catalog::bundled().expect("the bundled catalog"));
	assert!(restore(&path, catalog).is_none());
}

#[test]
fn the_title_names_the_file_and_marks_unsaved_changes() {
	let blank = Session::new(Arc::new(Catalog::default())).document();
	let mut file = Filing::untitled(blank);
	assert_eq!(file.title(), "Untitled");

	let mut edited = Session::new(Arc::new(Catalog::default()));
	let add = Op::AddSheet {
		name: "Sheet 1".to_owned(),
		w: 10,
		h: 10,
		margin: None,
	};
	edited.call(Origin::User, add).expect("a sheet");
	file.observe(&edited.document());
	assert_eq!(file.title(), "Untitled*");

	file.settle(Some(PathBuf::from("/work/castle.json")), edited.document());
	assert_eq!(file.title(), "castle.json");
	assert!(!file.is_dirty());
}

#[test]
fn a_version_1_save_loads_with_display_name_ids() {
	let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../protogrid-core/tests/fixtures/blueprint.json");
	let catalog = Arc::new(Catalog::bundled().expect("the bundled catalog"));
	let (session, sheet) = load(&path, catalog).expect("a version 1 save opens");

	let facilities = &session
		.blueprint()
		.sheet(sheet)
		.expect("the first sheet")
		.facilities;
	let buildings: Vec<&str> = facilities
		.values()
		.map(|facility| facility.building.0.as_str())
		.collect();
	assert_eq!(
		buildings,
		[
			"spawner",
			"depot_loader",
			"depot_bus_port",
			"forge_of_the_sky",
			"pipe_control_port",
			"gas_dispersing_unit",
		]
	);
	assert_eq!(
		facilities[&FacilityId(2)].settings.item,
		Some(ItemId("ferrium_powder".to_owned()))
	);
	assert_eq!(session.document().version, 2);
}
