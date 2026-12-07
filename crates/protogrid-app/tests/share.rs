// SPDX-License-Identifier: MPL-2.0
//! Share codes: a blueprint's code reads back as the same blueprint, and a pasted text that is no
//! code is refused with the reason.

use protogrid_app::editor::bundled_session;
use protogrid_app::persist::Error;
use protogrid_app::share::import;
use protogrid_core::catalog::BuildingId;
use protogrid_core::codec::{self, CodecError};
use protogrid_core::{Op, Origin, Rotation, Tile};

#[test]
fn a_share_code_reads_back_as_the_same_blueprint() {
	let (mut session, sheet) = bundled_session().expect("bundled catalog starts a session");
	let pump = Op::Place {
		sheet,
		building: BuildingId("fluid_pump".to_owned()),
		at: Tile::new(4, 4),
		rotation: Rotation::Deg0,
		recipe: None,
	};
	session.call(Origin::User, pump).expect("the pump fits");
	let code = codec::encode(&session.document()).expect("the blueprint encodes");
	assert!(code.starts_with("protogrid."));

	let (opened, opened_sheet) = import(&code, session.shared_catalog()).expect("the code reads back");
	assert_eq!(opened.blueprint(), session.blueprint());
	assert_eq!(opened_sheet, sheet);
}

#[test]
fn a_pasted_text_that_is_no_share_code_is_refused_with_the_reason() {
	let (session, _) = bundled_session().expect("bundled catalog starts a session");
	let Err(error) = import("blueprint.json", session.shared_catalog()) else {
		panic!("the text is refused");
	};
	assert!(matches!(error, Error::Code(CodecError::Prefix)));
	assert_eq!(error.to_string(), "share code does not start with \"protogrid.\"");
}
