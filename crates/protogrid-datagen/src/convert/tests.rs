// SPDX-License-Identifier: MPL-2.0

use super::*;
use protogrid_core::catalog::Passthrough;

fn texts() -> TableTexts {
	let fixtures = [
		(
			Table::Building,
			include_str!("../../fixtures/FactoryBuildingTable.json"),
		),
		(
			Table::BuildingItem,
			include_str!("../../fixtures/FactoryBuildingItemTable.json"),
		),
		(
			Table::GridRouter,
			include_str!("../../fixtures/FactoryGridRouterTable.json"),
		),
		(
			Table::LiquidRouter,
			include_str!("../../fixtures/FactoryLiquidRouterTable.json"),
		),
		(Table::BoxValve, "{}"),
		(Table::FluidValve, "{}"),
		(
			Table::GridConnector,
			include_str!("../../fixtures/FactoryGridConnecterTable.json"),
		),
		(Table::LiquidConnector, "{}"),
		(
			Table::I18nEn,
			include_str!("../../fixtures/I18nTextTable_EN.json"),
		),
		(
			Table::FactoryItem,
			include_str!("../../fixtures/FactoryItemTable.json"),
		),
		(Table::Item, include_str!("../../fixtures/ItemTable.json")),
		(Table::Miner, "{}"),
		(Table::GasMiner, "{}"),
		(Table::MachineCraft, "{}"),
		(
			Table::PowerPole,
			include_str!("../../fixtures/FactoryPowerPoleTable.json"),
		),
		(
			Table::PowerStation,
			include_str!("../../fixtures/FactoryPowerStationTable.json"),
		),
	];
	fixtures
		.into_iter()
		.map(|(table, text)| (table, text.to_owned()))
		.collect()
}

fn catalog() -> Catalog {
	convert("1.7.2@12286495-6", &texts()).expect("fixture converts")
}

fn port(side: Side, offset: u8, flow: Flow, layer: Layer) -> PortDef {
	PortDef {
		side,
		offset,
		flow,
		layer,
	}
}

fn building<'a>(catalog: &'a Catalog, id: &str) -> &'a BuildingDef {
	catalog
		.building(&BuildingId(id.to_owned()))
		.expect("building present")
}

#[test]
fn a_miner_yields_per_minute_what_a_round_gives_every_round_and_a_pump_has_no_rate() {
	let mut texts = texts();
	let miners = r#"{"miner_x": {"msPerRound": 3000, "mineable": [
		{"miningItemId": "item_iron_ore", "produceRate": 1},
		{"miningItemId": "item_copper_ore", "produceRate": 1}]}}"#;
	texts.insert(Table::Miner, miners.to_owned());
	let found = extractions(&texts).expect("one yield per rig");
	let ore = |id: &str| ItemId(id.to_owned());
	assert_eq!(
		found["miner_x"],
		Extraction {
			items: vec![ore("item_iron_ore"), ore("item_copper_ore")],
			per_minute: Some(20.0),
		}
	);
	assert_eq!(
		found["pump_1"],
		Extraction {
			items: vec![ore("item_liquid_water")],
			per_minute: None,
		}
	);

	let uneven = r#"{"miner_y": {"msPerRound": 1500, "mineable": [
		{"miningItemId": "item_iron_ore", "produceRate": 1},
		{"miningItemId": "item_copper_ore", "produceRate": 2}]}}"#;
	texts.insert(Table::Miner, uneven.to_owned());
	assert!(matches!(
		extractions(&texts),
		Err(ConvertError::MixedYield { building }) if building == "miner_y"
	));
}

#[test]
fn the_spawner_is_appended_as_an_protogrid_only_one_tile_source_with_a_port_per_layer() {
	let catalog = catalog();
	let spawner = building(&catalog, "protogrid_spawner");
	assert!(spawner.sim_only);
	assert_eq!(spawner.size, Size { w: 1, h: 1 });
	assert_eq!(spawner.power_draw, 0);
	assert_eq!(
		spawner.ports,
		[
			port(Side::East, 0, Flow::Output, Layer::Belt),
			port(Side::South, 0, Flow::Output, Layer::Pipe),
		]
	);
	assert!(spawner.can_source(&catalog));
}

#[test]
fn an_item_carries_the_rarity_tier_of_the_item_table() {
	let catalog = catalog();
	let rarity = |id: &str| catalog.item(&ItemId(id.to_owned())).expect("item present").rarity;
	assert_eq!(rarity("item_iron_ore"), Rarity::Common);
	assert_eq!(rarity("item_iron_enr"), Rarity::Rare);
}

#[test]
fn a_building_names_the_item_that_places_it() {
	let catalog = catalog();
	assert_eq!(
		building(&catalog, "furnance_1").item,
		Some(ItemId("item_port_furnance_1".to_owned()))
	);
}

#[test]
fn keeps_only_factory_pieces() {
	let catalog = catalog();
	let ids: Vec<&str> = catalog.buildings.keys().map(|id| id.0.as_str()).collect();
	assert_eq!(
		ids,
		[
			"furnance_1",
			"log_connector",
			"log_pipe_converger",
			"log_splitter",
			"power_pole_2",
			"protogrid_spawner"
		]
	);
}

