// SPDX-License-Identifier: MPL-2.0
//! Production planning: the recipes and machines that meet a target rate.

use super::*;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::catalog::{BuildingId, Catalog, RecipeId};

/// The recipes that make each item, in recipe-id order.
type Makers<'a> = BTreeMap<&'a ItemId, Vec<&'a RecipeDef>>;

/// An item the user wants, at a rate in items per minute.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
	pub item: ItemId,
	pub per_minute: f64,
}

/// Which items a plan may draw on directly, without a recipe making them.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum InputPolicy {
	/// The base materials: items the catalog marks as extracted (ores, pumped fluids, gases) and
	/// items no recipe makes (gathered plants and the like).
	#[default]
	AllRaw,
	/// Exactly these items, even where a recipe makes them. Every other item must be made from them.
	Only(BTreeSet<ItemId>),
}

/// One recipe of a plan, run often enough to meet the plan's demand.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanStep {
	pub recipe: RecipeId,
	pub building: BuildingId,
	pub runs_per_minute: f64,
	/// Items the step takes a minute.
	pub inputs: Rates,
	/// Items the step makes a minute, a byproduct at its expected count.
	pub outputs: Rates,
	/// Machines the step needs; fractional when the demand does not fill a whole machine.
	pub machines: f64,
	/// `machines` rounded up: the buildings to place.
	pub machines_rounded_up: u32,
}

/// A plan that meets every target. Steps run consumers before the recipes that feed them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
	pub steps: Vec<PlanStep>,
	/// Items the policy supplies, and the rate the plan draws on each.
	pub raw_inputs: Rates,
	/// Items the plan makes beyond what it uses, and the surplus rate of each.
	pub byproducts: Rates,
	/// Items of a self-sustaining loop (a seed that grows into more seeds). The loop needs one unit
	/// of each to start and draws nothing from outside afterwards.
	pub seeded: BTreeSet<ItemId>,
	/// Gas consumed by environment providers, per minute.
	pub environment: Rates,
	/// Environment providers needed, by the gas they disperse.
	pub environment_providers: BTreeMap<ItemId, u32>,
	/// Cache hosts the plan places, by host building: an Expanded Crucible that runs several
	/// Reactor Crucible recipes in one footprint.
	pub hosts: BTreeMap<BuildingId, u32>,
}

/// The power and floor space of the machines a plan places.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
	pub power_draw: u64,
	pub footprint_tiles: u64,
}

