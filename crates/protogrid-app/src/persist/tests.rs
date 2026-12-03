// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::editor::bundled_session;
use protogrid_core::catalog::{BuildingId, ItemId, Layer};
use protogrid_core::{FacilityId, Op, Origin, PortRef, Rotation, Scenario, Settings, Tile, TilePath};
use tempfile::tempdir;

fn place(session: &mut Session, sheet: SheetId, building: &str, x: i32, y: i32) -> FacilityId {
	let op = Op::Place {
		sheet,
		building: BuildingId(building.to_owned()),
		at: Tile::new(x, y),
		rotation: Rotation::Deg0,
		recipe: None,
	};
	let outcome = session.call(Origin::User, op).expect("the building fits");
	outcome.facilities[0]
}

#[test]
fn a_saved_blueprint_opens_with_its_facilities_and_conduit() {
	let (mut session, sheet) = bundled_session().expect("the bundled catalog starts a session");
	let pump = place(&mut session, sheet, "pump_1", 4, 4);
	let loader = place(&mut session, sheet, "udpipe_loader_1", 11, 4);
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
	let source = place(&mut session, sheet, "unloader_1", 4, 4);
	let dir = tempdir().expect("a temp dir");
	let path = dir.path().join("blueprint.json");
	save(&path, &session.document()).expect("saved");
	let (old, _) = load(&path, session.shared_catalog()).expect("opened");
	assert_eq!(*old.blueprint().scenario(), Scenario::default());

	let item = ItemId("item_iron_powder".to_owned());
	let configure = Op::Configure {
		facility: source,
		settings: Settings {
			item: Some(item.clone()),
			limit: None,
			environment: None,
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
	};
	edited.call(Origin::User, add).expect("a sheet");
	file.observe(&edited.document());
	assert_eq!(file.title(), "Untitled*");

	file.settle(Some(PathBuf::from("/work/castle.json")), edited.document());
	assert_eq!(file.title(), "castle.json");
	assert!(!file.is_dirty());
}
