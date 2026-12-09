// SPDX-License-Identifier: MPL-2.0
//! Underground links: which inlet and outlet facilities may be joined, and how a link follows edits.
//!
//! Ids come from one counter: the sheet is `SheetId(1)` and the facilities placed after it are
//! numbered in placement order, so the first placed facility is `FacilityId(2)`.

use std::collections::BTreeMap;
use std::sync::Arc;

use protogrid_core::catalog::{
	BuildingDef, BuildingId, Catalog, Category, Flow, Layer, Logistics, PortDef, Side, Size,
};
use protogrid_core::{
	ClipPort, ClipUnderground, ConduitId, Error, FacilityId, Op, Origin, PortRef, Rotation, Session, SheetId,
	Tile, TilePath, Underground,
};

const SHEET: SheetId = SheetId(1);

fn def(id: &str, logistics: Option<Logistics>, size: Size, ports: Vec<PortDef>) -> (BuildingId, BuildingDef) {
	let id = BuildingId(id.to_owned());
	(
		id.clone(),
		BuildingDef {
			name: id.0.clone(),
			id,
			size,
			item: None,
			ports,
			power_draw: 0,
			power_supply: 0,
			power_reach: 0,
			depot: None,
			extraction: None,
			environment: None,
			activation: None,
			passthrough: None,
			cache_slots: None,
			formation_slots: None,
			category: Category::Production,
			sim_only: false,
			outside_only: false,
			logistics,
			storage: None,
			rebuilding: None,
		},
	)
}

fn port(side: Side, offset: u8, flow: Flow) -> PortDef {
	PortDef {
		side,
		offset,
		flow,
		layer: Layer::Pipe,
	}
}

fn all_sides(flow: Flow) -> Vec<PortDef> {
	[Side::North, Side::East, Side::South, Side::West]
		.map(|side| port(side, 0, flow))
		.to_vec()
}

/// The two tiers of the game's underground units, with the manifold ports of tier 2, and two
/// one-tile pipe blocks to route through the gap between a pair.
fn catalog() -> Arc<Catalog> {
	let buildings = [
		def(
			"conduit_inlet",
			Some(Logistics::UndergroundInlet),
			Size { w: 3, h: 3 },
			vec![port(Side::West, 1, Flow::Input)],
		),
		def(
			"conduit_outlet",
			Some(Logistics::UndergroundOutlet),
			Size { w: 3, h: 3 },
			vec![port(Side::East, 1, Flow::Output)],
		),
		def(
			"conduit_inlet_manifold",
			Some(Logistics::UndergroundInlet),
			Size { w: 3, h: 5 },
			vec![port(Side::West, 3, Flow::Input), port(Side::West, 1, Flow::Input)],
		),
		def(
			"conduit_outlet_manifold",
			Some(Logistics::UndergroundOutlet),
			Size { w: 3, h: 5 },
			vec![
				port(Side::East, 3, Flow::Output),
				port(Side::East, 1, Flow::Output),
			],
		),
		def("psrc", None, Size { w: 1, h: 1 }, all_sides(Flow::Output)),
		def("psink", None, Size { w: 1, h: 1 }, all_sides(Flow::Input)),
	];
	Arc::new(Catalog {
		version: "test@1".to_owned(),
		buildings: BTreeMap::from_iter(buildings),
		items: BTreeMap::new(),
		recipes: BTreeMap::new(),
		formation: None,
	})
}

fn new_session(w: u16, h: u16) -> Session {
	let mut session = Session::new(catalog());
	let op = Op::AddSheet {
		name: "main".to_owned(),
		w,
		h,
		margin: None,
	};
	session.call(Origin::User, op).expect("add sheet");
	session
}

fn place(session: &mut Session, building: &str, x: i32, y: i32, rotation: Rotation) -> FacilityId {
	let op = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: Tile::new(x, y),
		rotation,
		recipe: None,
	};
	session.call(Origin::User, op).expect("place").facilities[0]
}

fn port_of(facility: FacilityId, port: usize) -> PortRef {
	PortRef { facility, port }
}