impl Plan {
	/// What the machines of every step, rounded up, draw and cover. A building missing from
	/// `catalog` counts for nothing.
	pub fn totals(&self, catalog: &Catalog) -> Totals {
		let mut totals = Totals::default();
		for (host, count) in host_counts(catalog, &self.steps) {
			let Some(building) = catalog.building(&host) else {
				continue;
			};
			totals.power_draw += u64::from(count) * u64::from(building.power_draw);
			totals.footprint_tiles +=
				u64::from(count) * u64::from(building.size.w) * u64::from(building.size.h);
		}
		for step in &self.steps {
			if host_for(catalog, step).is_some() {
				continue;
			}
			let Some(building) = catalog.building(&step.building) else {
				continue;
			};
			let machines = u64::from(step.machines_rounded_up);
			totals.power_draw += machines * u64::from(building.power_draw);
			totals.footprint_tiles += machines * u64::from(building.size.w) * u64::from(building.size.h);
		}
		self.environment_providers
			.iter()
			.fold(totals, |totals, (gas, &count)| {
				let Some(provider) = catalog.environment_providers(gas).next() else {
					return totals;
				};
				Totals {
					power_draw: totals.power_draw + u64::from(count) * u64::from(provider.power_draw),
					footprint_tiles: totals.footprint_tiles
						+ u64::from(count) * u64::from(provider.size.w) * u64::from(provider.size.h),
				}
			})
	}
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CalcError {
	#[error("item {0:?} is not in the catalog")]
	UnknownItem(ItemId),
	#[error("target rate of {0:?} must be a positive, finite number")]
	InvalidRate(ItemId),
	#[error("recipe {recipe:?} does not make {item:?}")]
	InvalidChoice { item: ItemId, recipe: RecipeId },
	/// The items the inputs lack: ones no recipe makes, or that only a loop without an entry makes.
	#[error("the inputs lack {0:?}")]
	Unsupplied(Vec<ItemId>),
	/// A loop that returns no more than it takes, or a run size that came out non-finite.
	#[error("recipes {0:?} feed each other without making a surplus")]
	Cycle(Vec<RecipeId>),
	#[error("no building in the catalog can disperse an environment of {gas:?}")]
	NoEnvironmentProvider { gas: ItemId },
}

/// The recipes that run to make every target at its rate, from `catalog`'s recipes.
pub fn plan(
	catalog: &Catalog,
	targets: &[Target],
	choices: &RecipeChoices,
	policy: &InputPolicy,
) -> Result<Plan, CalcError> {
	validate_targets(catalog, targets)?;
	let sources = Sources::new(catalog, policy);
	let supplies = cheapest(&sources);
	let selection = select(&sources, &supplies, targets, choices)?;
	let ordered = consumers_first(&selection);
	let sized = size_runs(&ordered.recipes, &selection.chosen, targets)
		.ok_or_else(|| CalcError::Cycle(ordered.loop_found.unwrap_or_default()))?;
	assemble(&sources, targets, &selection, &sized)
}

fn validate_targets(catalog: &Catalog, targets: &[Target]) -> Result<(), CalcError> {
	for target in targets {
		if catalog.item(&target.item).is_none() {
			return Err(CalcError::UnknownItem(target.item.clone()));
		}
		if !(target.per_minute.is_finite() && target.per_minute > 0.0) {
			return Err(CalcError::InvalidRate(target.item.clone()));
		}
	}
	Ok(())
}

/// The items a plan may draw on, and the recipes that make everything else.
struct Sources<'a> {
	policy: &'a InputPolicy,
	catalog: &'a Catalog,
	makers: Makers<'a>,
}

impl<'a> Sources<'a> {
	fn new(catalog: &'a Catalog, policy: &'a InputPolicy) -> Self {
		let mut makers = Makers::new();
		for recipe in catalog.recipes.values() {
			for (item, _) in outputs_per_run(recipe) {
				makers.entry(item).or_default().push(recipe);
			}
		}
		Self {
			policy,
			catalog,
			makers,
		}
	}

	/// Whether the plan draws `item` directly. An item the policy supplies takes no recipe.
	fn supplies(&self, item: &ItemId) -> bool {
		match self.policy {
			InputPolicy::AllRaw => {
				self.catalog.item(item).is_some_and(|def| def.extracted) || !self.makers.contains_key(item)
			}
			InputPolicy::Only(items) => items.contains(item),
		}
	}
}

/// The cheapest supply of each item the policy's inputs can make.
#[derive(Debug, Clone, Copy)]
struct Supply<'a> {
	recipe: &'a RecipeDef,
	/// Raw items per unit made.
	cost: f64,
	/// Machines per unit made per minute.
	machines: f64,
	/// The supply closes a loop that returns more than it takes, so it costs one unit to start.
	seeded: bool,
}

/// What the cost fixpoint has settled so far.
#[derive(Default)]
struct Costing<'a> {
	fixed: BTreeMap<&'a ItemId, Supply<'a>>,
	/// Loop items taken as free until their own supply is fixed.
	seeded: BTreeSet<&'a ItemId>,
}

impl Costing<'_> {
	/// Whether `item` still needs a supply: no policy input, not fixed, not seeded.
	fn is_open(&self, item: &ItemId, sources: &Sources<'_>) -> bool {
		!sources.supplies(item) && !self.fixed.contains_key(item) && !self.seeded.contains(item)
	}
}

