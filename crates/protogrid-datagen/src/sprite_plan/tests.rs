// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn a_building_finds_its_own_body_piece() {
	let pieces: Vec<String> = [
		"bg_machine_default.png",
		"bg_machine_squirter_1.png",
		"bg_machine_loader.png",
		"bg_logistic_log_pipe_splitter.png",
	]
	.map(String::from)
	.to_vec();
	let body = |id| body_piece(id, &pieces);
	assert_eq!(body("squirter_nop_1"), Some("bg_machine_squirter_1.png"));
	assert_eq!(body("loader_1"), Some("bg_machine_loader.png"));
	assert_eq!(
		body("log_pipe_splitter"),
		Some("bg_logistic_log_pipe_splitter.png")
	);
	assert_eq!(body("furnance_1"), None);
}

#[test]
fn only_the_fluid_tank_piece_lacks_its_inputs() {
	assert!(lacks_inputs("bg_machine_liquid_storager_1.png"));
	assert!(!lacks_inputs("bg_machine_squirter_1.png"));
}

#[test]
fn a_building_finds_its_panel_icon_under_the_games_abbreviations() {
	assert_eq!(glyph_candidates("miner_2")[0], "icon_port_miner_2.png");
	assert!(glyph_candidates("component_mc_1").contains(&"icon_port_cmpt_mc_1.png".to_owned()));
	assert!(glyph_candidates("udpipe_loader_1").contains(&"icon_pot_udpipe_loader_1.png".to_owned()));
	assert!(glyph_candidates("furnance_nop_1").contains(&"icon_port_furnance_1.png".to_owned()));
	assert!(glyph_candidates("power_port_1").contains(&"icon_power_port_1.png".to_owned()));
}

#[test]
fn blueprint_pieces_keep_only_the_canvas_families() {
	let listing: Vec<String> = [
		"port_out_formation_1.png",
		"port_out_a.png",
		"pipe_port_in_x.png",
		"bg_machine_3x3.png",
		"icon_belt_corner.png",
		"icon_other.png",
		"bg_machine_note.txt",
	]
	.map(String::from)
	.to_vec();
	assert_eq!(
		blueprint_pieces(&listing),
		[
			"bg_machine_3x3.png",
			"icon_belt_corner.png",
			"pipe_port_in_x.png",
			"port_out_a.png"
		]
	);
}

#[test]
fn formation_zones_are_the_three_kinds_and_the_projection_line() {
	let zones = formation_zones();
	let ids: Vec<&str> = zones.iter().map(|zone| zone.id.as_str()).collect();
	assert_eq!(
		ids,
		[
			"formation_luminous",
			"formation_turbid",
			"formation_equilibrium",
			"formation_frame",
		]
	);
	assert_eq!(
		zones[0].candidates,
		["assets/beyond/dynamicassets/gameplay/ui/sprites/blueprint/bg_formation_magic_ming.png"]
	);
}

#[test]
fn a_fluid_variant_shares_the_icon_of_its_facility() {
	let catalog = Catalog::bundled().expect("bundled catalog");
	let ids: Vec<String> = building_icons(&catalog, &SpriteKeys::default())
		.into_iter()
		.map(|icon| icon.id)
		.collect();
	let furnaces: Vec<&str> = ids
		.iter()
		.map(String::as_str)
		.filter(|id| id.starts_with("refining_unit"))
		.collect();
	assert_eq!(furnaces, ["refining_unit_solid"]);
}
