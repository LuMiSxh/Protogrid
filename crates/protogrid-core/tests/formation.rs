// SPDX-License-Identifier: MPL-2.0
//! Formation arrays against the bundled catalog: what the forges project, what a slot may be
//! set to, where an array may lie, and the recipes the calculator chains through a forge.

use std::sync::Arc;

use protogrid_core::analysis::Warning;
use protogrid_core::catalog::{BuildingId, Catalog, FormationKind, Layer, RecipeDef, Side};
use protogrid_core::{Error, FacilityId, Op, Origin, PortRef, Rotation, Session, SheetId, Tile, TilePath};

const SHEET: SheetId = SheetId(1);

fn session() -> Session {
	Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")))
}

fn sheet_with_margin(margin: u16) -> Session {
	let mut session = session();
	let add = Op::AddSheet {
		name: "main".to_owned(),
		w: 60,
		h: 60,
		margin: None,
	};
	session.call(Origin::User, add).expect("add sheet");
	let resize = Op::ResizeSheet {
		sheet: SHEET,
		w: 60,
		h: 60,
		margin,
	};
	session.call(Origin::User, resize).expect("resize");
	session
}

fn place(
	session: &mut Session,
	building: &str,
	at: (i32, i32),
	rotation: Rotation,
) -> Result<FacilityId, Error> {
	let op = Op::Place {
		sheet: SHEET,
		building: BuildingId(building.to_owned()),
		at: Tile::new(at.0, at.1),
		rotation,
		recipe: None,
	};
	Ok(session.call(Origin::User, op)?.facilities[0])
}

fn set_kind(session: &mut Session, facility: FacilityId, slot: u8, kind: FormationKind) {
	let op = Op::SetFormationKind { facility, slot, kind };
	session.call(Origin::User, op).expect("set formation kind");
}

fn arrays(session: &Session) -> Vec<protogrid_core::formation::ArrayArea> {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	protogrid_core::analysis::analyze(sheet, session.catalog()).arrays
}

fn warnings(session: &Session) -> Vec<Warning> {
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	protogrid_core::analysis::analyze(sheet, session.catalog()).warnings
}

#[test]
fn the_bundled_catalog_equips_the_forges_with_arrays_and_a_xiragen_activation() {
	let catalog = Catalog::bundled().expect("bundled catalog");
	let forge = catalog
		.building(&BuildingId("forge_of_luminance".to_owned()))
		.expect("forge");
	let bipolar = catalog
		.building(&BuildingId("bipolar_forge_of_luminance".to_owned()))
		.expect("bipolar");
	assert_eq!(forge.formation_slots.as_deref(), Some(&[Side::North][..]));
	assert_eq!(
		bipolar.formation_slots.as_deref(),
		Some(&[Side::North, Side::East][..])
	);
	for def in [forge, bipolar] {
		let activation = def.activation.as_ref().expect("activation");
		assert_eq!(activation.port, 0);
		assert_eq!(activation.min_rate, 6);
		assert_eq!(activation.max_rate, 30);
		assert_eq!(activation.items.len(), 1);
	}
	assert_eq!(
		forge.activation.as_ref().expect("activation").items[0].0,
		"xiragen"
	);
}

#[test]
fn a_forge_projects_one_default_luminous_array_and_warns_when_unfed() {
	let mut session = sheet_with_margin(0);
	let forge = place(&mut session, "forge_of_luminance", (10, 15), Rotation::Deg0).expect("place");
	let areas = arrays(&session);
	assert_eq!(areas.len(), 1);
	assert_eq!(areas[0].kind, FormationKind::Luminous);
	assert_eq!(areas[0].level, 1);
	assert_eq!(areas[0].slots, vec![(forge, 0)]);
	assert_eq!(
		areas[0].rect,
		protogrid_core::Rect {
			min: Tile::new(10, 6),
			w: 5,
			h: 5,
		}
	);
	assert!(warnings(&session).contains(&Warning::MissingActivation { facility: forge }));
}