/// Fixes the cheapest supply of items one at a time. Each step takes the best offer among the items
/// whose recipe inputs are all fixed or supplied. When none is left, a loop that returns more than
/// it takes is seeded: it is free in steady state and its items become offerable.
fn cheapest<'a>(sources: &Sources<'a>) -> BTreeMap<&'a ItemId, Supply<'a>> {
	let mut costing = Costing::default();
	loop {
		if let Some((item, supply)) = best_offer(sources, &costing) {
			let seeded = costing.seeded.contains(item);
			costing.fixed.insert(item, Supply { seeded, ..supply });
		} else if let Some(item) = loop_to_seed(sources, &costing) {
			costing.seeded.insert(item);
		} else {
			return costing.fixed;
		}
	}
}

fn best_offer<'a>(sources: &Sources<'a>, costing: &Costing<'a>) -> Option<(&'a ItemId, Supply<'a>)> {
	sources
		.makers
		.iter()
		.filter(|&(&item, _)| !costing.fixed.contains_key(item) && !sources.supplies(item))
		.flat_map(|(&item, recipes)| {
			recipes
				.iter()
				.filter_map(move |&recipe| offer(item, recipe, sources, costing))
		})
		.min_by(|(item_a, a), (item_b, b)| {
			a.cost
				.total_cmp(&b.cost)
				.then(a.machines.total_cmp(&b.machines))
				.then_with(|| a.recipe.id.cmp(&b.recipe.id))
				.then_with(|| item_a.cmp(item_b))
		})
}

/// The supply of `item` by `recipe`, when every input of the recipe is fixed, supplied or seeded.
fn offer<'a>(
	item: &'a ItemId,
	recipe: &'a RecipeDef,
	sources: &Sources<'a>,
	costing: &Costing<'a>,
) -> Option<(&'a ItemId, Supply<'a>)> {
	let amount: f64 = outputs_per_run(recipe)
		.filter(|(made, _)| *made == item)
		.map(|(_, amount)| amount)
		.sum();
	let input_cost: f64 = inputs_per_run(recipe)
		.map(|(input, count)| unit_cost(input, sources, costing).map(|cost| count * cost))
		.sum::<Option<f64>>()?;
	Some((
		item,
		Supply {
			recipe,
			cost: input_cost / amount,
			machines: recipe.duration_seconds / (SECONDS_PER_MINUTE * amount),
			seeded: false,
		},
	))
}

/// Raw items one unit of `item` costs, when it is fixed, supplied or seeded.
fn unit_cost(item: &ItemId, sources: &Sources<'_>, costing: &Costing<'_>) -> Option<f64> {
	costing
		.fixed
		.get(item)
		.map(|supply| supply.cost)
		.or_else(|| sources.supplies(item).then_some(1.0))
		.or_else(|| costing.seeded.contains(item).then_some(0.0))
}

/// Longest loop, in recipes, the seed search follows. Game loops take two.
const MAX_LOOP: usize = 6;

/// An item reaching `to` by one recipe, which makes `gain` of it for each unit of the item it
/// comes from.
struct Edge<'a> {
	to: &'a ItemId,
	gain: f64,
}

type Edges<'a> = BTreeMap<&'a ItemId, Vec<Edge<'a>>>;

/// An item to seed: one that a loop of open items returns more of than it takes, when everything
/// else its recipes need is already costed. Plants and seeds are the loops in the game data.
fn loop_to_seed<'a>(sources: &Sources<'a>, costing: &Costing<'a>) -> Option<&'a ItemId> {
	let edges = open_edges(sources, costing);
	edges.keys().find_map(|&start| gainful_loop(start, &edges))
}

/// Edges between open items: one per recipe that has a single open input, so all else is costed.
fn open_edges<'a>(sources: &Sources<'a>, costing: &Costing<'a>) -> Edges<'a> {
	let mut edges = Edges::new();
	for (&item, recipes) in &sources.makers {
		if !costing.is_open(item, sources) {
			continue;
		}
		for &recipe in recipes {
			let open: Vec<(&ItemId, f64)> = inputs_per_run(recipe)
				.filter(|(input, _)| costing.is_open(input, sources))
				.collect();
			if let [(from, taken)] = open[..] {
				let made: f64 = outputs_per_run(recipe)
					.filter(|(out, _)| *out == item)
					.map(|(_, amount)| amount)
					.sum();
				edges.entry(from).or_default().push(Edge {
					to: item,
					gain: made / taken,
				});
			}
		}
	}
	edges
}

