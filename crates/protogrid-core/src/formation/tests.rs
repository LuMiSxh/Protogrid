// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;

use super::*;
use crate::catalog::{
	BuildingDef, BuildingId, Catalog, Category, FormationKind, FormationKindRule, ItemId, Layer, PortDef,
	Side, Size,
};
use crate::geometry::{Rect, Rotation, Tile};
use crate::model::{Facility, FacilityId, Settings, Sheet};

/// The fixture catalog holds both real shapes: the single-slot Forge of Luminance and the
/// two-slot Bipolar one, each 5x5 and projecting 5x5 areas 4 tiles off.
fn catalog() -> (Catalog, Formation) {
	let rule = |survives: &[f64]| FormationKindRule {
		converts: BTreeMap::from([(
			ItemId("item_base".to_owned()),
			ItemId("item_converted".to_owned()),
		)]),
		survives: survives.to_vec(),
	};
	let kinds = BTreeMap::from([
		(FormationKind::Luminous, rule(&[0.8, 0.6, 0.4, 0.0])),
		(FormationKind::Turbid, rule(&[0.8, 0.6, 0.4, 0.0])),
		(FormationKind::Equilibrium, rule(&[0.6, 0.2])),
	]);
	let formation = Formation {
		gap: 4,
		size: 5,
		pulse_seconds: 10,
		kinds,
	};
	let def = |slots: &[Side]| BuildingDef {
		id: BuildingId(if slots.len() == 1 { "forge" } else { "bipolar" }.to_owned()),
		name: "Forge".to_owned(),
		item: None,
		size: Size { w: 5, h: 5 },
		ports: vec![PortDef {
			side: Side::North,
			offset: 2,
			flow: crate::catalog::Flow::Input,
			layer: Layer::Pipe,
		}],
		power_draw: 0,
		power_supply: 0,
		power_reach: 0,
		outside_only: false,
		logistics: None,
		depot: None,
		storage: None,
		rebuilding: None,
		extraction: None,
		environment: None,
		activation: None,
		passthrough: None,
		cache_slots: None,
		formation_slots: Some(slots.to_vec()),
		category: Category::Production,
		sim_only: false,
	};
	let buildings = BTreeMap::from([
		(BuildingId("forge".to_owned()), def(&[Side::North])),
		(BuildingId("bipolar".to_owned()), def(&[Side::North, Side::East])),
	]);
	let catalog = Catalog {
		version: "test".to_owned(),
		buildings,
		items: BTreeMap::new(),
		recipes: BTreeMap::new(),
		formation: Some(formation.clone()),
	};
	(catalog, formation)
}

fn facility(
	id: u32,
	building: &str,
	at: (i32, i32),
	rotation: Rotation,
	kinds: &[FormationKind],
) -> (FacilityId, Facility) {
	(
		FacilityId(id),
		Facility {
			building: BuildingId(building.to_owned()),
			at: Tile::new(at.0, at.1),
			rotation,
			recipe: None,
			extra_recipes: Vec::new(),
			settings: Settings {
				formation: kinds.to_vec(),
				..Settings::default()
			},
		},
	)
}

fn sheet(facilities: &[(FacilityId, Facility)]) -> Sheet {
	let mut sheet = Sheet::new("main".to_owned(), 60, 60);
	sheet.facilities = facilities.iter().cloned().collect();
	sheet
}

fn rect(x: i32, y: i32) -> Rect {
	Rect {
		min: Tile::new(x, y),
		w: 5,
		h: 5,
	}
}

#[test]
fn an_area_sits_five_square_four_tiles_off_the_forge_on_its_slots_sides() {
	let (catalog, formation) = catalog();
	let def = catalog.building(&BuildingId("bipolar".to_owned())).expect("def");
	let bipolar = facility(1, "bipolar", (10, 10), Rotation::Deg0, &[]);
	let north = slot_rect(&bipolar.1, def, &formation, 0).expect("slot");
	assert_eq!(north, rect(10, 1));
	let east = slot_rect(&bipolar.1, def, &formation, 1).expect("slot");
	assert_eq!(east, rect(19, 10));
}

