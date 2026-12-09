// SPDX-License-Identifier: MPL-2.0
//! The floating toolbar, its cards and the recipe picker.

use super::*;

use protogrid_app::sprites::Sprites;

#[test]
fn the_toolbar_lists_the_selected_facility_and_the_rates_of_its_recipe() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	click(&mut ed, 10, 10, NONE);
	let panel = toolbar::toolbar(&ed).expect("the oven is selected");
	assert_eq!(panel.kind, "Forge of the Sky");
	assert_eq!(panel.size, Size { w: 5, h: 5 });
	assert_eq!((panel.draw, panel.supply), (50, 0));
	assert_eq!(panel.recipe, None);
	assert_eq!(
		panel.recipes,
		[
			"bumper_rich",
			"heavy_xiranite_from_xiranite_and_xircon_effluent",
			"xiranite_from_carbon_and_clean_water",
			"xiranite_from_stabilized_carbon_and_clean_water",
		]
		.map(|id| RecipeId(id.to_owned()))
	);
	assert_eq!(panel.inputs, Vec::new());

	command(&mut ed, Command::OpenRecipePicker);
	assert!(toolbar::toolbar(&ed).is_some_and(|panel| panel.recipe_picker_open));
	command(
		&mut ed,
		Command::SetRecipe {
			facility: A,
			recipe: recipe(POWDER),
		},
	);
	let panel = toolbar::toolbar(&ed).expect("still selected");
	assert!(!panel.recipe_picker_open);
	assert_eq!(panel.recipe, recipe(POWDER));
	assert_eq!(
		panel.inputs,
		[
			Amount {
				item: ItemId("clean_water".to_owned()),
				name: "Clean Water".to_owned(),
				per_minute: 30.0
			},
			Amount {
				item: ItemId("stabilized_carbon".to_owned()),
				name: "Stabilized Carbon".to_owned(),
				per_minute: 60.0
			},
		]
	);
	assert_eq!(
		panel.outputs,
		[Amount {
			item: ItemId("xiranite".to_owned()),
			name: "Xiranite".to_owned(),
			per_minute: 30.0
		}]
	);

	command(
		&mut ed,
		Command::SetRecipe {
			facility: A,
			recipe: None,
		},
	);
	let panel = toolbar::toolbar(&ed).expect("still selected");
	assert_eq!(
		(panel.recipe, panel.inputs.len(), panel.outputs.len()),
		(None, 0, 0)
	);
}

#[test]
fn esc_closes_the_recipe_picker_and_keeps_the_facility_selected() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	click(&mut ed, 10, 10, NONE);
	command(&mut ed, Command::OpenRecipePicker);
	key(&mut ed, Key::Escape, NONE);
	assert!(toolbar::toolbar(&ed).is_some_and(|panel| !panel.recipe_picker_open));
	assert_eq!(selected(&ed), [A]);
}

#[test]
fn the_toolbar_floats_over_the_selected_facility_and_configures_a_control_port() {
	let mut ed = editor();
	place_building(&mut ed, "item_control_port", 10, 10);
	place_building(&mut ed, "pipe_control_port", 14, 10);
	click(&mut ed, 10, 10, NONE);

	let bar = toolbar::toolbar(&ed).expect("the belt port is selected");
	assert_eq!(
		(bar.kind.as_str(), bar.rect),
		("Item Control Port", [160.0, 160.0, 16.0, 16.0])
	);
	assert_eq!(bar.recipes, Vec::new());
	let control = bar.control.expect("a control port is configurable");
	assert_eq!(control.limits, [6, 12, 18, 24, 30]);
	assert!(control.items.iter().any(|(id, _)| id.0 == "ferrium_powder"));
	assert!(control.items.iter().all(|(id, _)| id.0 != "cuprium_solution"));

	command(&mut ed, Command::OpenItemPicker);
	assert!(ed.item_picker_open());
	let settings = Settings {
		item: Some(ItemId("ferrium_powder".to_owned())),
		limit: Some(18),
		environment: None,
		..Settings::default()
	};
	command(
		&mut ed,
		Command::Configure {
			facility: A,
			settings: settings.clone(),
		},
	);
	assert!(!ed.item_picker_open());
	assert_eq!(
		last_op(&ed),
		Some(Op::Configure {
			facility: A,
			settings
		})
	);
	let control = toolbar::toolbar(&ed)
		.and_then(|bar| bar.control)
		.expect("still selected");
	assert_eq!(control.item_name.as_deref(), Some("Ferrium Powder"));

	click(&mut ed, 14, 10, NONE);
	let pipe = toolbar::toolbar(&ed)
		.and_then(|bar| bar.control)
		.expect("the pipe port is selected");
	assert_eq!(pipe.limits.last(), Some(&60));
	assert!(pipe.items.iter().all(|(id, _)| id.0 != "ferrium_powder"));
}