/// The item a loop through `start` should be seeded at, when it returns more than it takes: the
/// item made by the loop's most multiplying recipe.
fn gainful_loop<'a>(start: &'a ItemId, edges: &Edges<'a>) -> Option<&'a ItemId> {
	extend_loop(start, start, 1.0, &mut Vec::new(), edges)
}

fn extend_loop<'a>(
	at: &'a ItemId,
	start: &'a ItemId,
	gain: f64,
	path: &mut Vec<(&'a ItemId, f64)>,
	edges: &Edges<'a>,
) -> Option<&'a ItemId> {
	for edge in edges.get(at).into_iter().flatten() {
		let total = gain * edge.gain;
		if edge.to == start {
			if total > 1.0 + EPSILON {
				let closing = (start, edge.gain);
				return path
					.iter()
					.chain([&closing])
					.max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0)))
					.map(|&(item, _)| item);
			}
		} else if path.len() < MAX_LOOP && path.iter().all(|&(item, _)| item != edge.to) {
			path.push((edge.to, edge.gain));
			let found = extend_loop(edge.to, start, total, path, edges);
			path.pop();
			if found.is_some() {
				return found;
			}
		}
	}
	None
}

/// The recipes a plan runs, and the recipe the plan takes to make each item it draws on.
struct Selection<'a> {
	/// In recipe-id order.
	recipes: Vec<&'a RecipeDef>,
	chosen: BTreeMap<ItemId, &'a RecipeDef>,
	/// Chosen items whose supply closes a seeded loop.
	seeded: BTreeSet<ItemId>,
}

/// Picks the recipe for every item the targets need, then for the inputs of each picked recipe. An
/// item the policy supplies takes no recipe. Items nothing can supply fail with the leaves they lack.
fn select<'a>(
	sources: &Sources<'a>,
	supplies: &BTreeMap<&'a ItemId, Supply<'a>>,
	targets: &[Target],
	choices: &RecipeChoices,
) -> Result<Selection<'a>, CalcError> {
	let mut chosen: BTreeMap<ItemId, &'a RecipeDef> = BTreeMap::new();
	let mut seen: BTreeSet<&ItemId> = BTreeSet::new();
	let mut unsupplied: Vec<&ItemId> = Vec::new();
	let mut pending: VecDeque<&ItemId> = targets.iter().map(|target| &target.item).collect();
	while let Some(item) = pending.pop_front() {
		if sources.supplies(item) || !seen.insert(item) {
			continue;
		}
		let Some(recipe) = made_by(item, sources, supplies, choices)? else {
			unsupplied.push(item);
			continue;
		};
		chosen.insert(item.clone(), recipe);
		pending.extend(recipe.inputs.iter().map(|stack| &stack.item));
	}
	if !unsupplied.is_empty() {
		return Err(CalcError::Unsupplied(missing_leaves(
			&unsupplied,
			sources,
			supplies,
		)));
	}
	let recipes: BTreeMap<&RecipeId, &'a RecipeDef> =
		chosen.values().map(|&recipe| (&recipe.id, recipe)).collect();
	let seeded = chosen
		.keys()
		.filter(|item| supplies.get(item).is_some_and(|supply| supply.seeded))
		.cloned()
		.collect();
	Ok(Selection {
		recipes: recipes.into_values().collect(),
		chosen,
		seeded,
	})
}

/// The recipe that makes `item` in the plan: the override when there is one, else the cheapest.
fn made_by<'a>(
	item: &ItemId,
	sources: &Sources<'a>,
	supplies: &BTreeMap<&ItemId, Supply<'a>>,
	choices: &RecipeChoices,
) -> Result<Option<&'a RecipeDef>, CalcError> {
	let Some(preferred) = choices.get(item) else {
		return Ok(supplies.get(item).map(|supply| supply.recipe));
	};
	sources
		.makers
		.get(item)
		.into_iter()
		.flatten()
		.copied()
		.find(|recipe| &recipe.id == preferred)
		.map(Some)
		.ok_or_else(|| CalcError::InvalidChoice {
			item: item.clone(),
			recipe: preferred.clone(),
		})
}

