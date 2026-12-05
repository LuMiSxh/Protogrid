// SPDX-License-Identifier: MPL-2.0
//! The Plan window: the target item, its rate and the inputs a plan may draw on, the planner's result
//! for them, and the prompt that hands the plan to a connected agent.

use std::collections::BTreeSet;

use protogrid_core::SheetId;
use protogrid_core::calc::{self, InputPolicy, Plan, PlanStep, Target};
use protogrid_core::catalog::{Catalog, ItemDef, ItemId};
use rune::{El, ScrollSpec, TextEdit, Tx, col, row};

use crate::app::State;
use crate::recipes::{building_name, item_kinds, item_name, kind_name, kind_rank};
use crate::sprites::Sprites;
use crate::ui::{self, Icon, colors};

/// The most item matches listed under a search field.
const MATCHES: usize = 6;

/// What the Plan window asks for: a target item and rate, and where the plan may take items from.
pub struct Form {
	pub(crate) target_query: TextEdit,
	pub(crate) rate: TextEdit,
	pub(crate) target: Option<ItemId>,
	/// False: draw on every base material. True: draw on exactly `inputs`.
	pub(crate) restrict: bool,
	pub(crate) input_query: TextEdit,
	pub(crate) inputs: BTreeSet<ItemId>,
}

impl Default for Form {
	fn default() -> Form {
		Form::new(None, "60", false, BTreeSet::new())
	}
}

impl Form {
	pub fn new(target: Option<ItemId>, rate: &str, restrict: bool, inputs: BTreeSet<ItemId>) -> Form {
		Form {
			target_query: TextEdit::new(""),
			rate: TextEdit::new(rate),
			target,
			restrict,
			input_query: TextEdit::new(""),
			inputs,
		}
	}

	/// The rate typed, when it is a positive number.
	fn rate(&self) -> Option<f64> {
		let rate: f64 = self.rate.text.trim().parse().ok()?;
		(rate.is_finite() && rate > 0.0).then_some(rate)
	}

	fn policy(&self) -> InputPolicy {
		if self.restrict {
			InputPolicy::Only(self.inputs.clone())
		} else {
			InputPolicy::AllRaw
		}
	}

	/// The target with a valid rate; `None` while either is missing.
	fn target(&self) -> Option<Target> {
		Some(Target {
			item: self.target.clone()?,
			per_minute: self.rate()?,
		})
	}
}

/// The planner's answer for the form, or why there is none yet.
pub fn result(form: &Form, catalog: &Catalog) -> Result<Plan, String> {
	let target = match (&form.target, form.rate()) {
		(None, _) => return Err("Pick a target item.".to_owned()),
		(Some(_), None) => return Err("The rate must be a positive number.".to_owned()),
		(Some(_), Some(_)) => form.target().ok_or_else(|| "Pick a target item.".to_owned())?,
	};
	calc::plan(catalog, &[target], &Default::default(), &form.policy()).map_err(|error| error.to_string())
}

/// The prompt that asks an agent to plan and build the form's target on `sheet`; `None` without a
/// target and a valid rate.
pub fn prompt(form: &Form, catalog: &Catalog, sheet: SheetId, sheet_name: &str) -> Option<String> {
	let target = form.target()?;
	let name = item_name(catalog, &target.item);
	let inputs = match form.policy() {
		InputPolicy::AllRaw => "the base materials (inputs: \"all_base\")".to_owned(),
		InputPolicy::Only(items) => {
			let ids: Vec<String> = items.iter().map(|item| format!("\"{}\"", item.0)).collect();
			format!("only these items (inputs: [{}])", ids.join(", "))
		}
	};
	Some(format!(
		"Build {rate} {name} per minute on sheet \"{sheet_name}\" (sheet {sheet}) in protogrid. \
		 Draw on {inputs}. \
		 Call plan_production with targets [{{\"item\": \"{item}\", \"per_minute\": {rate}}}] and those inputs, \
		 then place and connect the machines on that sheet with check_ops and apply_ops, \
		 and finish with analyze to confirm it has no warnings.",
		rate = target.per_minute,
		item = target.item.0,
		sheet = sheet.0,
	))
}

