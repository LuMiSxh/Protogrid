// SPDX-License-Identifier: MPL-2.0
use std::sync::Arc;

use protogrid_core::Settings;
use protogrid_core::catalog::{BuildingId, FormationKind, RecipeId};
use protogrid_core::{Document, Op, Origin, PortRef, Session, SheetId, TilePath};

use super::*;

const SHEET: SheetId = SheetId(1);

fn session() -> Session {
	Session::new(Arc::new(Catalog::bundled().expect("bundled catalog parses")))
}

/// A session with one forge placed at (10, 15) on a 60x60 sheet with no margin; returns its id.
fn forge_session(building: &str) -> (Session, FacilityId) {
	let mut session = session();
	session
		.call(
			Origin::User,
			Op::AddSheet {
				name: "main".to_owned(),
				w: 60,
				h: 60,
				margin: None,
			},
		)
		.expect("add sheet");
	session
		.call(
			Origin::User,
			Op::ResizeSheet {
				sheet: SHEET,
				w: 60,
				h: 60,
				margin: 0,
			},
		)
		.expect("resize");
	let outcome = session
		.call(
			Origin::User,
			Op::Place {
				sheet: SHEET,
				building: BuildingId(building.to_owned()),
				at: Tile::new(10, 15),
				rotation: Rotation::Deg0,
				recipe: None,
			},
		)
		.expect("the forge fits");
	(session, outcome.facilities[0])
}

fn facility(building: &str, recipe: Option<&str>, item: Option<&str>) -> Facility {
	Facility {
		building: protogrid_core::catalog::BuildingId(building.to_owned()),
		at: Tile::new(0, 0),
		rotation: Rotation::Deg0,
		recipe: recipe.map(|id| RecipeId(id.to_owned())),
		extra_recipes: Vec::new(),
		settings: Settings {
			item: item.map(|id| ItemId(id.to_owned())),
			limit: None,
			environment: None,
			..Settings::default()
		},
	}
}

#[test]
fn the_badge_shows_the_first_output_of_the_recipe_or_the_item_of_a_control_port() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let badge = |facility: Facility| badge_item(&facility, &catalog).map(|item| item.0.clone());
	assert_eq!(
		badge(facility(
			"component_mc_1",
			Some("component_activity_copper_poly_cmpt"),
			None
		))
		.as_deref(),
		Some("item_activity_copper_poly_cmpt")
	);
	assert_eq!(
		badge(facility("dismantler_1", Some("dismantler_copper_acid_1"), None)).as_deref(),
		Some("item_copper_bottle")
	);
	assert_eq!(
		badge(facility("log_conditioner", None, Some("item_iron_powder"))).as_deref(),
		Some("item_iron_powder")
	);
	assert_eq!(badge(facility("log_conditioner", None, None)), None);
}

#[test]
fn the_badge_ring_takes_the_rarity_of_its_item() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let rarity = |item: Option<&str>| badge_rarity(&facility("log_conditioner", None, item), &catalog);
	assert_eq!(rarity(Some("item_iron_ore")), Rarity::Common);
	assert_eq!(rarity(Some("item_iron_enr")), Rarity::Rare);
	assert_eq!(rarity(None), Rarity::Common);
}

#[test]
fn a_conduit_unit_takes_the_layer_of_its_control_port_or_ports_and_other_facilities_none() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let unit_layer = |building: &str| {
		place(FacilityId(0), &facility(building, None, None), &catalog)
			.expect("bundled building resolves")
			.unit_layer
	};
	assert_eq!(unit_layer("log_pipe_conditioner"), Some(Layer::Pipe));
	assert_eq!(unit_layer("log_splitter"), Some(Layer::Belt));
	assert_eq!(unit_layer("furnance_1"), None);
}

#[test]
fn direct_production_contacts_are_marked_invalid() {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog parses"));
	let json = serde_json::json!({
		"version": 1,
		"catalog_version": catalog.version.clone(),
		"blueprint": {
			"sheets": {
				"1": {
					"name": "main",
					"w": 20,
					"h": 20,
					"facilities": {
						"2": { "building": "furnance_1", "at": { "x": 5, "y": 5 }, "rotation": 0 },
						"3": { "building": "furnance_1", "at": { "x": 5, "y": 8 }, "rotation": 0 }
					},
					"conduits": {},
					"comments": {}
				}
			},
			"scenario": { "sources": {} },
			"next_id": 3
		}
	})
	.to_string();
	let document = Document::from_json(&json).expect("parse");
	let session = Session::open(Arc::clone(&catalog), document).expect("invalid opens");
	let scene = Scene::build(session.blueprint(), &catalog, SHEET);
	let invalid: Vec<FacilityId> = scene.invalid().map(|placed| placed.id).collect();
	assert_eq!(invalid, [FacilityId(2), FacilityId(3)]);
}

#[test]
fn a_forge_projects_its_array_area_with_the_slot_kind_and_level() {
	let (mut session, forge) = forge_session("magic_spawner_1");
	let scene = Scene::build(session.blueprint(), session.catalog(), SHEET);
	assert_eq!(scene.arrays().len(), 1);
	let array = &scene.arrays()[0];
	assert_eq!(array.rect, [160.0, 96.0, 80.0, 80.0]);
	assert_eq!((array.kind, array.level), (FormationKind::Luminous, 1));
	assert!(array.stopped, "a forge with no activation conduit is stopped");

	session
		.call(
			Origin::User,
			Op::SetFormationKind {
				facility: forge,
				slot: 0,
				kind: FormationKind::Turbid,
			},
		)
		.expect("the slot takes a turbid kind");
	let scene = Scene::build(session.blueprint(), session.catalog(), SHEET);
	assert_eq!(scene.arrays()[0].kind, FormationKind::Turbid);
}

#[test]
fn a_forge_with_a_conduit_on_its_activation_port_projects_a_live_array() {
	let (mut session, forge) = forge_session("magic_spawner_1");
	let scene = Scene::build(session.blueprint(), session.catalog(), SHEET);
	let outside = scene.facilities()[0].ports[0].outside();
	session
		.call(
			Origin::User,
			Op::Draw {
				sheet: SHEET,
				layer: Layer::Pipe,
				from: None,
				to: Some(PortRef {
					facility: forge,
					port: 0,
				}),
				path: TilePath::new(vec![outside]).expect("one tile"),
			},
		)
		.expect("the activation port takes a pipe");
	let scene = Scene::build(session.blueprint(), session.catalog(), SHEET);
	assert!(!scene.arrays()[0].stopped);
}

#[test]
fn a_rotated_pacs_port_items_sit_on_their_ports_own_tiles() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let mut pac = facility("sp_hub_1", None, None);
	pac.at = Tile::new(10, 15);
	pac.rotation = Rotation::Deg90;
	pac.settings
		.port_items
		.insert(14, ItemId("item_iron_powder".to_owned()));
	pac.settings
		.port_items
		.insert(17, ItemId("item_iron_nugget".to_owned()));
	let placed = place(FacilityId(0), &pac, &catalog).expect("bundled building resolves");
	let icons: Vec<(usize, Tile, &str)> = placed
		.port_icons
		.iter()
		.map(|icon| (icon.port, icon.tile, icon.item.as_str()))
		.collect();
	assert_eq!(
		icons,
		vec![
			(14, Tile::new(11, 23), "item_iron_powder"),
			(17, Tile::new(11, 15), "item_iron_nugget"),
		]
	);
}