/// The items the inputs lack to make `items`: the ones with no recipe, and the entry of a loop that
/// only feeds itself. Of an item's recipes, the one lacking the fewest leaves is followed.
fn missing_leaves(
	items: &[&ItemId],
	sources: &Sources<'_>,
	supplies: &BTreeMap<&ItemId, Supply<'_>>,
) -> Vec<ItemId> {
	let mut search = LeafSearch {
		sources,
		supplies,
		path: Vec::new(),
		known: BTreeMap::new(),
	};
	let leaves: BTreeSet<ItemId> = items.iter().flat_map(|item| search.leaves(item)).collect();
	leaves.into_iter().collect()
}

struct LeafSearch<'s, 'a> {
	sources: &'s Sources<'a>,
	supplies: &'s BTreeMap<&'a ItemId, Supply<'a>>,
	/// Items being traced; meeting one again closes a loop, and that item is the leaf.
	path: Vec<ItemId>,
	known: BTreeMap<ItemId, BTreeSet<ItemId>>,
}

impl LeafSearch<'_, '_> {
	fn leaves(&mut self, item: &ItemId) -> BTreeSet<ItemId> {
		if let Some(known) = self.known.get(item) {
			return known.clone();
		}
		let itself = || BTreeSet::from([item.clone()]);
		if self.path.contains(item) {
			return itself();
		}
		let sources = self.sources;
		let recipes = sources.makers.get(item).map_or(&[][..], Vec::as_slice);
		self.path.push(item.clone());
		let lacking = recipes
			.iter()
			.map(|recipe| self.input_leaves(recipe))
			.min_by_key(BTreeSet::len);
		self.path.pop();
		let leaves = lacking.filter(|leaves| !leaves.is_empty()).unwrap_or_else(itself);
		self.known.insert(item.clone(), leaves.clone());
		leaves
	}

	fn input_leaves(&mut self, recipe: &RecipeDef) -> BTreeSet<ItemId> {
		let mut leaves = BTreeSet::new();
		for (input, _) in inputs_per_run(recipe) {
			if !self.sources.supplies(input) && !self.supplies.contains_key(input) {
				leaves.extend(self.leaves(input));
			}
		}
		leaves
	}
}

/// The selected recipes, consumers first, and a loop among them if there is one.
struct Ordered<'a> {
	recipes: Vec<&'a RecipeDef>,
	loop_found: Option<Vec<RecipeId>>,
}

/// Orders the selected recipes so that each comes after every recipe consuming what it makes. A loop
/// has no such order: its closing edge is skipped and the loop is reported.
fn consumers_first<'a>(selection: &Selection<'a>) -> Ordered<'a> {
	let mut walk = Walk::default();
	for &recipe in &selection.recipes {
		walk.visit(recipe, selection);
	}
	Ordered {
		recipes: walk.order,
		loop_found: walk.loop_found,
	}
}

#[derive(Default)]
struct Walk<'a> {
	/// Recipes on the current depth-first path; meeting one again closes a loop.
	path: Vec<&'a RecipeDef>,
	done: BTreeSet<&'a RecipeId>,
	order: Vec<&'a RecipeDef>,
	loop_found: Option<Vec<RecipeId>>,
}

impl<'a> Walk<'a> {
	/// Follows edges from a recipe to the selected recipes consuming an item it is chosen to make. A
	/// recipe is pushed after all of them, so `order` lists consumers first.
	fn visit(&mut self, recipe: &'a RecipeDef, selection: &Selection<'a>) {
		if self.done.contains(&recipe.id) {
			return;
		}
		if let Some(start) = self.path.iter().position(|on_path| on_path.id == recipe.id) {
			self.loop_found.get_or_insert_with(|| {
				self.path[start..]
					.iter()
					.map(|on_path| on_path.id.clone())
					.chain([recipe.id.clone()])
					.collect()
			});
			return;
		}
		self.path.push(recipe);
		for consumer in selection
			.recipes
			.iter()
			.copied()
			.filter(|consumer| feeds(&selection.chosen, recipe, consumer))
		{
			self.visit(consumer, selection);
		}
		self.path.pop();
		self.done.insert(&recipe.id);
		self.order.push(recipe);
	}
}