fn pair(session: &mut Session, inlet: FacilityId, outlet: FacilityId) -> Result<(), Error> {
	session
		.call(Origin::User, Op::PairUnderground { inlet, outlet })
		.map(drop)
}

fn pairs(session: &Session) -> Vec<Underground> {
	session
		.blueprint()
		.sheet(SHEET)
		.expect("sheet exists")
		.undergrounds
		.clone()
}

#[test]
fn a_straight_pair_joins_inlet_and_outlet_of_one_tier() {
	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 5, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("a straight tier 1 pair");
	assert_eq!(
		pairs(&session),
		[Underground {
			inlet: port_of(FacilityId(2), 0),
			outlet: port_of(FacilityId(3), 0),
		}]
	);

	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet_manifold", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet_manifold", 5, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("a straight tier 2 pair");
	assert_eq!(
		pairs(&session),
		[
			Underground {
				inlet: port_of(FacilityId(2), 0),
				outlet: port_of(FacilityId(3), 0),
			},
			Underground {
				inlet: port_of(FacilityId(2), 1),
				outlet: port_of(FacilityId(3), 1),
			},
		]
	);
}

#[test]
fn a_diagonal_pair_is_limited_by_straight_line_distance() {
	// The tiles outside the two ports are (0, 2) and (180, 242): 180 and 240 apart, so 300 tiles in a
	// straight line. Moving the outlet one row down makes it 180 by 241, about 300.8 tiles.
	let mut session = new_session(200, 250);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 177, 241, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("a 300-tile diagonal is allowed");
	assert_eq!(
		pairs(&session),
		[Underground {
			inlet: port_of(FacilityId(2), 0),
			outlet: port_of(FacilityId(3), 0),
		}]
	);

	let mut session = new_session(200, 250);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 177, 242, Rotation::Deg0);
	let err = pair(&mut session, inlet, outlet).expect_err("about 300.8 tiles");
	assert!(
		matches!(
			err,
			Error::UndergroundTooLong {
				inlet: PortRef {
					facility: FacilityId(2),
					port: 0
				},
				outlet: PortRef {
					facility: FacilityId(3),
					port: 0
				},
				max: 300,
			}
		),
		"unexpected {err:?}"
	);
}

#[test]
fn a_pair_must_join_units_of_one_tier() {
	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet_manifold", 5, 1, Rotation::Deg0);
	let err = pair(&mut session, inlet, outlet).expect_err("wrong tier");
	assert!(
		matches!(
			err,
			Error::UndergroundTier {
				inlet: FacilityId(2),
				outlet: FacilityId(3),
			}
		),
		"unexpected {err:?}"
	);
}

#[test]
fn a_run_of_300_tiles_is_the_longest_and_301_is_refused() {
	// The tile outside the inlet's port is column 0; the outlet's port sits three tiles past its
	// west edge, so an outlet at column 297 is 300 tiles away and one at 298 is 301.
	let mut session = new_session(400, 6);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 297, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("300 tiles is allowed");

	let mut session = new_session(400, 6);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 298, 1, Rotation::Deg0);
	let err = pair(&mut session, inlet, outlet).expect_err("too far");
	assert!(
		matches!(
			err,
			Error::UndergroundTooLong {
				inlet: PortRef {
					facility: FacilityId(2),
					port: 0
				},
				outlet: PortRef {
					facility: FacilityId(3),
					port: 0
				},
				max: 300,
			}
		),
		"unexpected {err:?}"
	);
}

#[test]
fn any_rotation_of_either_end_pairs() {
	let rotations = [
		Rotation::Deg0,
		Rotation::Deg90,
		Rotation::Deg180,
		Rotation::Deg270,
	];
	for inlet_rotation in rotations {
		for outlet_rotation in rotations {
			let mut session = new_session(12, 12);
			let inlet = place(&mut session, "conduit_inlet", 1, 1, inlet_rotation);
			let outlet = place(&mut session, "conduit_outlet", 5, 1, outlet_rotation);
			pair(&mut session, inlet, outlet).expect("pair");
			assert_eq!(
				pairs(&session),
				[Underground {
					inlet: port_of(FacilityId(2), 0),
					outlet: port_of(FacilityId(3), 0),
				}]
			);
		}
	}
}

