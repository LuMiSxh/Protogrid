// SPDX-License-Identifier: MPL-2.0
//! Building behaviour that AKEData does not carry: environments, activation inputs, cache slots,
//! passthrough and the recipes that need a gaseous environment.
//!
//! The values come from the public wiki snapshot aefo pins (2026-08-01). AKEData's `gasEnv` only
//! names the environment class (1 is Stable, 3 is Acrid), never the gas, so the recipe mapping is by
//! recipe id here.

use protogrid_core::catalog::{
	Activation, BuildingId, CacheSlots, EnvironmentSpec, ItemId, Layer, Passthrough,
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
pub(super) fn activation_of(id: &str) -> Option<Activation> {
	let (items, port) = match id {
		"transmuter_1" => (vec![ItemId("item_liquid_xiranite".to_owned())], 2),
		"transmuter_2" => (vec![ItemId("item_gas_xiranite".to_owned())], 2),
		_ => return None,
	};
	Some(Activation {
		port,
		items,
		min_rate: 6,
	})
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