/// Whether `consumer` takes an item that `producer` is chosen to make.
fn feeds(chosen: &BTreeMap<ItemId, &RecipeDef>, producer: &RecipeDef, consumer: &RecipeDef) -> bool {
	inputs_per_run(consumer).any(|(input, _)| is_chosen_for(chosen, producer, input))
}

/// Whether the plan takes `recipe` to make `item`.
fn is_chosen_for(chosen: &BTreeMap<ItemId, &RecipeDef>, recipe: &RecipeDef, item: &ItemId) -> bool {
	chosen.get(item).is_some_and(|maker| maker.id == recipe.id)
}

/// Passes the run sizing makes before it gives up on a loop that does not settle.
const MAX_PASSES: usize = 5000;

/// Relative change below which a run rate counts as settled.
const SETTLED: f64 = 1e-13;

/// Runs per minute of each recipe, in `order`, in steady state: every item a recipe is chosen for
/// is made as fast as the targets and the other recipes use it, less what other recipes make of it
/// on the side. A loop that returns more than it takes settles; one that does not gives `None`.
fn size_runs<'a>(
	order: &[&'a RecipeDef],
	chosen: &BTreeMap<ItemId, &RecipeDef>,
	targets: &[Target],
) -> Option<Vec<(&'a RecipeDef, f64)>> {
	let demand = demand_of(targets);
	let mut runs = vec![0.0; order.len()];
	for _ in 0..MAX_PASSES {
		let (produced, consumed) = flows(order, &runs, &demand);
		let next: Vec<f64> = order
			.iter()
			.zip(&runs)
			.map(|(recipe, &current)| runs_needed(recipe, current, chosen, &produced, &consumed))
			.collect();
		if !next.iter().all(|runs| runs.is_finite()) {
			return None;
		}
		let settled = next
			.iter()
			.zip(&runs)
			.all(|(new, old)| (new - old).abs() <= SETTLED * new);
		runs = next;
		if settled {
			return Some(order.iter().copied().zip(runs).collect());
		}
	}
	None
}

/// What the recipes make and use per minute at `runs`, the targets counted as use.
fn flows(order: &[&RecipeDef], runs: &[f64], demand: &Rates) -> (Rates, Rates) {
	let mut produced = Rates::new();
	let mut consumed = demand.clone();
	for (recipe, &runs) in order.iter().zip(runs) {
		add_flows(&mut produced, outputs_per_run(recipe), runs);
		add_flows(&mut consumed, inputs_per_run(recipe), runs);
	}
	(produced, consumed)
}

/// Runs of `recipe`, now at `current`, that make each item it is chosen for as fast as it is used
/// once the other recipes' share of it is counted.
fn runs_needed(
	recipe: &RecipeDef,
	current: f64,
	chosen: &BTreeMap<ItemId, &RecipeDef>,
	produced: &Rates,
	consumed: &Rates,
) -> f64 {
	outputs_per_run(recipe)
		.filter(|(made, _)| is_chosen_for(chosen, recipe, made))
		.map(|(made, amount)| {
			let others = produced.get(made).copied().unwrap_or_default() - current * amount;
			(consumed.get(made).copied().unwrap_or_default() - others) / amount
		})
		.fold(0.0, f64::max)
}

