// SPDX-License-Identifier: MPL-2.0
//! Share codes through the public codec API: the whole saved document round-trips, the payload names
//! the protogrid write version, and a code from another format or a newer protogrid is refused with the reason.

use std::io::{Read, Write};
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use protogrid_core::catalog::{
	BuildingDef, BuildingId, Catalog, Depot, FormationKind, ItemId, RecipeId, Side,
};
use protogrid_core::codec::{self, APP_VERSION, CodecError, SHARE_VERSION};
use protogrid_core::sim::Prime;
use protogrid_core::{
	Document, FacilityId, Op, Origin, Placement, PortRef, Rotation, Session, Settings, SheetId, Tile,
};
use serde_json::{Value, json};

/// A code gameheads wrote; protogrid used to read these and now refuses them.
const GAMEHEADS_SAMPLE: &str = "efp5.fY5BCoQwEAT_0udZyKorS74iIQSJOqBZ0XFFxL876N1TQVE0veMP-yHMXYwyw1Y7GBacWDj0r0uDsMJ-DaG70WhXgSUOfvxN4ptlSiHV0b81BRUlZSUZRw9NnlNhtHEE0TVFOyqxLj2n1tcsGyhTHQa9c1sc7jgB";

fn catalog() -> Arc<Catalog> {
	Arc::new(Catalog::bundled().expect("bundled catalog"))
}

fn session() -> (Session, SheetId) {
	let mut session = Session::new(catalog());
	let add = Op::AddSheet {
		name: "main".to_owned(),
		w: 40,
		h: 40,
	};
	session.call(Origin::User, add).expect("add sheet");
	(session, SheetId(1))
}

/// The 4x4 bus a depot part attaches to in these fixtures.
const BUS: &str = "log_hongs_bus_source";