#[test]
fn a_bipolars_slots_are_set_each_on_its_own() {
	let mut session = sheet_with_margin(0);
	let forge = place(
		&mut session,
		"bipolar_forge_of_luminance",
		(10, 15),
		Rotation::Deg0,
	)
	.expect("place");
	set_kind(&mut session, forge, 1, FormationKind::Turbid);
	let mut areas = arrays(&session);
	areas.sort_by_key(|area| (area.rect.min.x, area.rect.min.y));
	assert_eq!(areas[0].kind, FormationKind::Luminous);
	assert_eq!(areas[0].slots, vec![(forge, 0)]);
	assert_eq!(areas[1].kind, FormationKind::Turbid);
	assert_eq!(areas[1].slots, vec![(forge, 1)]);

	session.undo().expect("undo");
	let areas = arrays(&session);
	assert!(areas.iter().all(|area| area.kind == FormationKind::Luminous));
}

#[test]
fn only_a_forge_with_the_slot_takes_a_formation_kind() {
	let mut session = sheet_with_margin(0);
	let forge = place(&mut session, "forge_of_luminance", (10, 15), Rotation::Deg0).expect("place");
	let furnace = place(&mut session, "refining_unit", (30, 15), Rotation::Deg0).expect("place");
	let stranger = session
		.call(
			Origin::User,
			Op::SetFormationKind {
				facility: furnace,
				slot: 0,
				kind: FormationKind::Turbid,
			},
		)
		.map(drop);
	assert!(matches!(stranger, Err(Error::NotAFormationForge(_))));
	let missing = session
		.call(
			Origin::User,
			Op::SetFormationKind {
				facility: forge,
				slot: 1,
				kind: FormationKind::Turbid,
			},
		)
		.map(drop);
	assert!(matches!(
		missing,
		Err(Error::UnknownFormationSlot { slot: 1, .. })
	));
	let equilibrium = session
		.call(
			Origin::User,
			Op::SetFormationKind {
				facility: forge,
				slot: 0,
				kind: FormationKind::Equilibrium,
			},
		)
		.map(drop);
	assert!(matches!(equilibrium, Err(Error::EquilibriumNotSettable { .. })));
}

#[test]
fn an_array_lies_inside_the_aic_area() {
	let mut session = sheet_with_margin(10);
	// The forge fits at y 15, but its array reaches y 6, four tiles into the margin.
	let refused = place(&mut session, "forge_of_luminance", (10, 15), Rotation::Deg0);
	assert!(matches!(refused, Err(Error::ArrayOutOfBounds { slot: 0, .. })));
	let fits = place(&mut session, "forge_of_luminance", (10, 19), Rotation::Deg0);
	fits.expect("the array starts inside the AIC area");
}

#[test]
fn an_array_covers_no_facility() {
	let mut session = sheet_with_margin(0);
	place(&mut session, "forge_of_luminance", (10, 15), Rotation::Deg0).expect("place");
	let refused = place(&mut session, "refining_unit", (12, 7), Rotation::Deg0);
	assert!(matches!(refused, Err(Error::ArrayBlocked { slot: 0, .. })));
}

#[test]
fn two_forges_may_stack_their_arrays_to_raise_the_level() {
	let mut session = sheet_with_margin(0);
	place(&mut session, "forge_of_luminance", (10, 20), Rotation::Deg0).expect("place below");
	// Turned east, this forge's north slot reaches the same tiles from the left.
	place(&mut session, "forge_of_luminance", (1, 11), Rotation::Deg90).expect("place left");
	let areas = arrays(&session);
	assert_eq!(areas.len(), 1);
	assert_eq!(areas[0].kind, FormationKind::Luminous);
	assert_eq!(areas[0].level, 2);
}