/// Totals what the sized recipes make and use, then reads off the drawn and surplus items.
fn assemble(
	sources: &Sources<'_>,
	targets: &[Target],
	selection: &Selection<'_>,
	sized: &[(&RecipeDef, f64)],
) -> Result<Plan, CalcError> {
	let (recipes, runs): (Vec<&RecipeDef>, Vec<f64>) = sized.iter().copied().unzip();
	let (produced, consumed) = flows(&recipes, &runs, &demand_of(targets));
	let raw_inputs = consumed
		.iter()
		.filter(|(item, _)| sources.supplies(item))
		.filter_map(|(item, used)| {
			let drawn = used - produced.get(item).copied().unwrap_or_default();
			(drawn > EPSILON).then(|| (item.clone(), drawn))
		})
		.collect();
	let byproducts = produced
		.iter()
		.filter_map(|(item, made)| {
			let surplus = made - consumed.get(item).copied().unwrap_or_default();
			(surplus > EPSILON).then(|| (item.clone(), surplus))
		})
		.collect();
	let steps: Vec<PlanStep> = sized
		.iter()
		.map(|&(recipe, runs)| plan_step(recipe, runs))
		.collect();
	let (environment, environment_providers) = environment_demand(sources.catalog, &steps)?;
	let hosts = host_counts(sources.catalog, &steps);
	Ok(Plan {
		steps,
		raw_inputs,
		byproducts,
		seeded: selection.seeded.clone(),
		environment,
		environment_providers,
		hosts,
	})
}

/// The cache host that can run `step`'s recipe in one footprint, if any.
fn host_for<'a>(catalog: &'a Catalog, step: &PlanStep) -> Option<&'a crate::catalog::BuildingDef> {
	let recipe = catalog.recipe(&step.recipe)?;
	catalog
		.buildings
		.values()
		.find(|def| def.max_recipes() > 1 && catalog.hosts(def, recipe))
}

/// The cache hosts the steps need: one host per `max_recipes` machine slots of its hosted recipes.
fn host_counts(catalog: &Catalog, steps: &[PlanStep]) -> BTreeMap<BuildingId, u32> {
	let mut slots: BTreeMap<BuildingId, u32> = BTreeMap::new();
	for step in steps {
		if let Some(host) = host_for(catalog, step) {
			*slots.entry(host.id.clone()).or_default() += step.machines_rounded_up;
		}
	}
	slots
		.into_iter()
		.map(|(id, slots)| {
			let max = catalog.building(&id).map_or(1, |def| def.max_recipes());
			(id, slots.div_ceil(u32::from(max)))
		})
		.collect()
}

/// The gas every environment-gated step consumes and the providers it needs: one provider per
/// gated machine, each drawing the catalog's minimum rate.
fn environment_demand(
	catalog: &Catalog,
	steps: &[PlanStep],
) -> Result<(Rates, BTreeMap<ItemId, u32>), CalcError> {
	let mut gas = Rates::new();
	let mut providers: BTreeMap<ItemId, u32> = BTreeMap::new();
	for step in steps {
		let Some(gas_id) = catalog
			.recipe(&step.recipe)
			.and_then(|recipe| recipe.required_environment.as_ref())
		else {
			continue;
		};
		let provider = catalog
			.environment_providers(gas_id)
			.next()
			.and_then(|def| def.environment.as_ref())
			.ok_or_else(|| CalcError::NoEnvironmentProvider { gas: gas_id.clone() })?;
		let count = step.machines_rounded_up;
		*providers.entry(gas_id.clone()).or_default() += count;
		*gas.entry(gas_id.clone()).or_default() += f64::from(provider.min_rate) * f64::from(count);
	}
	Ok((gas, providers))
}

fn plan_step(recipe: &RecipeDef, runs: f64) -> PlanStep {
	let machines = runs * recipe.duration_seconds / SECONDS_PER_MINUTE;
	let (inputs, outputs) = run_flows(recipe, runs);
	PlanStep {
		recipe: recipe.id.clone(),
		building: recipe.building.clone(),
		runs_per_minute: runs,
		inputs,
		outputs,
		machines,
		machines_rounded_up: (machines - EPSILON).ceil() as u32,
	}
}

fn demand_of(targets: &[Target]) -> Rates {
	targets.iter().fold(Rates::new(), |mut demand, target| {
		*demand.entry(target.item.clone()).or_default() += target.per_minute;
		demand
	})
}