#[test]
fn refining_unit_is_three_by_three_with_ports_on_opposite_edges() {
	let catalog = catalog();
	let furnace = building(&catalog, "furnance_1");
	assert_eq!(furnace.name, "Refining Unit");
	assert_eq!(furnace.size, Size { w: 3, h: 3 });
	assert_eq!(furnace.power_draw, 5);
	let (b, p) = (Layer::Belt, Layer::Pipe);
	assert_eq!(
		furnace.ports,
		[
			port(Side::North, 0, Flow::Input, b),
			port(Side::North, 1, Flow::Input, b),
			port(Side::North, 2, Flow::Input, b),
			port(Side::West, 1, Flow::Input, p),
			port(Side::South, 0, Flow::Output, b),
			port(Side::South, 1, Flow::Output, b),
			port(Side::South, 2, Flow::Output, b),
			port(Side::East, 1, Flow::Output, p),
		]
	);
}

#[test]
fn splitter_takes_input_on_north_and_outputs_on_the_other_three_sides() {
	let catalog = catalog();
	let b = Layer::Belt;
	assert_eq!(
		building(&catalog, "log_splitter").ports,
		[
			port(Side::North, 0, Flow::Input, b),
			port(Side::East, 0, Flow::Output, b),
			port(Side::South, 0, Flow::Output, b),
			port(Side::West, 0, Flow::Output, b),
		]
	);
}

#[test]
fn pipe_converger_is_a_one_tile_pipe_unit() {
	let catalog = catalog();
	let converger = building(&catalog, "log_pipe_converger");
	assert_eq!(converger.size, Size { w: 1, h: 1 });
	assert_eq!(converger.name, "Pipe Converger");
	assert_eq!(converger.ports.len(), 4);
	assert!(converger.ports.iter().all(|port| port.layer == Layer::Pipe));
}

#[test]
fn bridge_passes_items_straight_through_on_all_four_sides() {
	let catalog = catalog();
	let bridge = building(&catalog, "log_connector");
	let flows_on = |side| {
		bridge
			.ports
			.iter()
			.filter(|port| port.side == side)
			.map(|port| port.flow)
			.collect::<Vec<_>>()
	};
	for side in [Side::North, Side::East, Side::South, Side::West] {
		assert_eq!(flows_on(side), [Flow::Input, Flow::Output], "{side:?}");
	}
}

#[test]
fn power_pole_has_no_ports_and_no_draw_and_reaches_two_tiles() {
	let catalog = catalog();
	let pole = building(&catalog, "power_pole_2");
	assert_eq!(
		(
			pole.name.as_str(),
			pole.size,
			pole.ports.len(),
			pole.power_draw,
			pole.power_reach
		),
		("Relay Tower", Size { w: 3, h: 3 }, 0, 0, 2)
	);
}

#[test]
fn rejects_a_port_off_its_edge() {
	let mut texts = texts();
	let moved = include_str!("../../fixtures/FactoryBuildingTable.json").replacen("\"z\": 2", "\"z\": 1", 1);
	texts.insert(Table::Building, moved);
	let err = convert("v", &texts).expect_err("port moved inside the footprint");
	assert!(
		matches!(
			err,
			ConvertError::PortOffEdge {
				x: 0,
				y: 1,
				side: Side::North,
				..
			}
		),
		"{err}"
	);
}

#[test]
fn the_bundled_catalog_carries_the_wiki_behaviour() {
	let catalog = Catalog::bundled().expect("bundled catalog");
	let vaporizer = building(&catalog, "gas_dispersing_unit");
	let environment = vaporizer.environment.as_ref().expect("gas environment");
	assert_eq!((environment.radius, environment.min_rate), (5, 6));
	assert_eq!(environment.gases.len(), 5);

	let expanded = building(&catalog, "expanded_crucible");
	assert_eq!(expanded.passthrough, Some(Passthrough { solid: 1, fluid: 2 }));
	let slots = expanded.cache_slots.as_ref().expect("cache slots");
	assert_eq!(
		(slots.max, slots.source.as_ref()),
		(2, Some(&BuildingId("reactor_crucible".into())))
	);

	let transmuter = building(&catalog, "fluid_gas_transmuting_unit");
	let activation = transmuter.activation.as_ref().expect("activation");
	assert_eq!(
		(activation.port, activation.min_rate, activation.max_rate),
		(2, 6, 6)
	);

	// The forge projects its array north and takes Xiragen from the west, as the gameheads capture
	// and the game show; AKEData lists the port on the north side.
	let forge = building(&catalog, "forge_of_luminance");
	assert_eq!(forge.formation_slots.as_deref(), Some(&[Side::North][..]));
	assert_eq!(forge.ports[0].side, Side::West);
	assert_eq!(forge.activation.as_ref().expect("activation").max_rate, 30);

	let recipe = catalog
		.recipe(&RecipeId("pyrrolite_gas_from_hetonite_gas_and_xiragen".into()))
		.expect("gas reactor recipe");
	assert_eq!(recipe.required_environment, Some(ItemId("acridgen".into())));
}

#[test]
fn rejects_an_oblique_rotation() {
	assert_eq!(side_of(45, Flow::Output), None);
	assert_eq!(side_of(-90, Flow::Output), Some(Side::West));
}