/// Items whose name or id contains every word of `query`, grouped by kind; none for an empty query.
fn matching_items<'a>(catalog: &'a Catalog, sprites: &Sprites, query: &str) -> Vec<&'a ItemDef> {
	let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
	if words.is_empty() {
		return Vec::new();
	}
	let mut hits: Vec<&ItemDef> = catalog
		.items
		.values()
		.filter(|def| sprites.has_item_icon(&def.id.0))
		.filter(|def| {
			let haystack = format!("{} {}", def.name, def.id.0).to_lowercase();
			words.iter().all(|word| haystack.contains(word))
		})
		.collect();
	hits.sort_by(|a, b| (kind_rank(a.kind), &a.name, &a.id).cmp(&(kind_rank(b.kind), &b.name, &b.id)));
	hits.truncate(MATCHES);
	hits
}

/// The window: the form, then the plan it gives as a tree, and the button that hands it to an agent.
pub fn view(s: &State) -> El {
	let form = &s.shell.plan;
	let catalog = s.editor.catalog();
	let target = form.target.as_ref();
	let target_row = row()
		.gap(8.0)
		.center_y()
		.children(target.map(|item| ui::icon(&s.sprites, Icon::Item(item))))
		.child(match target {
			Some(item) => ui::label(item_name(catalog, item).to_owned()),
			None => ui::dim("No target item"),
		});
	col()
		.key("plan-tab")
		.gap(8.0)
		.grow(1.0)
		.min_h(0.0)
		.child(ui::heading("Target"))
		.child(target_row)
		.child(ui::framed(
			ui::input(
				&form.target_query,
				"plan-target-search",
				"Search target item",
				"Search target item",
			)
			.on_edit(|s: &mut State| &mut s.shell.plan.target_query),
		))
		.child(matches(
			catalog,
			&s.sprites,
			&form.target_query.text,
			"plan-target",
			|item| {
				move |s: &mut State| {
					s.shell.plan.target = Some(item.clone());
					s.shell.plan.target_query = TextEdit::new("");
				}
			},
		))
		.child(
			row()
				.gap(8.0)
				.center_y()
				.child(ui::heading("Rate"))
				.child(ui::spacer())
				.child(
					ui::framed(
						ui::input(&form.rate, "plan-rate", "Items per minute", "60")
							.on_edit(|s: &mut State| &mut s.shell.plan.rate),
					)
					.w(88.0),
				)
				.child(ui::dim("per minute")),
		)
		.child(inputs(s))
		.child(ui::separator())
		.child(report(s))
		.child(
			ui::button("plan-ask", "Ask agent to build")
				.border(1.0, colors().line)
				.self_start()
				.on_press_tx(|s: &mut State, tx: &mut Tx| copy_prompt(s, tx)),
		)
		.scroll(ScrollSpec::default())
}

/// Copies the agent prompt for the form to the clipboard.
fn copy_prompt(s: &State, tx: &mut Tx) {
	let sheet = s.editor.sheet_id();
	let session = s.editor.session();
	let name = session
		.blueprint()
		.sheet(sheet)
		.map_or("", |sheet| sheet.name.as_str());
	if let Some(prompt) = prompt(&s.shell.plan, s.editor.catalog(), sheet, name) {
		tx.copy(prompt.as_str());
	}
}

