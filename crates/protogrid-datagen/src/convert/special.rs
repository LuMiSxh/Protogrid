// SPDX-License-Identifier: MPL-2.0
//! Building behaviour that AKEData does not carry: environments, activation inputs, cache slots,
//! passthrough, formation arrays and the recipes that need a gaseous environment.
//!
//! The values come from the public wiki snapshot aefo pins (2026-08-01), except the formation
//! facts, which come from the gameheads.gg capture in `research/gameheads` (pinned with the
//! ver1.7 site data) and a check of the game itself. AKEData's `gasEnv` only names the environment
//! class (1 is Stable, 3 is Acrid), never the gas, so the recipe mapping is by recipe id here.

use std::collections::BTreeMap;

use protogrid_core::catalog::{
	Activation, BuildingId, CacheSlots, EnvironmentSpec, Formation, FormationKind, FormationKindRule, ItemId,
	ItemStack, Layer, Passthrough, PortDef, RecipeDef, Side,
};

/// Inergen, Xiragen, Aquagen, Acridgen and Heavy Xiragen.
fn environment_gases() -> Vec<ItemId> {
	[
		"item_gas_inert",
		"item_gas_xiranite",
		"item_gas_water",
		"item_gas_acid",
		"item_gas_xiranite_enr",
	]
	.map(|id| ItemId(id.to_owned()))
	.to_vec()
}

/// The Gas Dispersing Unit's gaseous environment: five accepted gases, a 13x13 area around its 3x3
/// footprint, and 6 a minute to activate.
pub(super) fn environment_of(id: &str) -> Option<EnvironmentSpec> {
	(id == "vaporizer_1").then(|| EnvironmentSpec {
		radius: 5,
		min_rate: 6,
		gases: environment_gases(),
	})
}

/// A dedicated catalyst input: the transmuting units need one special gas, apart from their recipe.
/// The forges of luminance take 6 Xiragen a minute to run but burn up to 30, whatever arrays they
/// project: checked in game, both the single and the Bipolar forge. The transmuting units take their
/// catalyst at the minimum rate the rules give.
pub(super) fn activation_of(id: &str) -> Option<Activation> {
	let (items, port, max_rate) = match id {
		"transmuter_1" => (vec![ItemId("item_liquid_xiranite".to_owned())], 2, 6),
		"transmuter_2" => (vec![ItemId("item_gas_xiranite".to_owned())], 2, 6),
		"magic_spawner_1" | "magic_spawner_2" => (vec![ItemId("item_gas_xiranite".to_owned())], 0, 30),
		_ => return None,
	};
	Some(Activation {
		port,
		items,
		min_rate: 6,
		max_rate,
	})
}

/// The sides each forge of luminance projects an array area on, one slot each: the Forge one, the
/// Bipolar Forge one north and one east, each slot's kind set on its own. From the gameheads
/// capture; the slot count and the per-slot kind choice are confirmed in game.
pub(super) fn formation_slots_of(id: &str) -> Option<Vec<Side>> {
	let slots = match id {
		"magic_spawner_1" => vec![Side::North],
		"magic_spawner_2" => vec![Side::North, Side::East],
		_ => return None,
	};
	Some(slots)
}

/// The forges take Xiragen on their west side while the array projects north: array up, port left,
/// checked in game and as gameheads' capture has it (`side: 3`). AKEData lists the port on the
/// north side, so the side is corrected here and the offset kept.
pub(super) fn port_side_of(id: &str, port: PortDef) -> PortDef {
	if matches!(id, "magic_spawner_1" | "magic_spawner_2") {
		PortDef {
			side: Side::West,
			..port
		}
	} else {
		port
	}
}