#[test]
fn arrays_that_partly_overlap_are_refused() {
	let mut session = sheet_with_margin(0);
	place(&mut session, "forge_of_luminance", (10, 20), Rotation::Deg0).expect("place below");
	let refused = place(&mut session, "forge_of_luminance", (0, 11), Rotation::Deg90);
	assert!(matches!(refused, Err(Error::ArrayOverlap { .. })));
}

#[test]
fn the_bundled_catalog_chains_six_formation_recipes_through_the_forge() {
	let catalog = Catalog::bundled().expect("bundled catalog");
	let forge = catalog
		.building(&BuildingId("forge_of_luminance".to_owned()))
		.expect("forge");
	let mut recipes: Vec<&RecipeDef> = catalog.recipes_for(forge).collect();
	recipes.sort_by(|a, b| a.id.0.cmp(&b.id.0));
	assert_eq!(recipes.len(), 6);
	for recipe in &recipes {
		assert_eq!(recipe.building.0, "forge_of_luminance");
		assert_eq!(recipe.duration_seconds, 10.0);
		assert_eq!(recipe.inputs.len(), 2);
		assert_eq!(recipe.outputs.len(), 1);
		let base = &recipe.inputs[0];
		let xiragen = &recipe.inputs[1];
		assert_eq!(base.count, 5);
		assert_eq!(xiragen.item.0, "xiragen");
		assert_eq!(xiragen.count, 1);
		assert_eq!(recipe.outputs[0].count, 5);
	}
	let ming = &recipes
		.iter()
		.find(|recipe| recipe.id.0 == "luminarite")
		.expect("the Luminarite recipe");
	assert_eq!(ming.inputs[0].item.0, "xiranite");
	assert_eq!(ming.outputs[0].item.0, "luminarite");

	let balancer = catalog
		.building(&BuildingId("forge_of_equilibrium".to_owned()))
		.expect("balancer");
	assert!(
		catalog
			.recipes_for(balancer)
			.any(|recipe| recipe.id.0 == "lucidolite_from_equiranite_and_equprium")
	);
	let bipolar = catalog
		.building(&BuildingId("bipolar_forge_of_luminance".to_owned()))
		.expect("bipolar");
	assert_eq!(catalog.recipes_for(bipolar).count(), 0);
}

#[test]
fn auto_connect_bridges_a_belt_outside_an_active_array() {
	let mut session = sheet_with_margin(0);
	// The forge's array covers x 10..=14, y 6..=10.
	place(&mut session, "forge_of_luminance", (10, 15), Rotation::Deg0).expect("forge");
	let source = place(&mut session, "spawner", (2, 8), Rotation::Deg0).expect("spawner");
	let sink = place(&mut session, "rebuilding_supply_port", (22, 9), Rotation::Deg0).expect("port");
	let across = TilePath::new((3..=22).map(|x| Tile::new(x, 8)).collect()).expect("path");
	let crossing = Op::Connect {
		layer: Layer::Belt,
		from: PortRef {
			facility: source,
			port: 0,
		},
		to: PortRef {
			facility: sink,
			port: 0,
		},
		path: across,
	};
	session
		.call(Origin::User, crossing)
		.expect("belt through the array");
	let miner = place(&mut session, "portable_originium_rig", (11, 2), Rotation::Deg0).expect("miner");
	let supply = place(&mut session, "rebuilding_supply_port", (11, 12), Rotation::Deg0).expect("port");

	let connect = Op::AutoConnect {
		from: PortRef {
			facility: miner,
			port: 1,
		},
		to: PortRef {
			facility: supply,
			port: 1,
		},
		waypoints: Vec::new(),
		max_length: None,
	};
	let outcome = session.call(Origin::User, connect).expect("auto connect");

	let bridge = outcome.facilities[0];
	let (_, placed) = session.blueprint().facility(bridge).expect("bridge");
	assert_eq!(placed.at, Tile::new(9, 8));
}
