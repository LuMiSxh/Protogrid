// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::{Placement, PortPlacement};

#[test]
fn rotation_turns_footprint_and_ports() {
	let catalog = catalog();
	let crusher = catalog
		.building(&BuildingId("crusher".to_owned()))
		.expect("crusher");
	let at = tile(10, 20);
	let in_port = |tile, side| PortPlacement {
		tile,
		side,
		flow: Flow::Input,
		layer: Layer::Belt,
	};
	let out_port = |tile, side| PortPlacement {
		tile,
		side,
		flow: Flow::Output,
		layer: Layer::Belt,
	};
	let cases = [
		(
			Rotation::Deg0,
			(3, 2),
			in_port(tile(10, 21), Side::West),
			out_port(tile(12, 20), Side::East),
		),
		(
			Rotation::Deg90,
			(2, 3),
			in_port(tile(10, 20), Side::North),
			out_port(tile(11, 22), Side::South),
		),
		(
			Rotation::Deg180,
			(3, 2),
			in_port(tile(12, 20), Side::East),
			out_port(tile(10, 21), Side::West),
		),
		(
			Rotation::Deg270,
			(2, 3),
			in_port(tile(11, 22), Side::South),
			out_port(tile(10, 20), Side::North),
		),
	];
	for (rotation, (w, h), west_in, east_out) in cases {
		let placement = Placement {
			def: crusher,
			at,
			rotation,
		};
		let rect = placement.footprint();
		assert_eq!((rect.min, rect.w, rect.h), (at, w, h), "{rotation:?}");
		assert_eq!(
			placement.ports().collect::<Vec<_>>(),
			[west_in, east_out],
			"{rotation:?}"
		);
	}
	let rotated = Placement {
		def: crusher,
		at,
		rotation: Rotation::Deg90,
	};
	assert_eq!(rotated.port(0).expect("port 0").outside(), tile(10, 19));
}

#[test]
fn placement_outside_sheet_or_over_a_facility_is_rejected() {
	let mut session = new_session();
	let crusher = place(&mut session, "crusher", 0, 0);
	assert_eq!(crusher, FacilityId(2));

	let overlap = session.call(Origin::User, place_op("pump", 2, 1));
	assert_matches!(
		overlap,
		Err(Error::Overlap {
			first: FacilityId(2),
			second: FacilityId(3),
			tile: Tile { x: 2, y: 1 }
		})
	);
	let outside = session.call(Origin::User, place_op("crusher", 8, 0));
	assert_matches!(
		outside,
		Err(Error::OutOfSheet {
			sheet: SHEET,
			tile: Tile { x: 10, y: 0 }
		})
	);
	let unknown = session.call(Origin::User, place_op("furnace", 5, 5));
	assert_matches!(unknown, Err(Error::UnknownBuilding(BuildingId(name))) if name == "furnace");

	assert_eq!(
		session.blueprint().sheet(SHEET).expect("sheet").facilities.len(),
		1
	);
	assert_eq!(session.journal().len(), 2);
}
