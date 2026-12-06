// SPDX-License-Identifier: MPL-2.0
//! `plan_production`: the recipe plan for target rates, named for the agent.

use std::collections::BTreeSet;

use protogrid_core::calc::{self, InputPolicy, Plan, PlanStep, Rates, RecipeChoices, Target};
use protogrid_core::catalog::{Catalog, ItemId};
use serde::Deserialize;
use serde_json::{Value, json};

use super::AgentTools;
use super::error::ToolError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlanArgs {
	targets: Vec<TargetArgs>,
	inputs: Option<InputsArg>,
	#[serde(default)]
	recipes: RecipeChoices,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetArgs {
	item: ItemId,
	per_minute: f64,
}

/// `all_base` for the base materials, or the exact items the plan may draw on.
#[derive(Deserialize)]
#[serde(untagged)]
enum InputsArg {
	Keyword(Keyword),
	Only(BTreeSet<ItemId>),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Keyword {
	AllBase,
}

impl InputsArg {
	fn into_policy(self) -> InputPolicy {
		match self {
			Self::Keyword(_) => InputPolicy::AllRaw,
			Self::Only(items) => InputPolicy::Only(items),
		}
	}
}

impl AgentTools {
	pub(super) fn plan_production(&self, args: PlanArgs) -> Result<Value, ToolError> {
		let targets: Vec<Target> = args
			.targets
			.into_iter()
			.map(|target| Target {
				item: target.item,
				per_minute: target.per_minute,
			})
			.collect();
		let policy = args.inputs.map_or(InputPolicy::AllRaw, InputsArg::into_policy);
		let session = self.shared.lock();
		let plan = calc::plan(session.catalog(), &targets, &args.recipes, &policy)?;
		plan_json(session.catalog(), &plan)
	}
}

/// The plan with names beside the ids, and the power and floor space its machines take.
fn plan_json(catalog: &Catalog, plan: &Plan) -> Result<Value, ToolError> {
	let steps = plan
		.steps
		.iter()
		.map(|step| plan_step_json(catalog, step))
		.collect::<Result<Vec<_>, _>>()?;
	let totals = plan.totals(catalog);
	Ok(json!({
		"steps": steps,
		"raw_inputs": named_rates(catalog, &plan.raw_inputs)?,
		"byproducts": named_rates(catalog, &plan.byproducts)?,
		"seeded": seeded(catalog, &plan.seeded)?,
		"power_draw": totals.power_draw,
		"footprint_tiles": totals.footprint_tiles,
	}))
}

fn plan_step_json(catalog: &Catalog, step: &PlanStep) -> Result<Value, ToolError> {
	let building = lookup(
		catalog.building(&step.building),
		"UnknownBuilding",
		&step.building.0,
	)?;
	Ok(json!({
		"recipe": step.recipe,
		"building": { "id": step.building, "name": building.name },
		"runs_per_minute": step.runs_per_minute,
		"machines": step.machines,
		"machines_rounded_up": step.machines_rounded_up,
		"inputs_per_minute": named_rates(catalog, &step.inputs)?,
		"outputs_per_minute": named_rates(catalog, &step.outputs)?,
	}))
}

/// Items with their names and a per-minute rate, in item-id order.
fn named_rates(catalog: &Catalog, rates: &Rates) -> Result<Vec<Value>, ToolError> {
	rates
		.iter()
		.map(|(item, rate)| {
			Ok(json!({ "item": item, "name": item_name(catalog, item)?, "per_minute": rate }))
		})
		.collect()
}

fn seeded(catalog: &Catalog, items: &BTreeSet<ItemId>) -> Result<Vec<Value>, ToolError> {
	items
		.iter()
		.map(|item| {
			Ok(json!({ "item": item, "name": item_name(catalog, item)?, "note": "needs one unit to start" }))
		})
		.collect()
}

fn item_name<'a>(catalog: &'a Catalog, item: &ItemId) -> Result<&'a str, ToolError> {
	lookup(catalog.item(item), "UnknownItem", &item.0).map(|def| def.name.as_str())
}

fn lookup<'a, T>(found: Option<&'a T>, kind: &str, id: &str) -> Result<&'a T, ToolError> {
	found.ok_or_else(|| ToolError::new(kind, format!("`{id}` is not in the catalog")))
}