#[test]
fn a_rotation_turns_the_slot_sides_with_the_footprint() {
	let (catalog, formation) = catalog();
	let def = catalog.building(&BuildingId("bipolar".to_owned())).expect("def");
	let turned = facility(1, "bipolar", (10, 10), Rotation::Deg90, &[]);
	// A quarter turn clockwise: the north slot faces east, the east slot south.
	assert_eq!(
		slot_rect(&turned.1, def, &formation, 0).expect("slot"),
		rect(19, 10)
	);
	assert_eq!(
		slot_rect(&turned.1, def, &formation, 1).expect("slot"),
		rect(10, 19)
	);
}

#[test]
fn a_slot_without_a_setting_projects_the_default_luminous_kind() {
	let unset = facility(1, "forge", (10, 10), Rotation::Deg0, &[]);
	assert_eq!(slot_kind(&unset.1, 0), FormationKind::Luminous);
	let set = facility(2, "bipolar", (10, 10), Rotation::Deg0, &[FormationKind::Turbid]);
	assert_eq!(slot_kind(&set.1, 0), FormationKind::Turbid);
	assert_eq!(slot_kind(&set.1, 1), FormationKind::Luminous);
}

/// Four forges around one area, each turned so its north slot faces it: below, above, left, right.
fn four_around(id: u32, kinds: [FormationKind; 4]) -> Vec<(FacilityId, Facility)> {
	let below = facility(id, "forge", (10, 10), Rotation::Deg0, &[kinds[0]]);
	let above = facility(id + 1, "forge", (10, -8), Rotation::Deg180, &[kinds[1]]);
	let left = facility(id + 2, "forge", (1, 1), Rotation::Deg90, &[kinds[2]]);
	let right = facility(id + 3, "forge", (19, 1), Rotation::Deg270, &[kinds[3]]);
	vec![below, above, left, right]
}

#[test]
fn a_pure_stack_raises_its_level_and_caps_at_the_survives_length() {
	let (catalog, _) = catalog();
	let forges = four_around(1, [FormationKind::Luminous; 4]);
	let areas = areas(&sheet(&forges), &catalog);
	assert_eq!(
		areas,
		vec![ArrayArea {
			rect: rect(10, 1),
			kind: FormationKind::Luminous,
			level: 4,
			slots: vec![
				(FacilityId(1), 0),
				(FacilityId(2), 0),
				(FacilityId(3), 0),
				(FacilityId(4), 0),
			],
		}]
	);
}

#[test]
fn a_luminous_and_a_turbid_stack_make_an_equilibrium_area_levelled_by_the_smaller_side() {
	let (catalog, _) = catalog();
	let two_each = four_around(
		1,
		[
			FormationKind::Luminous,
			FormationKind::Luminous,
			FormationKind::Turbid,
			FormationKind::Turbid,
		],
	);
	assert_eq!(
		areas(&sheet(&two_each), &catalog)[0],
		ArrayArea {
			rect: rect(10, 1),
			kind: FormationKind::Equilibrium,
			level: 2,
			slots: vec![
				(FacilityId(1), 0),
				(FacilityId(2), 0),
				(FacilityId(3), 0),
				(FacilityId(4), 0),
			],
		}
	);
	let three_against_one = four_around(
		5,
		[
			FormationKind::Luminous,
			FormationKind::Luminous,
			FormationKind::Luminous,
			FormationKind::Turbid,
		],
	);
	assert_eq!(areas(&sheet(&three_against_one), &catalog)[0].level, 1);
}

#[test]
fn forges_apart_project_their_own_areas_in_tile_order() {
	let (catalog, _) = catalog();
	let apart = [
		facility(1, "bipolar", (30, 10), Rotation::Deg0, &[FormationKind::Turbid]),
		facility(2, "bipolar", (10, 10), Rotation::Deg0, &[]),
	];
	let areas = areas(&sheet(&apart), &catalog);
	let rects: Vec<Rect> = areas.iter().map(|area| area.rect).collect();
	assert_eq!(rects, vec![rect(10, 1), rect(19, 10), rect(30, 1), rect(39, 10),]);
	assert_eq!(areas[0].kind, FormationKind::Luminous);
	assert_eq!(areas[0].level, 1);
	assert_eq!(areas[1].kind, FormationKind::Luminous);
	assert_eq!(areas[2].kind, FormationKind::Turbid);
}

#[test]
fn a_sheet_without_formation_data_projects_nothing() {
	let (mut catalog, _) = catalog();
	catalog.formation = None;
	let forges = [facility(1, "forge", (10, 10), Rotation::Deg0, &[])];
	assert_eq!(areas(&sheet(&forges), &catalog), Vec::new());
}