fn place(session: &mut Session, sheet: SheetId, building: &str, (x, y): (i32, i32)) -> FacilityId {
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
		return session.call(Origin::User, part).expect("place").facilities[0];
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

fn configure(session: &mut Session, facility: FacilityId, settings: Settings) {
	let configure = Op::Configure { facility, settings };
	session.call(Origin::User, configure).expect("configure");
}

/// A design with everything the old efp5 code dropped: a Spawner with its item and rate, a run on
/// it, a primed machine, a control-port setting, a disperser's chosen gas and a note.
fn rich_session() -> Session {
	let (mut session, sheet) = session();
	let spawner = place(&mut session, sheet, "protogrid_spawner", (2, 2));
	configure(
		&mut session,
		spawner,
		Settings {
			item: Some(ItemId("item_iron_powder".to_owned())),
			limit: None,
			environment: None,
			..Settings::default()
		},
	);
	let rate = Op::SetSourceRate {
		facility: spawner,
		rate: Some(12.5),
	};
	session.call(Origin::User, rate).expect("rate");

	let loader = place(&mut session, sheet, "loader_1", (8, 2));
	let from = PortRef {
		facility: spawner,
		port: 0,
	};
	let to = PortRef {
		facility: loader,
		port: 0,
	};
	let connection = session
		.blueprint()
		.connection(session.catalog(), from, to)
		.expect("route");
	session.call(Origin::User, Op::from(connection)).expect("connect");

	let oven = place(&mut session, sheet, "xiranite_oven_1", (20, 20));
	let recipe = Op::SetRecipe {
		facility: oven,
		recipe: Some(RecipeId("xiranite_oven_xiranite_powder_2".to_owned())),
	};
	session.call(Origin::User, recipe).expect("recipe");
	let prime = Op::SetPrime {
		facility: oven,
		prime: Some(Prime {
			item: ItemId("item_liquid_water".to_owned()),
			count: 25,
		}),
	};
	session.call(Origin::User, prime).expect("prime");

	let control = place(&mut session, sheet, "log_pipe_conditioner", (14, 20));
	configure(
		&mut session,
		control,
		Settings {
			item: Some(ItemId("item_liquid_water".to_owned())),
			limit: Some(6),
			environment: None,
			..Settings::default()
		},
	);

	let disperser = place(&mut session, sheet, "vaporizer_1", (30, 30));
	configure(
		&mut session,
		disperser,
		Settings {
			item: None,
			limit: None,
			environment: Some(ItemId("item_gas_inert".to_owned())),
			..Settings::default()
		},
	);

	let comment = Op::AddComment {
		sheet,
		at: Tile::new(5, 5),
		text: "the seed loop starts primed".to_owned(),
	};
	session.call(Origin::User, comment).expect("comment");

	session
}

/// A share code wrapping `json`, deflated and base64url-encoded the way protogrid writes one.
fn share_code(json: &str) -> String {
	let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
	encoder.write_all(json.as_bytes()).expect("deflate");
	let deflated = encoder.finish().expect("deflate");
	format!("protogrid.{}", URL_SAFE_NO_PAD.encode(deflated))
}

/// The JSON payload inside an protogrid share code.
fn payload_of(code: &str) -> Value {
	let deflated = URL_SAFE_NO_PAD
		.decode(code.strip_prefix("protogrid.").expect("prefix"))
		.expect("base64url");
	let mut json = Vec::new();
	DeflateDecoder::new(deflated.as_slice())
		.read_to_end(&mut json)
		.expect("deflate");
	serde_json::from_slice(&json).expect("json")
}

fn decode_error(code: &str) -> CodecError {
	codec::decode(code).expect_err("bad code must not decode")
}

#[test]
fn a_share_code_round_trips_the_whole_document() {
	let session = rich_session();
	let document = session.document();

	let code = codec::encode(&document).expect("the document encodes");
	assert!(code.starts_with("protogrid."));
	assert_eq!(codec::decode(&code).expect("the code reads back"), document);
}

#[test]
fn a_share_code_round_trips_a_forges_array_kinds() {
	let (mut session, sheet) = session();
	let forge = place(&mut session, sheet, "magic_spawner_2", (10, 15));
	let set = Op::SetFormationKind {
		facility: forge,
		slot: 1,
		kind: FormationKind::Turbid,
	};
	session.call(Origin::User, set).expect("set formation kind");
	let document = session.document();

	let code = codec::encode(&document).expect("the document encodes");
	let back = codec::decode(&code).expect("the code reads back");
	assert_eq!(back, document);
	let (_, placed) = back
		.blueprint
		.facility(forge)
		.expect("the forge survives the code");
	assert_eq!(
		placed.settings.formation,
		[FormationKind::Luminous, FormationKind::Turbid]
	);
}

#[test]
fn a_share_code_names_the_protogrid_and_catalog_versions() {
	let session = rich_session();
	let code = codec::encode(&session.document()).expect("encodes");
	let payload = payload_of(&code);

	assert_eq!(payload["format"], json!(SHARE_VERSION));
	assert_eq!(payload["app"], json!(APP_VERSION));
	assert_eq!(payload["document"]["version"], json!(1));
	assert_eq!(payload["document"]["catalog_version"], json!("1.7.2@12286495-6"));
	assert_eq!(
		payload["document"]["blueprint"]["scenario"]["sources"],
		json!({"2": 12.5})
	);
	assert_eq!(
		payload["document"]["blueprint"]["scenario"]["primes"],
		json!({"6": {"item": "item_liquid_water", "count": 25}})
	);
}

#[test]
fn a_share_code_may_arrive_wrapped_or_indented() {
	let session = rich_session();
	let document = session.document();
	let code = codec::encode(&document).expect("encodes");
	let wrapped: String = code
		.as_bytes()
		.chunks(72)
		.map(|chunk| format!("  {}\n", String::from_utf8_lossy(chunk)))
		.collect();

	assert_eq!(codec::decode(&wrapped).expect("reads wrapped code"), document);
}

#[test]
fn a_code_from_another_tool_is_refused_by_name() {
	assert_eq!(
		decode_error("blueprint.json").to_string(),
		"share code does not start with \"protogrid.\""
	);
	assert_eq!(
		decode_error(GAMEHEADS_SAMPLE).to_string(),
		"this is a gameheads efp5 code; Protogrid share codes start with \"protogrid.\""
	);
}

#[test]
fn a_newer_share_format_is_refused_with_both_versions() {
	let session = rich_session();
	let payload = json!({
		"format": SHARE_VERSION + 1,
		"app": "9.9.9",
		"document": session.document(),
	});
	let error = decode_error(&share_code(&payload.to_string()));
	assert!(matches!(error, CodecError::UnsupportedFormat { found, .. } if found == SHARE_VERSION + 1));
	assert_eq!(
		error.to_string(),
		format!(
			"share code format {} cannot be read by Protogrid {APP_VERSION}; it was made by Protogrid 9.9.9",
			SHARE_VERSION + 1
		)
	);
}

#[test]
fn a_newer_document_format_is_refused_with_both_versions() {
	let payload = json!({
		"format": SHARE_VERSION,
		"app": APP_VERSION,
		"document": {
			"version": 99,
			"catalog_version": "1.7.2@12286495-6",
			"blueprint": {"sheets": {}, "next_id": 0},
		},
	});
	let error = decode_error(&share_code(&payload.to_string()));
	assert!(matches!(error, CodecError::UnsupportedDocument { found: 99, .. }));
	assert_eq!(
		error.to_string(),
		format!("share code holds document format 99, but Protogrid {APP_VERSION} reads 1")
	);
}

#[test]
fn bad_base64_is_refused() {
	assert!(matches!(decode_error("protogrid.!!"), CodecError::Base64(_)));
}

#[test]
fn a_document_that_is_not_a_share_payload_is_json_error() {
	assert!(matches!(
		decode_error(&share_code(r#"{"v":5}"#)),
		CodecError::Json(_)
	));
}

#[test]
fn a_document_without_a_document_member_is_json_error() {
	assert!(matches!(
		decode_error(&share_code(r#"{"format":1,"app":"0.1.0"}"#)),
		CodecError::Json(_)
	));
}

#[test]
fn a_share_code_keeps_a_sheet_margin() {
	let (mut session, sheet) = session();
	let resize = Op::ResizeSheet {
		sheet,
		w: 40,
		h: 40,
		margin: 5,
	};
	session.call(Origin::User, resize).expect("resize");
	let document = session.document();

	let code = codec::encode(&document).expect("encodes");
	let decoded = codec::decode(&code).expect("decodes");
	assert_eq!(decoded, document);
	assert_eq!(decoded.blueprint.sheet(sheet).expect("sheet").margin, 5);
}

#[test]
fn a_document_keeps_its_underground_lanes() {
	let (mut session, sheet) = session();
	let inlet = place(&mut session, sheet, "udpipe_loader_1", (2, 2));
	let outlet = place(&mut session, sheet, "udpipe_unloader_1", (12, 2));
	let pair = Op::PairUnderground { inlet, outlet };
	session.call(Origin::User, pair).expect("pair");
	let document: Document = session.document();

	let code = codec::encode(&document).expect("encodes");
	assert_eq!(codec::decode(&code).expect("decodes"), document);
}