#[test]
fn an_inlet_pairs_only_with_an_outlet() {
	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let other = place(&mut session, "conduit_inlet", 5, 1, Rotation::Deg0);
	let err = pair(&mut session, inlet, other).expect_err("two inlets");
	assert!(
		matches!(
			err,
			Error::NotUndergroundRole {
				facility: FacilityId(3),
				expected: Logistics::UndergroundOutlet,
			}
		),
		"unexpected {err:?}"
	);
}

#[test]
fn a_manifold_joins_one_link_only() {
	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet_manifold", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet_manifold", 5, 1, Rotation::Deg0);
	let second = place(&mut session, "conduit_outlet_manifold", 5, 7, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("first link");
	let err = pair(&mut session, inlet, second).expect_err("inlet already linked");
	assert!(
		matches!(
			err,
			Error::FacilityPaired {
				facility: FacilityId(2)
			}
		),
		"unexpected {err:?}"
	);
	assert_eq!(
		pairs(&session),
		[
			Underground {
				inlet: port_of(FacilityId(2), 0),
				outlet: port_of(FacilityId(3), 0),
			},
			Underground {
				inlet: port_of(FacilityId(2), 1),
				outlet: port_of(FacilityId(3), 1),
			},
		]
	);
}

#[test]
fn an_unaligned_rotated_manifold_pair_links_its_lanes_in_order() {
	let mut session = new_session(20, 20);
	let inlet = place(&mut session, "conduit_inlet_manifold", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet_manifold", 6, 8, Rotation::Deg90);
	pair(&mut session, inlet, outlet).expect("a rotated manifold off the inlet's rows");
	assert_eq!(
		pairs(&session),
		[
			Underground {
				inlet: port_of(FacilityId(2), 0),
				outlet: port_of(FacilityId(3), 0),
			},
			Underground {
				inlet: port_of(FacilityId(2), 1),
				outlet: port_of(FacilityId(3), 1),
			},
		]
	);
}

#[test]
fn unpair_removes_every_lane_of_a_manifold_link() {
	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet_manifold", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet_manifold", 5, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("pair");
	assert_eq!(pairs(&session).len(), 2);
	session
		.call(Origin::User, Op::Unpair { facility: outlet })
		.expect("unpair by the outlet");
	assert!(pairs(&session).is_empty());
}

#[test]
fn copy_and_paste_keep_a_manifold_link_whole() {
	let mut session = new_session(20, 12);
	let inlet = place(&mut session, "conduit_inlet_manifold", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet_manifold", 5, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("pair");
	let clip = session.copy(&[inlet, outlet]).expect("copy");
	let paste = Op::Paste {
		sheet: SHEET,
		dx: 0,
		dy: 6,
		clip,
	};
	let outcome = session.call(Origin::User, paste).expect("paste");
	assert_eq!(outcome.facilities, [FacilityId(4), FacilityId(5)]);
	assert_eq!(
		pairs(&session),
		[
			Underground {
				inlet: port_of(FacilityId(2), 0),
				outlet: port_of(FacilityId(3), 0),
			},
			Underground {
				inlet: port_of(FacilityId(2), 1),
				outlet: port_of(FacilityId(3), 1),
			},
			Underground {
				inlet: port_of(FacilityId(4), 0),
				outlet: port_of(FacilityId(5), 0),
			},
			Underground {
				inlet: port_of(FacilityId(4), 1),
				outlet: port_of(FacilityId(5), 1),
			},
		]
	);
}

#[test]
fn tiles_between_a_pair_stay_free_for_conduits() {
	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 5, 1, Rotation::Deg0);
	// The gap column 4 lies between the two units; a pipe runs down it under the tunnel row.
	let source = place(&mut session, "psrc", 4, 0, Rotation::Deg0);
	let sink = place(&mut session, "psink", 4, 4, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("pair");
	let path = TilePath::new(vec![Tile::new(4, 1), Tile::new(4, 2), Tile::new(4, 3)]).expect("straight path");
	let op = Op::Connect {
		layer: Layer::Pipe,
		from: port_of(source, 2),
		to: port_of(sink, 0),
		path,
	};
	let outcome = session.call(Origin::User, op).expect("conduit through the gap");
	assert_eq!(outcome.conduits, [ConduitId(6)]);
	assert_eq!(pairs(&session).len(), 1);
}

#[test]
fn moving_one_end_is_allowed_out_of_line_but_refused_past_the_reach() {
	let mut session = new_session(400, 12);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 5, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("pair");
	let aside = Op::Move {
		facilities: vec![outlet],
		dx: 0,
		dy: 1,
	};
	session
		.call(Origin::User, aside)
		.expect("outlet alone moved out of line");
	// The outlet's outside tile would move to column 301, 301 tiles from the inlet's.
	let far = Op::Move {
		facilities: vec![outlet],
		dx: 293,
		dy: 0,
	};
	let err = session
		.call(Origin::User, far)
		.expect_err("outlet alone moved past 300 tiles");
	assert!(
		matches!(err, Error::UndergroundTooLong { max: 300, .. }),
		"unexpected {err:?}"
	);
	let both = Op::Move {
		facilities: vec![inlet, outlet],
		dx: 0,
		dy: 1,
	};
	session.call(Origin::User, both).expect("pair moves together");
	assert_eq!(
		pairs(&session),
		[Underground {
			inlet: port_of(FacilityId(2), 0),
			outlet: port_of(FacilityId(3), 0),
		}]
	);
}

#[test]
fn unpair_and_undo_restore_the_pair() {
	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 5, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("pair");
	let unpair = Op::Unpair { facility: outlet };
	session
		.call(Origin::User, unpair.clone())
		.expect("unpair by the outlet");
	assert!(pairs(&session).is_empty());
	let err = session
		.call(Origin::User, unpair)
		.expect_err("nothing left to unpair");
	assert!(
		matches!(err, Error::UnknownUnderground { .. }),
		"unexpected {err:?}"
	);
	session.undo().expect("undo the unpair");
	assert_eq!(
		pairs(&session),
		[Underground {
			inlet: port_of(FacilityId(2), 0),
			outlet: port_of(FacilityId(3), 0),
		}]
	);
}

#[test]
fn deleting_an_end_drops_the_pair() {
	let mut session = new_session(12, 12);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 5, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("pair");
	let delete = Op::Delete {
		facilities: vec![outlet],
		conduits: Vec::new(),
	};
	session.call(Origin::User, delete).expect("delete the outlet");
	assert!(pairs(&session).is_empty());
}

#[test]
fn copy_and_paste_carry_a_pair_whose_ends_are_both_copied() {
	let mut session = new_session(20, 12);
	let inlet = place(&mut session, "conduit_inlet", 1, 1, Rotation::Deg0);
	let outlet = place(&mut session, "conduit_outlet", 5, 1, Rotation::Deg0);
	pair(&mut session, inlet, outlet).expect("pair");

	let clip = session.copy(&[inlet, outlet]).expect("copy");
	assert_eq!(
		clip.undergrounds,
		[ClipUnderground {
			inlet: ClipPort { facility: 0, port: 0 },
			outlet: ClipPort { facility: 1, port: 0 },
		}]
	);
	assert!(
		session
			.copy(&[inlet])
			.expect("copy one end")
			.undergrounds
			.is_empty()
	);

	let paste = Op::Paste {
		sheet: SHEET,
		dx: 0,
		dy: 6,
		clip,
	};
	let outcome = session.call(Origin::User, paste).expect("paste");
	assert_eq!(outcome.facilities, [FacilityId(4), FacilityId(5)]);
	assert_eq!(
		pairs(&session),
		[
			Underground {
				inlet: port_of(inlet, 0),
				outlet: port_of(outlet, 0),
			},
			Underground {
				inlet: port_of(FacilityId(4), 0),
				outlet: port_of(FacilityId(5), 0),
			},
		]
	);
}