/// The formation rules as the gameheads capture models them. An area is a 5x5 square 4 tiles off
/// the forge's edge; a belt item inside gets one 10-second pulse, and `survives` is the share
/// still unconverted after a pulse at each level, its length capping the level. Stacking a
/// Luminous and a Turbid area makes an Equilibrium one.
pub(super) fn formation() -> Option<Formation> {
	let converts = |xiranite: &str, copper: &str| {
		BTreeMap::from([
			(
				ItemId("item_xiranite_powder".to_owned()),
				ItemId(xiranite.to_owned()),
			),
			(ItemId("item_copper_nugget".to_owned()), ItemId(copper.to_owned())),
		])
	};
	let mut kinds = BTreeMap::new();
	kinds.insert(
		FormationKind::Luminous,
		FormationKindRule {
			converts: converts("item_xiranite_ming", "item_copper_ming"),
			survives: [0.8, 0.6, 0.4, 0.0].to_vec(),
		},
	);
	kinds.insert(
		FormationKind::Turbid,
		FormationKindRule {
			converts: converts("item_xiranite_hui", "item_copper_hui"),
			survives: [0.8, 0.6, 0.4, 0.0].to_vec(),
		},
	);
	kinds.insert(
		FormationKind::Equilibrium,
		FormationKindRule {
			converts: converts("item_xiranite_enr_heng", "item_copper_enr_heng"),
			survives: [0.6, 0.2].to_vec(),
		},
	);
	Some(Formation {
		gap: 4,
		size: 5,
		pulse_seconds: 10,
		kinds,
	})
}

/// The per-level formation crafts the game lists beside the level-1 one; only the level-1 id
/// stays, because the level lives in the survival table, not in recipes.
pub(super) fn drops_formation_recipe(id: &str) -> bool {
	id.starts_with("formation_magic_") && !id.ends_with("_1")
}

/// The calculator-facing shape of a level-1 formation craft, as gameheads models it: the Forge of
/// Luminance runs it, five of the base item and a steady Xiragen input make five of the converted
/// one. The items stay AKEData's; only the machine and the amounts follow gameheads. Every other
/// craft passes through unchanged.
pub(super) fn formation_recipe_of(id: &str, mut def: RecipeDef) -> RecipeDef {
	if !id.starts_with("formation_magic_") || !id.ends_with("_1") {
		return def;
	}
	let Some(base) = def.inputs.first().cloned() else {
		return def;
	};
	let Some(converted) = def.outputs.first().cloned() else {
		return def;
	};
	def.building = BuildingId("magic_spawner_1".to_owned());
	def.inputs = [
		ItemStack {
			item: base.item,
			count: 5,
		},
		ItemStack {
			item: ItemId("item_gas_xiranite".to_owned()),
			count: 1,
		},
	]
	.to_vec();
	def.outputs = [ItemStack {
		item: converted.item,
		count: 5,
	}]
	.to_vec();
	def
}

/// Both crucibles forward one solid and up to two fluids they do not react.
pub(super) fn passthrough_of(id: &str) -> Option<Passthrough> {
	matches!(id, "mix_pool_1" | "mix_pool_2").then_some(Passthrough { solid: 1, fluid: 2 })
}

/// The Expanded Crucible hosts two Reactor Crucible recipes and joins them internally by pipe.
pub(super) fn cache_slots_of(id: &str) -> Option<CacheSlots> {
	(id == "mix_pool_2").then(|| CacheSlots {
		max: 2,
		source: Some(BuildingId("mix_pool_1".to_owned())),
		internal_layer: Layer::Pipe,
	})
}

/// The recipes that need a gaseous environment: Stable/Inergen for the Forge of the Sky and the
/// Purification Unit, Acrid/Acridgen for the Gas Reactor Globe.
pub(super) fn required_environment_of(recipe: &str) -> Option<ItemId> {
	let gas = match recipe {
		"xiranite_oven_xiranite_powder_2"
		| "liquid_purifier_gas_copper_enr_2"
		| "liquid_purifier_gas_xiranite_enr_2"
		| "gas_reactor_activity_copper_poly_gas_1" => "item_gas_inert",
		"gas_reactor_gas_copper_enr2_1" => "item_gas_acid",
		_ => return None,
	};
	Some(ItemId(gas.to_owned()))
}