#[test]
fn a_machine_primes_from_a_recipe_input_and_a_gas_reactor_sets_its_environment() {
	let mut ed = editor();
	place_building(&mut ed, "shredding_unit", 10, 10);
	command(
		&mut ed,
		Command::SetRecipe {
			facility: A,
			recipe: Some(RecipeId("ferrium_powder".to_owned())),
		},
	);
	command(&mut ed, Command::ToggleSimulate);
	let prime = toolbar::toolbar(&ed)
		.and_then(|bar| bar.sim)
		.and_then(|sim| sim.prime)
		.expect("a grinder runs a recipe and can be primed");
	assert!(prime.items.iter().any(|(id, _)| id.0 == "ferrium"));

	command(&mut ed, Command::OpenPrimePicker { facility: A });
	command(
		&mut ed,
		Command::ChoosePickerItem {
			item: Some(ItemId("ferrium".to_owned())),
		},
	);
	let prime = ed
		.session()
		.blueprint()
		.scenario()
		.primes
		.get(&A)
		.cloned()
		.expect("the grinder is primed");
	assert_eq!((prime.item, prime.count), (ItemId("ferrium".to_owned()), 25));
}

#[test]
fn a_disperser_sets_the_environment_it_disperses() {
	let mut ed = editor();
	place_building(&mut ed, "gas_dispersing_unit", 10, 10);
	let environment = toolbar::toolbar(&ed)
		.and_then(|bar| bar.environment)
		.expect("a disperser offers its accepted gases");
	assert!(environment.gases.iter().any(|(id, _)| id.0 == "acridgen"));

	command(&mut ed, Command::OpenEnvironmentPicker { facility: A });
	command(
		&mut ed,
		Command::ChoosePickerItem {
			item: Some(ItemId("acridgen".to_owned())),
		},
	);
	let settings = ed
		.session()
		.blueprint()
		.facility(A)
		.expect("facility")
		.1
		.settings
		.clone();
	assert_eq!(settings.environment, Some(ItemId("acridgen".to_owned())));
}

#[test]
fn the_toolbar_floats_below_a_facility_near_the_top_when_its_open_picker_does_not_fit_above() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	click(&mut ed, 10, 10, NONE);
	let camera = Camera {
		scale: 1.0,
		pan: [0.0, -10.0],
	};
	let compact = toolbar::toolbar(&ed).expect("the oven is selected");
	let sprites = Sprites::silent(ed.catalog());
	assert_eq!(
		toolbar::placement(&compact, ed.catalog(), &sprites, camera, false, topbar::HEIGHT),
		Side::Above
	);

	command(&mut ed, Command::OpenRecipePicker);
	let bar = toolbar::toolbar(&ed).expect("still selected");
	assert_eq!(
		toolbar::placement(&bar, ed.catalog(), &sprites, camera, false, topbar::HEIGHT),
		Side::Below
	);
}

#[test]
fn the_toolbar_of_a_machine_offers_its_recipes_and_no_control_settings() {
	let mut ed = editor();
	place_building(&mut ed, OVEN, 10, 10);
	click(&mut ed, 10, 10, NONE);

	let bar = toolbar::toolbar(&ed).expect("the oven is selected");
	assert_eq!(bar.recipes.len(), 4);
	assert_eq!(bar.control, None);
}

#[test]
fn the_protocol_stash_card_switches_storage_mode_without_a_variant_switch() {
	let mut ed = editor();
	place_building(&mut ed, "protocol_stash", 10, 10);
	click(&mut ed, 10, 10, NONE);
	let panel = toolbar::toolbar(&ed).expect("the stash is selected");
	assert_eq!(panel.variants, Vec::new(), "only the powered stash is listed");
	assert_eq!(
		panel.storage,
		Some(toolbar::StorageCard {
			mode: protogrid_core::StorageMode::Remote
		})
	);

	command(
		&mut ed,
		Command::SetStorageMode {
			facility: A,
			mode: protogrid_core::StorageMode::Local,
		},
	);
	let panel = toolbar::toolbar(&ed).expect("still selected");
	assert_eq!(
		panel.storage,
		Some(toolbar::StorageCard {
			mode: protogrid_core::StorageMode::Local
		})
	);
	let catalog = ed.catalog().clone();
	let session = ed.session();
	let (_, placed) = session.blueprint().facility(A).expect("the stash survives");
	assert_eq!(placed.settings.storage_mode, protogrid_core::StorageMode::Local);
	let stashes = protogrid_app::supply::stashes(session.blueprint(), &catalog);
	assert_eq!(stashes[0].mode, protogrid_core::StorageMode::Local);
}

#[test]
fn a_powered_protocol_stash_lists_every_slot_in_simulate_mode() {
	let mut ed = editor();
	place_building(&mut ed, "protocol_stash", 10, 10);
	place_building(&mut ed, "electric_pylon", 15, 10);
	click(&mut ed, 10, 10, NONE);
	command(&mut ed, Command::ToggleSimulate);
	command(&mut ed, Command::TickStep(1));
	let sim = toolbar::toolbar(&ed)
		.and_then(|bar| bar.sim)
		.expect("the stash is simulated");
	assert_eq!(
		sim.details,
		(1..=6)
			.map(|slot| format!("Slot {slot}: empty"))
			.collect::<Vec<_>>()
	);
}
