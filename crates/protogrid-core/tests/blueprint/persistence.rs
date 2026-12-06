// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::{Blueprint, Comment, CommentId, Document};

#[test]
fn save_and_load_round_trip() {
	let mut session = new_session();
	connected_pair(&mut session);
	session
		.call(
			Origin::User,
			Op::AddComment {
				sheet: SHEET,
				at: tile(9, 0),
				text: "note".to_owned(),
			},
		)
		.expect("comment");

	let json = session.document().to_json().expect("save");
	let document = Document::from_json(&json).expect("load");
	assert_eq!(document.version, 1);
	assert_eq!(&document.blueprint, session.blueprint());

	let mut reopened = Session::open(catalog(), document).expect("open");
	assert_eq!(reopened.blueprint(), session.blueprint());
	let next = reopened
		.call(Origin::User, place_op("pump", 8, 8))
		.expect("place after load");
	assert_eq!(
		next.facilities,
		[FacilityId(6)],
		"ids continue after the saved ones"
	);
}

#[test]
fn an_invalid_document_opens_editable_and_turns_strict_once_fixed() {
	let json = serde_json::json!({
		"version": 1,
		"catalog_version": "test@1",
		"blueprint": {
			"sheets": {
				"1": {
					"name": "main",
					"w": 10,
					"h": 10,
					"facilities": {
						"2": { "building": "crusher", "at": { "x": 0, "y": 0 }, "rotation": 0 },
						"3": { "building": "bin", "at": { "x": 3, "y": 0 }, "rotation": 0 }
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
	let mut session = Session::open(catalog(), document).expect("an invalid document still opens");
	assert_matches!(session.validation_error(), Some(Error::PortsTouch { .. }));

	session
		.call(
			Origin::User,
			Op::Move {
				facilities: vec![FacilityId(3)],
				dx: 2,
				dy: 0,
			},
		)
		.expect("a lenient session accepts the fix");
	assert!(session.validation_error().is_none());

	assert_matches!(
		session.call(
			Origin::User,
			Op::Move {
				facilities: vec![FacilityId(3)],
				dx: -2,
				dy: 0,
			},
		),
		Err(Error::PortsTouch { .. })
	);
}

#[test]
fn a_sheet_margin_survives_save_and_load() {
	let mut session = new_session();
	session
		.call(
			Origin::User,
			Op::ResizeSheet {
				sheet: SHEET,
				w: 20,
				h: 20,
				margin: 4,
			},
		)
		.expect("resize");

	let json = session.document().to_json().expect("save");
	let saved: serde_json::Value = serde_json::from_str(&json).expect("json");
	assert_eq!(saved["blueprint"]["sheets"]["1"]["margin"], 4);
	let document = Document::from_json(&json).expect("load");
	let reopened = Session::open(catalog(), document).expect("open");
	assert_eq!(reopened.blueprint().sheet(SHEET).expect("sheet").margin, 4);
}

#[test]
fn a_sheet_depot_flag_survives_save_and_load() {
	let mut session = new_session();
	session
		.call(
			Origin::User,
			Op::SetSheetDepot {
				sheet: SHEET,
				enabled: false,
			},
		)
		.expect("turn the depot off");

	let json = session.document().to_json().expect("save");
	let saved: serde_json::Value = serde_json::from_str(&json).expect("json");
	assert_eq!(saved["blueprint"]["sheets"]["1"]["depot"], false);
	let document = Document::from_json(&json).expect("load");
	let reopened = Session::open(catalog(), document.clone()).expect("open");
	assert!(!reopened.blueprint().sheet(SHEET).expect("sheet").depot);

	let code = protogrid_core::codec::encode(&document).expect("encode");
	let decoded = protogrid_core::codec::decode(&code).expect("decode");
	assert!(!decoded.blueprint.sheet(SHEET).expect("sheet").depot);
}

#[test]
fn an_unpowered_protocol_stash_opens_as_the_powered_one() {
	let catalog = std::sync::Arc::new(Catalog::bundled().expect("bundled catalog"));
	let mut session = Session::new(std::sync::Arc::clone(&catalog));
	session
		.call(
			Origin::User,
			Op::AddSheet {
				name: "main".to_owned(),
				w: 10,
				h: 10,
				margin: None,
			},
		)
		.expect("add sheet");
	session
		.call(Origin::User, place_op("storager_1", 2, 2))
		.expect("place the stash");
	let json = session.document().to_json().expect("save");
	let json = json.replace("storager_1", "storager_nop_1");
	let document = Document::from_json(&json).expect("load");
	let reopened = Session::open(catalog, document).expect("open the old variant");
	let (_, placed) = reopened
		.blueprint()
		.facility(FacilityId(2))
		.expect("the stash survives");
	assert_eq!(placed.building.0, "storager_1");
}

#[test]
fn load_rejects_unknown_versions_and_foreign_catalogs() {
	assert_matches!(
		Document::from_json(r#"{"version": 2, "unrelated": true}"#),
		Err(Error::UnsupportedVersion {
			found: 2,
			supported: 1
		})
	);
	let document = Document {
		version: 1,
		catalog_version: "other@9".to_owned(),
		blueprint: Blueprint::default(),
	};
	assert_matches!(
		Session::open(catalog(), document),
		Err(Error::CatalogMismatch { found, expected }) if found == "other@9" && expected == "test@1"
	);
}

#[test]
fn a_recipe_attaches_to_a_facility_of_its_building_and_clears() {
	let mut session = new_session();
	let crush = RecipeId("crush_ore".to_owned());
	let crusher = place_with_recipe(&mut session, "crusher", 0, 0, &crush).expect("place with recipe");
	assert_eq!(recipe_of(&session, crusher), Some(crush.clone()));

	session
		.call(
			Origin::User,
			Op::SetRecipe {
				facility: crusher,
				recipe: None,
			},
		)
		.expect("clear");
	assert_eq!(recipe_of(&session, crusher), None);
	session
		.call(
			Origin::User,
			Op::SetRecipe {
				facility: crusher,
				recipe: Some(crush.clone()),
			},
		)
		.expect("attach again");

	let bin = place(&mut session, "bin", 5, 5);
	assert_matches!(
		session.call(
			Origin::User,
			Op::SetRecipe {
				facility: bin,
				recipe: Some(crush.clone())
			}
		),
		Err(Error::RecipeNotForBuilding { .. })
	);
	assert_matches!(
		place_with_recipe(&mut session, "bin", 7, 7, &crush),
		Err(Error::RecipeNotForBuilding { .. })
	);
	let unknown = RecipeId("missing".to_owned());
	let err = session
		.call(
			Origin::User,
			Op::SetRecipe {
				facility: crusher,
				recipe: Some(unknown),
			},
		)
		.expect_err("unknown recipe");
	assert_eq!(
		err.to_string(),
		r#"recipe RecipeId("missing") is not in the catalog"#
	);
	assert_eq!(recipe_of(&session, crusher), Some(crush));
	assert_eq!(recipe_of(&session, bin), None);
}

#[test]
fn a_recipe_survives_save_and_load() {
	let mut session = new_session();
	let crush = RecipeId("crush_ore".to_owned());
	let crusher = place_with_recipe(&mut session, "crusher", 0, 0, &crush).expect("place with recipe");

	let json = session.document().to_json().expect("save");
	let saved: serde_json::Value = serde_json::from_str(&json).expect("json");
	assert_eq!(
		saved["blueprint"]["sheets"]["1"]["facilities"]["2"]["recipe"],
		"crush_ore"
	);
	let document = Document::from_json(&json).expect("load");
	let reopened = Session::open(catalog(), document).expect("open");
	assert_eq!(recipe_of(&reopened, crusher), Some(crush));
}

#[test]
fn sheets_rename_and_remove_but_the_last_one_stays() {
	let mut session = new_session();
	let pump = place(&mut session, "pump", 1, 1);
	session
		.call(
			Origin::User,
			Op::RenameSheet {
				sheet: SHEET,
				name: "north".to_owned(),
			},
		)
		.expect("rename");
	assert_eq!(
		session.blueprint().sheet(SHEET).map(|sheet| sheet.name.as_str()),
		Some("north")
	);

	let spare = session
		.call(
			Origin::User,
			Op::AddSheet {
				name: "spare".to_owned(),
				w: 4,
				h: 4,
				margin: None,
			},
		)
		.expect("add sheet")
		.sheets[0];
	session
		.call(Origin::User, Op::RemoveSheet { sheet: SHEET })
		.expect("remove");
	assert_eq!(session.blueprint().facility(pump), None);
	assert_eq!(
		session.blueprint().sheets().keys().copied().collect::<Vec<_>>(),
		[spare]
	);

	assert_matches!(
		session.call(Origin::User, Op::RemoveSheet { sheet: spare }),
		Err(Error::LastSheet)
	);
	assert_eq!(session.blueprint().sheets().len(), 1);

	session.undo().expect("undo the removal");
	assert_eq!(
		session.blueprint().facility(pump).map(|(sheet, _)| sheet),
		Some(SHEET)
	);
}

#[test]
fn comment_text_updates_in_place_and_undoes() {
	let mut session = new_session();
	let note = session
		.call(
			Origin::User,
			Op::AddComment {
				sheet: SHEET,
				at: tile(2, 3),
				text: "old".to_owned(),
			},
		)
		.expect("comment")
		.comments[0];
	session
		.call(
			Origin::User,
			Op::UpdateComment {
				comment: note,
				text: "new".to_owned(),
			},
		)
		.expect("update");
	assert_eq!(
		session.blueprint().sheet(SHEET).expect("sheet").comments[&note],
		Comment {
			at: tile(2, 3),
			text: "new".to_owned()
		}
	);

	session.undo().expect("undo");
	assert_eq!(
		session.blueprint().sheet(SHEET).expect("sheet").comments[&note],
		Comment {
			at: tile(2, 3),
			text: "old".to_owned()
		}
	);
	assert_matches!(
		session.call(
			Origin::User,
			Op::UpdateComment {
				comment: CommentId(99),
				text: "x".to_owned()
			}
		),
		Err(Error::UnknownComment(_))
	);
}