/// The allowed-inputs section: all base materials, or the chosen items.
fn inputs(s: &State) -> El {
	let form = &s.shell.plan;
	let catalog = s.editor.catalog();
	let mode = |key: &str, title: &str, restrict: bool| {
		ui::chip(key, title, form.restrict == restrict)
			.on_press(move |s: &mut State| s.shell.plan.restrict = restrict)
	};
	let section = col()
		.key("plan-inputs")
		.gap(6.0)
		.child(ui::heading("Allowed inputs"))
		.child(
			row()
				.gap(4.0)
				.child(mode("plan-inputs-raw", "All raw", false))
				.child(mode("plan-inputs-only", "Only these", true)),
		);
	if !form.restrict {
		return section;
	}
	let chosen = form.inputs.iter().fold(col(), |list, item| {
		let id = item.clone();
		list.child(
			item_row(&format!("plan-input-{}", item.0), catalog, &s.sprites, item)
				.child(ui::dim("×"))
				.on_press(move |s: &mut State| {
					s.shell.plan.inputs.remove(&id);
				}),
		)
	});
	section
		.child(chosen)
		.child(ui::framed(
			ui::input(
				&form.input_query,
				"plan-input-search",
				"Search input item",
				"Add an input item",
			)
			.on_edit(|s: &mut State| &mut s.shell.plan.input_query),
		))
		.child(matches(
			catalog,
			&s.sprites,
			&form.input_query.text,
			"plan-input-add",
			|item| {
				move |s: &mut State| {
					s.shell.plan.inputs.insert(item.clone());
					s.shell.plan.input_query = TextEdit::new("");
				}
			},
		))
}

/// A row with an item's icon and name; the caller gives it its press handler.
fn item_row(key: &str, catalog: &Catalog, sprites: &Sprites, item: &ItemId) -> El {
	row()
		.key(key)
		.h(24.0)
		.px(8.0)
		.gap(8.0)
		.center_y()
		.hover_fill(colors().raised)
		.child(ui::icon(sprites, Icon::Item(item)))
		.child(ui::label(item_name(catalog, item).to_owned()).grow(1.0))
}

/// Rows for the items matching `query`; `pick` makes the press handler of one item.
fn matches<P>(catalog: &Catalog, sprites: &Sprites, query: &str, key: &str, pick: impl Fn(ItemId) -> P) -> El
where
	P: Fn(&mut State) + 'static,
{
	let defs = matching_items(catalog, sprites, query);
	let kinds = item_kinds(defs.iter().map(|def| &def.id), catalog);
	let grouped = kinds.len() > 1;
	let mut list = col().key(format!("{key}-matches"));
	let mut current = None;
	for def in defs {
		if grouped && current != Some(def.kind) {
			list = list.child(ui::dim(kind_name(def.kind)).pl(6.0).py(2.0));
			current = Some(def.kind);
		}
		list = list.child(
			item_row(&format!("{key}-{}", def.id.0), catalog, sprites, &def.id)
				.on_press(pick(def.id.clone())),
		);
	}
	list
}

/// One line of the plan tree.
#[derive(Debug, Clone, PartialEq)]
enum Node<'a> {
	/// A step that makes `item`.
	Machine {
		depth: usize,
		step: &'a PlanStep,
		item: &'a ItemId,
	},
	/// An item whose step is shown elsewhere in the tree.
	Shared { depth: usize, item: &'a ItemId },
	/// An item the plan draws from outside.
	Raw {
		depth: usize,
		item: &'a ItemId,
		per_minute: f64,
	},
}

/// The machines of `plan` as a tree under `target`: each step lists the steps and raw inputs that
/// feed it one level down. A step feeding several others shows once and is marked where it recurs.
fn tree<'a>(plan: &'a Plan, target: &'a ItemId) -> Vec<Node<'a>> {
	let mut nodes = Vec::new();
	let mut shown = BTreeSet::new();
	grow(plan, target, 0, &mut shown, &mut nodes);
	nodes
}

fn grow<'a>(
	plan: &'a Plan,
	item: &'a ItemId,
	depth: usize,
	shown: &mut BTreeSet<usize>,
	nodes: &mut Vec<Node<'a>>,
) {
	let Some(at) = plan.steps.iter().position(|step| step.outputs.contains_key(item)) else {
		let per_minute = plan.raw_inputs.get(item).copied().unwrap_or_default();
		nodes.push(Node::Raw {
			depth,
			item,
			per_minute,
		});
		return;
	};
	if !shown.insert(at) {
		nodes.push(Node::Shared { depth, item });
		return;
	}
	let step = &plan.steps[at];
	nodes.push(Node::Machine { depth, step, item });
	for input in step.inputs.keys() {
		grow(plan, input, depth + 1, shown, nodes);
	}
}

