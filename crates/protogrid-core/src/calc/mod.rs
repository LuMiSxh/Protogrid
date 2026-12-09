// SPDX-License-Identifier: MPL-2.0
//! Recipe arithmetic: what a sheet makes and uses per minute, and what a target rate needs.
//!
//! A recipe run takes `duration_seconds`, so one machine runs `60 / duration_seconds` times a
//! minute. Rates are items per minute. A chance byproduct replaces the outputs in some runs, so both
//! count at their expected value per run.
//!
//! Recipe choice: an item that several recipes make takes the recipe with the fewest raw items per
//! unit, then the fewest machines per unit, then the lowest recipe id. The costs are built up
//! cheapest first, and a recipe is only offered once all its inputs are costed. A loop that returns
//! more of an item than it takes (a seed that grows into more seeds) is the one exception: its items
//! are costed as free so the loop's recipes can be chosen, and the plan lists them as seeded.
//! A [`RecipeChoices`] entry overrides the choice for an item and must name one of its recipes.
//!
//! Sizing: the plan runs in steady state. Each chosen recipe runs as often as the items it is chosen
//! for are used, by the targets and by every recipe in the plan, less what other recipes make of
//! them on the side, so byproducts and loop returns feed back. A loop that cannot settle (it returns
//! no more than it takes) is reported as [`CalcError::Cycle`].
//!
//! Inputs: an [`InputPolicy`] says which items the plan may draw on directly. Every other item must
//! be made from them, or the plan fails with [`CalcError::Unsupplied`], naming the items it lacks.

mod plan;
mod throughput;

use std::collections::BTreeMap;

use crate::catalog::{ItemId, RecipeDef, RecipeId};

pub use plan::{CalcError, InputPolicy, Plan, PlanStep, Target, Totals, plan};
pub(crate) use throughput::facility_rate;
pub use throughput::{FacilityRate, SheetThroughput, sheet_throughput};

const SECONDS_PER_MINUTE: f64 = 60.0;
const PERCENT: f64 = 100.0;

/// Float slack: a machine count or surplus this close to a whole number counts as that number.
const EPSILON: f64 = 1e-9;

/// Items per minute, by item.
pub type Rates = BTreeMap<ItemId, f64>;

/// The recipe to take for an item that several recipes make.
pub type RecipeChoices = BTreeMap<ItemId, RecipeId>;

/// What `recipe` takes and makes at `runs` runs a minute.
fn run_flows(recipe: &RecipeDef, runs: f64) -> (Rates, Rates) {
	let mut inputs = Rates::new();
	let mut outputs = Rates::new();
	add_flows(&mut inputs, inputs_per_run(recipe), runs);
	add_flows(&mut outputs, outputs_per_run(recipe), runs);
	(inputs, outputs)
}

/// Items a recipe takes per run, with the count of each.
fn inputs_per_run(recipe: &RecipeDef) -> impl Iterator<Item = (&ItemId, f64)> + '_ {
	recipe
		.inputs
		.iter()
		.map(|stack| (&stack.item, f64::from(stack.count)))
}

/// Items a recipe makes per run at their expected counts: the outputs in the runs the byproduct does
/// not replace, and the byproduct in the runs it does.
fn outputs_per_run(recipe: &RecipeDef) -> impl Iterator<Item = (&ItemId, f64)> + '_ {
	let replaced = recipe
		.byproduct
		.as_ref()
		.map_or(0.0, |extra| f64::from(extra.chance_percent) / PERCENT);
	recipe
		.outputs
		.iter()
		.map(move |stack| (&stack.item, f64::from(stack.count) * (1.0 - replaced)))
		.chain(
			recipe
				.byproduct
				.iter()
				.map(move |extra| (&extra.item, f64::from(extra.count) * replaced)),
		)
}

/// Adds the items of `flows`, each an amount per run, run `runs` times a minute to `rates`.
fn add_flows<'a>(rates: &mut Rates, flows: impl IntoIterator<Item = (&'a ItemId, f64)>, runs: f64) {
	for (item, amount) in flows {
		*rates.entry(item.clone()).or_default() += runs * amount;
	}
}

fn add_rates(total: &mut Rates, rates: &Rates) {
	for (item, rate) in rates {
		*total.entry(item.clone()).or_default() += rate;
	}
}
