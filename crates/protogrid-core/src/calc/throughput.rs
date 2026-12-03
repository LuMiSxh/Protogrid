// SPDX-License-Identifier: MPL-2.0
//! What the facilities of a sheet make and use per minute.

use super::*;

use crate::catalog::{Catalog, RecipeId};
use crate::model::{FacilityId, Sheet};

/// What one facility makes and uses per minute while it runs its recipe.
#[derive(Debug, Clone, PartialEq)]
pub struct FacilityRate {
	pub facility: FacilityId,
	pub recipe: RecipeId,
	pub inputs: Rates,
	pub outputs: Rates,
}

/// The per-minute flows of the facilities of a sheet that run a recipe.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SheetThroughput {
	pub facilities: Vec<FacilityRate>,
	/// Outputs of every facility, summed.
	pub produced: Rates,
	/// Inputs of every facility, summed.
	pub consumed: Rates,
}

impl SheetThroughput {
	/// `produced - consumed` for every item either side touches. Negative means the sheet draws the
	/// item from outside; positive means the sheet leaves it over.
	pub fn net(&self) -> Rates {
		let mut net = self.produced.clone();
		for (item, rate) in &self.consumed {
			*net.entry(item.clone()).or_default() -= rate;
		}
		net
	}
}

/// Totals the flows of the facilities of `sheet` that have a recipe `catalog` knows. Facilities
/// without one are left out, as [`crate::power_report`] leaves out unknown buildings.
pub fn sheet_throughput(sheet: &Sheet, catalog: &Catalog) -> SheetThroughput {
	let facilities: Vec<FacilityRate> = sheet
		.facilities
		.iter()
		.filter_map(|(&facility, placed)| {
			let mut merged: Option<FacilityRate> = None;
			for recipe in placed.recipes().filter_map(|id| catalog.recipe(id)) {
				let rate = facility_rate(facility, recipe);
				match &mut merged {
					Some(merged) => {
						add_rates(&mut merged.inputs, &rate.inputs);
						add_rates(&mut merged.outputs, &rate.outputs);
					}
					None => merged = Some(rate),
				}
			}
			merged
		})
		.collect();
	let mut throughput = SheetThroughput::default();
	for rate in &facilities {
		add_rates(&mut throughput.produced, &rate.outputs);
		add_rates(&mut throughput.consumed, &rate.inputs);
	}
	throughput.facilities = facilities;
	throughput
}

pub(crate) fn facility_rate(facility: FacilityId, recipe: &RecipeDef) -> FacilityRate {
	let (inputs, outputs) = run_flows(recipe, SECONDS_PER_MINUTE / recipe.duration_seconds);
	FacilityRate {
		facility,
		recipe: recipe.id.clone(),
		inputs,
		outputs,
	}
}
