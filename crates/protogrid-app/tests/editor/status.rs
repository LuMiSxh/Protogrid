// SPDX-License-Identifier: MPL-2.0
//! Power coverage, recipe warnings and the sheet warning list.

use super::*;

use protogrid_core::DiagnosticTarget;

#[test]
fn the_status_names_route_and_follows_the_medium_it_is_switched_to() {
	let mut ed = editor();
	command(&mut ed, Command::ArmDraw(Layer::Belt));
	let tool = ed.active_tool();
	assert_eq!(tool.name, "Route");
	assert_eq!(tool.medium, Some(("Belt".to_owned(), Some(Layer::Belt))));

	command(&mut ed, Command::ArmDraw(Layer::Pipe));
	let tool = ed.active_tool();
	assert_eq!(tool.name, "Route");
	assert_eq!(tool.medium, Some(("Pipe".to_owned(), Some(Layer::Pipe))));

	command(&mut ed, Command::Cancel);
	command(&mut ed, Command::SetMedium(Layer::Belt));
	assert_eq!(ed.medium(), Layer::Belt);
}

#[test]
fn a_consumer_outside_every_pylon_is_unpowered_until_one_covers_it() {
	let mut ed = editor();
	place_building(&mut ed, "refining_unit", 10, 10);
	assert_eq!(unpowered(&ed), vec![A]);
	place_building(&mut ed, "electric_pylon", 15, 10);
	assert_eq!(unpowered(&ed), Vec::<FacilityId>::new());
	assert_eq!(
		ed.scene().coverage().collect::<Vec<_>>(),
		[[144.0, 64.0, 192.0, 192.0]]
	);
}

#[test]
fn a_facility_without_its_recipe_is_warned_about_and_a_bare_pylon_is_not() {
	let mut ed = editor();
	place_building(&mut ed, "refining_unit", 10, 10);
	place_building(&mut ed, "electric_pylon", 20, 10);
	assert_eq!(warned(&ed), vec![A]);
}

#[test]
fn the_sheet_report_is_built_once_per_revision_and_sheet() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	let mut cache = protogrid_app::review::Cache::default();
	assert!(cache.refresh(&ed), "the first frame builds it");
	assert_eq!(
		cache.report().expect("report").power.unpowered.len(),
		1,
		"the oven starts outside power coverage"
	);
	assert!(
		!cache.refresh(&ed),
		"another frame on the same revision reuses it"
	);

	place_building(&mut ed, "electric_pylon", 15, 10);
	assert!(cache.refresh(&ed), "an edit rebuilds it");
	assert_eq!(
		cache.report().expect("report").power.unpowered.len(),
		0,
		"the rebuilt report sees the pylon"
	);
}

#[test]
fn the_sheet_tab_lists_a_warning_with_the_facilities_it_names() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	let session = ed.session();
	let sheet = session.blueprint().sheet(SHEET).expect("the sheet");
	let lines = protogrid_app::review::warning_lines(sheet, ed.catalog());
	assert!(
		lines
			.iter()
			.any(|line| line.text == "Forge of the Sky #2 has no recipe" && line.facilities == [A])
	);
}

#[test]
fn a_simulation_warning_appears_in_the_sheet_report() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	place_building(&mut ed, "electric_pylon", 15, 10);
	command(
		&mut ed,
		Command::SetRecipe {
			facility: A,
			recipe: recipe("xiranite_from_stabilized_carbon_and_clean_water"),
		},
	);
	command(&mut ed, Command::ToggleSimulate);
	command(&mut ed, Command::TickStep(50));
	let run = ed.ticks().expect("ticks mode");
	let session = ed.session();
	let sheet = session.blueprint().sheet(SHEET).expect("the sheet");
	let lines = protogrid_app::review::sim_warnings(run.state(), sheet, ed.catalog());
	assert!(lines.iter().any(|line| line.facilities == [A]
		&& line.text == "Forge of the Sky #2 is starved, short of Stabilized Carbon, Clean Water"));
}

#[test]
fn a_rejected_edit_exposes_targets_and_a_hint() {
	let mut ed = editor();
	place_building(&mut ed, "refining_unit", 10, 10);
	place_building(&mut ed, "refining_unit", 11, 11);
	let info = ed.error_info().expect("the overlap is rejected");
	assert_eq!(info.code, "Overlap");
	assert_eq!(info.hint, Some("Move one of them or route around the tile."));
	assert!(
		info.targets
			.iter()
			.any(|target| matches!(target, DiagnosticTarget::Facility(_)))
	);
}
