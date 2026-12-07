// SPDX-License-Identifier: MPL-2.0

use super::*;

use protogrid_core::analysis::{Warning, analyze};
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

#[test]
fn two_production_ports_facing_each_other_are_rejected() {
	let mut session = new_session();
	place(&mut session, "crusher", 0, 0);
	assert_matches!(
		session.call(Origin::User, place_op("bin", 3, 0)),
		Err(Error::PortsTouch {
			first: PortRef {
				facility: FacilityId(2),
				port: 1
			},
			second: PortRef {
				facility: FacilityId(3),
				port: 0
			}
		})
	);
}

#[test]
fn adjacent_production_bodies_may_touch_when_each_keeps_a_spare_port() {
	let mut session = new_session();
	place(&mut session, "duo", 0, 0);
	assert_eq!(place(&mut session, "duo", 2, 1), FacilityId(3));
}

#[test]
fn a_support_unit_may_face_a_production_port() {
	let mut session = new_session();
	place(&mut session, "crusher", 0, 0);
	assert_eq!(place(&mut session, "splitter", 3, 0), FacilityId(3));
}

fn depot_session() -> Session {
	let catalog = std::sync::Arc::new(Catalog::bundled().expect("bundled catalog"));
	let mut session = Session::new(catalog);
	let add = Op::AddSheet {
		name: "main".to_owned(),
		w: 20,
		h: 20,
		margin: None,
	};
	assert_eq!(
		session.call(Origin::User, add).expect("add sheet").sheets,
		[SHEET]
	);
	session
}

fn depot_place(session: &mut Session, building: &str, x: i32, y: i32) -> Result<FacilityId, Error> {
	session
		.call(Origin::User, place_op(building, x, y))
		.map(|outcome| outcome.facilities[0])
}

#[test]
fn a_depot_loader_beside_a_bus_is_accepted() {
	let mut session = depot_session();
	let bus = depot_place(&mut session, "depot_bus_port", 4, 6).expect("bus");
	let loader = depot_place(&mut session, "depot_loader", 5, 5).expect("attached loader");
	assert_eq!((bus, loader), (FacilityId(2), FacilityId(3)));
}

#[test]
fn a_free_depot_loader_is_rejected() {
	let mut session = depot_session();
	assert_matches!(
		depot_place(&mut session, "depot_loader", 5, 5),
		Err(Error::DepotNeedsBus {
			facility: FacilityId(2)
		})
	);
}

#[test]
fn a_depot_loader_whose_port_faces_the_bus_is_rejected() {
	let mut session = depot_session();
	depot_place(&mut session, "depot_bus_port", 4, 1).expect("bus");
	assert_matches!(
		depot_place(&mut session, "depot_loader", 5, 5),
		Err(Error::DepotFacesBus {
			facility: FacilityId(3)
		})
	);
}

#[test]
fn both_the_bus_port_and_the_bus_section_attach_a_loader() {
	let mut session = depot_session();
	depot_place(&mut session, "depot_bus_port", 4, 6).expect("port");
	assert!(
		depot_place(&mut session, "depot_loader", 5, 5).is_ok(),
		"the bus port attaches a loader"
	);

	let mut session = depot_session();
	depot_place(&mut session, "depot_bus_port", 0, 6).expect("port");
	depot_place(&mut session, "depot_bus_section", 4, 6).expect("section");
	assert!(
		depot_place(&mut session, "depot_loader", 5, 5).is_ok(),
		"the bus section attaches a loader"
	);
}

#[test]
fn a_section_alone_is_rejected() {
	let mut session = depot_session();
	assert_matches!(
		depot_place(&mut session, "depot_bus_section", 4, 6),
		Err(Error::DepotSectionNeedsLink {
			facility: FacilityId(2)
		})
	);
}

#[test]
fn a_section_touching_a_port_or_another_section_is_accepted() {
	let mut session = depot_session();
	depot_place(&mut session, "depot_bus_port", 0, 2).expect("port");
	depot_place(&mut session, "depot_bus_section", 4, 2).expect("section on the port");
	depot_place(&mut session, "depot_bus_section", 8, 2).expect("section on the section");
}

#[test]
fn a_section_touching_only_at_a_corner_is_rejected() {
	let mut session = depot_session();
	depot_place(&mut session, "depot_bus_port", 2, 2).expect("port");
	assert_matches!(
		depot_place(&mut session, "depot_bus_section", 6, 6),
		Err(Error::DepotSectionNeedsLink {
			facility: FacilityId(3)
		})
	);
}

#[test]
fn a_batch_may_place_a_section_before_its_port() {
	let mut session = depot_session();
	let batch = Op::Batch {
		ops: vec![
			place_op("depot_bus_section", 4, 6),
			place_op("depot_bus_port", 0, 6),
		],
	};
	let outcome = session.call(Origin::User, batch).expect("section then port");
	assert_eq!(outcome.facilities, [FacilityId(2), FacilityId(3)]);
}

#[test]
fn a_batch_of_two_touching_sections_without_a_port_is_rejected() {
	let mut session = depot_session();
	let batch = Op::Batch {
		ops: vec![
			place_op("depot_bus_section", 4, 2),
			place_op("depot_bus_section", 8, 2),
		],
	};
	assert_matches!(
		session.call(Origin::User, batch),
		Err(Error::DepotSectionNeedsLink {
			facility: FacilityId(2)
		})
	);
	assert!(
		session
			.blueprint()
			.sheet(SHEET)
			.expect("sheet")
			.facilities
			.is_empty()
	);
}

#[test]
fn deleting_the_port_leaves_its_sections_with_a_warning() {
	let mut session = depot_session();
	let port = depot_place(&mut session, "depot_bus_port", 0, 2).expect("port");
	let first = depot_place(&mut session, "depot_bus_section", 4, 2).expect("section on the port");
	let second = depot_place(&mut session, "depot_bus_section", 8, 2).expect("section on the section");
	let delete = Op::Delete {
		facilities: vec![port],
		conduits: Vec::new(),
	};
	session.call(Origin::User, delete).expect("delete the port");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	assert_eq!(
		analyze(sheet, session.catalog()).warnings,
		[
			Warning::DepotSectionOrphan { facility: first },
			Warning::DepotSectionOrphan { facility: second }
		]
	);
}

#[test]
fn a_batch_may_place_the_depot_part_before_its_bus() {
	let mut session = depot_session();
	let batch = Op::Batch {
		ops: vec![place_op("depot_loader", 5, 5), place_op("depot_bus_port", 4, 6)],
	};
	let outcome = session.call(Origin::User, batch).expect("part then bus");
	assert_eq!(outcome.facilities, [FacilityId(2), FacilityId(3)]);
}