/// The plan for the form: the machine tree with rates per minute, byproducts, and the power and
/// footprint totals.
fn report(s: &State) -> El {
	let catalog = s.editor.catalog();
	let report = col().key("plan-report").gap(4.0);
	let plan = match result(&s.shell.plan, catalog) {
		Ok(plan) => plan,
		Err(message) => return report.child(ui::dim(message)),
	};
	let Some(target) = s.shell.plan.target.as_ref() else {
		return report;
	};
	let totals = plan.totals(catalog);
	let report = tree(&plan, target)
		.into_iter()
		.fold(report.child(ui::heading("Machines")), |list, node| {
			list.child(node_row(catalog, &s.sprites, &node))
		});
	let report = if plan.byproducts.is_empty() {
		report
	} else {
		plan.byproducts.iter().fold(
			report.child(ui::heading("Byproducts").mt(6.0)),
			|list, (item, &rate)| list.child(rate_row(catalog, &s.sprites, item, rate)),
		)
	};
	let report = if plan.hosts.is_empty() {
		report
	} else {
		plan.hosts.iter().fold(
			report.child(ui::heading("Shared machines").mt(6.0)),
			|list, (building, &count)| {
				list.child(
					row()
						.gap(8.0)
						.center_y()
						.child(ui::icon(&s.sprites, Icon::Building(building)))
						.child(ui::label(building_name(catalog, building)))
						.child(ui::spacer())
						.child(ui::number(format!("{count}x"))),
				)
			},
		)
	};
	let report = if plan.environment.is_empty() {
		report
	} else {
		plan.environment.iter().fold(
			report.child(ui::heading("Environment").mt(6.0)),
			|list, (gas, &rate)| {
				let count = plan.environment_providers.get(gas).copied().unwrap_or_default();
				list.child(rate_row(catalog, &s.sprites, gas, rate).child(ui::dim(format!(
					"{count} disperser{}",
					if count == 1 { "" } else { "s" }
				))))
			},
		)
	};
	report.child(
		ui::dim(format!(
			"Power {} · footprint {} tiles",
			totals.power_draw, totals.footprint_tiles
		))
		.mt(6.0),
	)
}

fn node_row(catalog: &Catalog, sprites: &Sprites, node: &Node) -> El {
	const INDENT: f32 = 12.0;
	let row = row().gap(8.0).center_y().min_h(22.0);
	match *node {
		Node::Machine { depth, step, item } => row
			.pl(depth as f32 * INDENT)
			.child(ui::icon(sprites, Icon::Building(&step.building)))
			.child(ui::label(format!(
				"{}x {}",
				step.machines_rounded_up,
				building_name(catalog, &step.building)
			)))
			.child(ui::dim(item_name(catalog, item).to_owned()))
			.child(ui::spacer())
			.child(per_minute(step.outputs.get(item).copied().unwrap_or_default())),
		Node::Shared { depth, item } => row
			.pl(depth as f32 * INDENT)
			.child(ui::icon(sprites, Icon::Item(item)))
			.child(ui::dim(format!("{} (above)", item_name(catalog, item)))),
		Node::Raw {
			depth,
			item,
			per_minute: rate,
		} => row
			.pl(depth as f32 * INDENT)
			.child(ui::icon(sprites, Icon::Item(item)))
			.child(ui::label(item_name(catalog, item).to_owned()))
			.child(ui::dim("raw"))
			.child(ui::spacer())
			.child(per_minute(rate)),
	}
}

fn rate_row(catalog: &Catalog, sprites: &Sprites, item: &ItemId, rate: f64) -> El {
	row()
		.gap(8.0)
		.center_y()
		.child(ui::icon(sprites, Icon::Item(item)))
		.child(ui::label(item_name(catalog, item).to_owned()))
		.child(ui::spacer())
		.child(per_minute(rate))
}

fn per_minute(rate: f64) -> El {
	ui::number(format!("{rate:.1}/min"))
}

#[cfg(test)]
mod tests;
