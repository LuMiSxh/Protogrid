// SPDX-License-Identifier: MPL-2.0
//! The tools an agent calls. Ops cross the boundary through their own serde shape, so a new op
//! needs no change here.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use protogrid_core::calc::{self, CalcError, InputPolicy, Plan, PlanStep, Rates, RecipeChoices, Target};
use protogrid_core::catalog::{BuildingDef, Catalog, ItemDef, ItemId, Layer, RecipeDef};
use protogrid_core::sim;
use protogrid_core::sim::{TickSim, TickState};
use protogrid_core::{
	Blueprint, DiagnosticTarget, Error, ErrorInfo, JournalEntry, Op, Origin, PortRef, Rect, Session, SheetId,
	Tile, analysis,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::shared::{Change, SharedSession, Step};

/// A tool failure the agent can act on: a stable code, a message, an optional next action, the
/// blueprint targets, and small machine-readable details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError {
	pub kind: String,
	pub message: String,
	pub hint: Option<String>,
	pub targets: Vec<DiagnosticTarget>,
	pub details: BTreeMap<String, String>,
}

impl ToolError {
	fn new(kind: &str, message: impl Into<String>) -> Self {
		Self {
			kind: kind.to_owned(),
			message: message.into(),
			hint: None,
			targets: Vec::new(),
			details: BTreeMap::new(),
		}
	}

	fn from_info(info: ErrorInfo) -> Self {
		Self {
			kind: info.code.to_owned(),
			message: info.message,
			hint: info.hint.map(str::to_owned),
			targets: info.targets,
			details: info
				.details
				.into_iter()
				.map(|(key, value)| (key.to_owned(), value))
				.collect(),
		}
	}

	pub fn to_json(&self) -> Value {
		json!({ "error": self.to_issue() })
	}

	fn to_issue(&self) -> Value {
		let mut issue = serde_json::Map::new();
		issue.insert("kind".to_owned(), json!(self.kind));
		issue.insert("message".to_owned(), json!(self.message));
		if let Some(hint) = &self.hint {
			issue.insert("hint".to_owned(), json!(hint));
		}
		if !self.targets.is_empty() {
			issue.insert("targets".to_owned(), json!(&self.targets));
		}
		if !self.details.is_empty() {
			issue.insert("details".to_owned(), json!(&self.details));
		}
		Value::Object(issue)
	}
}

impl From<Error> for ToolError {
	fn from(err: Error) -> Self {
		Self::from_info(err.info())
	}
}

impl From<CalcError> for ToolError {
	fn from(err: CalcError) -> Self {
		let (kind, message, hint) = match err {
			CalcError::UnknownItem(item) => (
				"UnknownItem",
				format!("`{}` is not in the catalog", item.0),
				"Search the catalog for the current item.",
			),
			CalcError::InvalidRate(item) => (
				"InvalidRate",
				format!(
					"the target rate of `{}` must be a positive, finite number",
					item.0
				),
				"Use a positive finite rate.",
			),
			CalcError::InvalidChoice { item, recipe } => (
				"InvalidChoice",
				format!("recipe `{}` does not make `{}`", recipe.0, item.0),
				"Choose a recipe that makes the target item.",
			),
			CalcError::Unsupplied(items) => (
				"Unsupplied",
				format!(
					"the inputs lack {}",
					joined(items.iter().map(|item| item.0.as_str()))
				),
				"Add the missing input or a recipe that makes it.",
			),
			CalcError::Cycle(recipes) => (
				"Cycle",
				format!(
					"recipes {} feed each other without making a surplus",
					joined(recipes.iter().map(|recipe| recipe.0.as_str()))
				),
				"Break the loop with a seed or a raw input.",
			),
			CalcError::NoEnvironmentProvider { gas } => (
				"NoEnvironmentProvider",
				format!("no building can disperse an environment of `{}`", gas.0),
				"Add a Gas Dispersing Unit.",
			),
		};
		ToolError {
			kind: kind.to_owned(),
			message,
			hint: Some(hint.to_owned()),
			targets: Vec::new(),
			details: BTreeMap::new(),
		}
	}
}

/// How a tool is advertised to the client.
#[derive(Debug, Clone)]
pub struct ToolSpec {
	pub name: &'static str,
	pub description: &'static str,
	pub input_schema: Value,
	pub read_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpsArgs {
	ops: Vec<Op>,
}

impl OpsArgs {
	/// The ops as one batch; an empty batch would only add a no-op undo step.
	fn into_batch(self) -> Result<Op, ToolError> {
		if self.ops.is_empty() {
			return Err(ToolError::new("InvalidArguments", "ops must not be empty"));
		}
		Ok(Op::Batch { ops: self.ops })
	}
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SinceArgs {
	#[serde(default)]
	since: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryArgs {
	query: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SheetArgs {
	sheet: SheetId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FocusArgs {
	sheet: SheetId,
	#[serde(default)]
	area: Option<AreaArgs>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AreaArgs {
	x: i32,
	y: i32,
	w: i32,
	h: i32,
}

impl From<AreaArgs> for Rect {
	fn from(area: AreaArgs) -> Self {
		Self {
			min: Tile::new(area.x, area.y),
			w: area.w,
			h: area.h,
		}
	}
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteArgs {
	sheet: SheetId,
	from: PortRef,
	to: PortRef,
	layer: Option<Layer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanArgs {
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

/// The tool surface over a [`SharedSession`].
#[derive(Clone)]
pub struct AgentTools {
	shared: SharedSession,
	/// The tick simulation the `tick_*` tools play, with the blueprint it was built from.
	ticks: Arc<Mutex<Option<TickRun>>>,
}

struct TickRun {
	blueprint: Blueprint,
	sim: TickSim,
}

/// Most ticks one `tick_run` call plays: ten minutes of game time at 50 ticks a second.
const MAX_RUN_TICKS: u64 = 30_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TicksArgs {
	ticks: u64,
}

impl AgentTools {
	pub fn new(shared: SharedSession) -> Self {
		Self {
			shared,
			ticks: Arc::default(),
		}
	}

	pub fn specs() -> Vec<ToolSpec> {
		let ops = json!({
			"type": "object",
			"properties": { "ops": { "type": "array", "items": { "type": "object" } } },
			"required": ["ops"],
		});
		let none = json!({ "type": "object", "properties": {} });
		let port = json!({
			"type": "object",
			"properties": {
				"facility": { "type": "integer", "minimum": 0 },
				"port": { "type": "integer", "minimum": 0 },
			},
			"required": ["facility", "port"],
		});
		vec![
			ToolSpec {
				name: "get_blueprint",
				description: "The whole blueprint as a document: sheets, facilities, conduits, comments. Use overview for the layout and wiring at a glance.",
				input_schema: none.clone(),
				read_only: true,
			},
			ToolSpec {
				name: "overview",
				description: "A compact picture of one sheet. `size` is the buildable rectangle, `aic` the AIC area left inside `margin`, and `focus` the temporary agent region or null. `ascii` is an ASCII map of every facility footprint (one glyph a tile, the same glyph across a footprint), belts as flow arrows (`> < ^ v`), pipes as `- | +`, `*` where a belt and pipe share a tile, `#` comments and `.` empty tiles, with x/y rulers and a generated legend naming each glyph. `legend` gives each facility's id, building, name, footprint, rotation, recipe, settings, source rate and primed start, and every port with its tile, side, flow, layer and `link` (a conduit or a directly touching port, or null). `connections` lists every conduit with its ends, every direct port-to-port touch, and every underground pair; `comments` lists notes. Exact paths and share data stay in get_blueprint.",
				input_schema: json!({
					"type": "object",
					"properties": { "sheet": { "type": "integer", "minimum": 0 } },
					"required": ["sheet"],
				}),
				read_only: true,
			},
			ToolSpec {
				name: "set_focus",
				description: "Marks a temporary region of one sheet for this session, or clears it with area: null. It is not saved, shared or undoable and changes no revision; overview reports it as `focus`. The area must be non-empty and inside the sheet.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"sheet": { "type": "integer", "minimum": 0 },
						"area": {
							"anyOf": [
								{
									"type": "object",
									"properties": {
										"x": { "type": "integer" },
										"y": { "type": "integer" },
										"w": { "type": "integer" },
										"h": { "type": "integer" },
									},
									"required": ["x", "y", "w", "h"],
								},
								{ "type": "null" },
							],
						},
					},
					"required": ["sheet"],
				}),
				read_only: false,
			},
			ToolSpec {
				name: "list_catalog",
				description: "Every facility in the catalog with size, ports and power draw; one with several variants lists them under \"variants\".",
				input_schema: none.clone(),
				read_only: true,
			},
			ToolSpec {
				name: "search_catalog",
				description: "Catalog entries whose id or name contains the query, ignoring case. `buildings` lists facilities (and their variants), `items` lists every carried good and placing item, and `recipes` lists recipes whose id, building, input, output, byproduct or required gas matches. Use it to turn an item or building name into the id an op needs.",
				input_schema: json!({
					"type": "object",
					"properties": { "query": { "type": "string" } },
					"required": ["query"],
				}),
				read_only: true,
			},
			ToolSpec {
				name: "plan_production",
				description: "Plans the recipes that make each target at its rate, drawing on the base materials (inputs: all_base, the default) or on exactly the items in inputs. Per step: recipe, building, runs and machines per minute (exact and rounded up), items in and out per minute. Then raw inputs, byproducts, seeded loop items (each needs one unit to start), and the power draw and footprint tiles of the machines. Places nothing; recipes picks the recipe for an item that several recipes make.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"targets": {
							"type": "array",
							"minItems": 1,
							"items": {
								"type": "object",
								"properties": {
									"item": { "type": "string" },
									"per_minute": { "type": "number", "exclusiveMinimum": 0 },
								},
								"required": ["item", "per_minute"],
							},
						},
						"inputs": {
							"anyOf": [
								{ "type": "string", "enum": ["all_base"] },
								{ "type": "array", "items": { "type": "string" } },
							],
						},
						"recipes": { "type": "object", "additionalProperties": { "type": "string" } },
					},
					"required": ["targets"],
				}),
				read_only: true,
			},
			ToolSpec {
				name: "apply_ops",
				description: "Applies ops as one atomic, undoable step; nothing changes if any is rejected. \
					Each op is an object tagged by \"op\", e.g. {\"op\":\"place\",\"sheet\":1,\"building\":\"furnance_1\",\"at\":{\"x\":0,\"y\":0}}. \
					Other tags: {\"op\":\"rename_sheet\",\"sheet\":1,\"name\":\"north\"}, {\"op\":\"remove_sheet\",\"sheet\":1}, \
					{\"op\":\"set_recipe\",\"facility\":2,\"recipe\":\"pool_copper_enr_2\"} (null clears it), {\"op\":\"update_comment\",\"comment\":3,\"text\":\"new\"}, {\"op\":\"move_comment\",\"comment\":3,\"at\":{\"x\":4,\"y\":5}}. \
					A bridge, splitter, converger or control port goes onto an existing belt or pipe of its layer with {\"op\":\"insert\",\"conduit\":4,\"building\":\"log_conditioner\",\"at\":{\"x\":5,\"y\":5}}: the tile is cut out, both halves join the unit's ports, and it turns to follow the flow. \
					{\"op\":\"join\",\"first\":4,\"second\":5} merges two belts or pipes of one layer into one that keeps the id of the first: the first's free end must lie on the tile before the second's free start. \
					A source (Depot Unloader, a mining rig, a pump, the Spawner protogrid_spawner) delivers one item: set it with configure, {\"op\":\"configure\",\"facility\":2,\"settings\":{\"item\":\"item_iron_powder\"}} (a mining rig or pump takes only what search_catalog lists as its \"extraction\" items); it is saved with the blueprint and travels in Protogrid share codes. \
					Its rate for the simulation: {\"op\":\"set_source_rate\",\"facility\":2,\"rate\":30} (items per minute; null clears it); a mining rig or gas pump has the rate of its game data and takes none. \
					External supply: {\"op\":\"set_supply\",\"item\":\"item_iron_ore\",\"rate\":0} (items per minute; 0 turns an item off, null removes the override; extracted solids default to 1000). \
					Depot access per sheet: {\"op\":\"set_sheet_depot\",\"sheet\":1,\"enabled\":false}; a Protocol Stash takes {\"op\":\"set_storage_mode\",\"facility\":2,\"mode\":\"local\"} (\"remote\" flushes to the depot). \
					A Depot Store or Unloader output port takes its own item with {\"op\":\"set_port_item\",\"facility\":2,\"port\":14,\"item\":\"item_iron_powder\"} (null clears it). \
					The Spawner is Protogrid's own simulation building, not a game one: it delivers any item, belt or pipe, at any rate up to the lane (belt 30, pipe 120), and travels in Protogrid share codes. \
					Underground links: {\"op\":\"pair_underground\",\"inlet\":2,\"outlet\":3} and {\"op\":\"unpair\",\"facility\":3}. \
					Place takes an optional \"recipe\" that must run in its facility. \
					A facility with variants (the refining unit with and without pipe ports, see \"variants\" in search_catalog) takes any variant id; \
					set_recipe turns it into the variant the recipe needs, and {\"op\":\"set_variant\",\"facility\":2,\"building\":\"furnance_1\"} picks one by hand. \
					Control ports (log_conditioner on belts, log_pipe_conditioner on pipes) take \
					{\"op\":\"configure\",\"facility\":2,\"settings\":{\"item\":\"item_iron_powder\",\"limit\":12}}: the one item they let through and a flow limit per minute (belt 6 to 30, pipe 6 to 60, in sixes); omit a field or settings to clear it. Returns the ids it created.",
				input_schema: ops.clone(),
				read_only: false,
			},
			ToolSpec {
				name: "check_ops",
				description: "Dry run of apply_ops: reports whether the ops would be accepted, changing nothing.",
				input_schema: ops,
				read_only: true,
			},
			ToolSpec {
				name: "validate",
				description: "The blueprint's validation issues; an empty list when it is valid.",
				input_schema: none.clone(),
				read_only: true,
			},
			ToolSpec {
				name: "analyze",
				description: "Reviews one sheet: warnings (unpowered facilities, facilities without a recipe, unconnected ports, a conduit into a recipe that takes none of what it carries, a conduit end that starts or ends in nothing, with its tile), net items per minute, and layout metrics: bounding box, occupied and empty tiles inside it, belt and pipe tiles, bridges. Warnings are advice; nothing changes.",
				input_schema: json!({
					"type": "object",
					"properties": { "sheet": { "type": "integer", "minimum": 0 } },
					"required": ["sheet"],
				}),
				read_only: true,
			},
			ToolSpec {
				name: "route",
				description: "The belt or pipe path that connecting two ports would take, without committing it. Ports are {facility, port}; an optional layer must match the ports' layer. `bridges` lists the tiles where a bridge would go over a same-layer conduit the path crosses; connecting places them.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"sheet": { "type": "integer", "minimum": 0 },
						"from": port.clone(),
						"to": port,
						"layer": { "type": "string", "enum": ["Belt", "Pipe"] },
					},
					"required": ["sheet", "from", "to"],
				}),
				read_only: true,
			},
			ToolSpec {
				name: "undo",
				description: "Undoes the latest committed step, whoever made it.",
				input_schema: none.clone(),
				read_only: false,
			},
			ToolSpec {
				name: "redo",
				description: "Redoes the last undone step.",
				input_schema: none.clone(),
				read_only: false,
			},
			ToolSpec {
				name: "tick_reset",
				description: "Starts the tick simulation over at tick 0 on the current blueprint: the sources, rates and wiring as they are, with discrete items on every belt and pipe, machine buffers and crafts (50 ticks a second of game time). Returns the state, see tick_state. Changes nothing in the blueprint; an edit made while the simulation runs is applied in place instead of needing this.",
				input_schema: none.clone(),
				read_only: true,
			},
			ToolSpec {
				name: "tick_run",
				description: "Plays `ticks` ticks (1 to 30000; 50 make one second) of the tick simulation and returns the state, see tick_state. Needs tick_reset first; after that, edits to the blueprint apply to the running simulation from the next tick and keep its tick count. Measure a rate by differencing the counters of two states, or run a long while and divide.",
				input_schema: json!({
					"type": "object",
					"properties": { "ticks": { "type": "integer", "minimum": 1, "maximum": MAX_RUN_TICKS } },
					"required": ["ticks"],
				}),
				read_only: true,
			},
			ToolSpec {
				name: "tick_state",
				description: "The tick simulation now: `tick` and `seconds` played; per facility its status (`running`, `starved` with the missing items, `clogged`, `overfed`, `unpowered`, `unconnected` or `idle`), the craft `progress` 0 to 1, its `inputs` and `outputs` buffers, a Protocol Stash's `storage` contents, the cumulative `produced`, `consumed` (items made and taken, by item) and `passed` counters, and the `stored` and `released` moves of a storage or depot facility (into and out of storage, not production or consumption); per conduit the number of `items` on it and the items put on so far (`entered`); every array area that has converted with the tick it last did (`pulses`, its top-left tile and `at`); and the shared `depot` with fractional `stock` and the cumulative `supplied`, `deposited` and `withdrawn` flows by item. Empty and zero entries are left out.",
				input_schema: none.clone(),
				read_only: true,
			},
			ToolSpec {
				name: "get_journal",
				description: "What happened since revision `since` (default 0): applied, undone and redone steps in order, and the current `revision`. \
					Every apply, undo and redo advances the revision. If `since` is no longer covered the answer has `reset: true` and the whole undo journal instead.",
				input_schema: json!({
					"type": "object",
					"properties": { "since": { "type": "integer", "minimum": 0, "description": "A revision from an earlier response." } },
				}),
				read_only: true,
			},
		]
	}

	pub fn call(&self, name: &str, args: Value) -> Result<Value, ToolError> {
		match name {
			"get_blueprint" => self.get_blueprint(),
			"overview" => self.overview(parse(args)?),
			"set_focus" => self.set_focus(parse(args)?),
			"list_catalog" => Ok(catalog_json(&self.shared.lock(), |_| true)),
			"search_catalog" => {
				let QueryArgs { query } = parse(args)?;
				Ok(search_json(&self.shared.lock(), &query.to_lowercase()))
			}
			"plan_production" => self.plan_production(parse(args)?),
			"apply_ops" => self.apply_ops(parse(args)?),
			"check_ops" => self.check_ops(parse(args)?),
			"validate" => Ok(self.validate()),
			"analyze" => self.analyze(parse(args)?),
			"route" => self.route(parse(args)?),
			"undo" => self.step_history(Session::undo, Step::Undone, Change::Undone),
			"redo" => self.step_history(Session::redo, Step::Redone, Change::Redone),
			"tick_reset" => self.tick_reset(),
			"tick_run" => self.tick_run(parse::<TicksArgs>(args)?.ticks),
			"tick_state" => self.tick_state(),
			"get_journal" => Ok(self.get_journal(parse::<SinceArgs>(args)?.since)),
			other => Err(ToolError::new("UnknownTool", format!("unknown tool `{other}`"))),
		}
	}

	fn get_blueprint(&self) -> Result<Value, ToolError> {
		let document = self.shared.lock().document();
		serde_json::to_value(document).map_err(|err| Error::from(err).into())
	}

	fn overview(&self, args: SheetArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		let sheet = blueprint
			.sheet(args.sheet)
			.ok_or(Error::UnknownSheet(args.sheet))?;
		let focus = session
			.focus()
			.filter(|&(sheet, _)| sheet == args.sheet)
			.map(|(_, area)| area);
		Ok(crate::overview::json(
			args.sheet,
			sheet,
			blueprint.scenario(),
			session.catalog(),
			focus,
		))
	}

	fn set_focus(&self, args: FocusArgs) -> Result<Value, ToolError> {
		let mut session = self.shared.lock();
		match args.area {
			Some(area) => session.set_focus(args.sheet, area.into())?,
			None => session.clear_focus(),
		}
		let focus = session
			.focus()
			.filter(|&(sheet, _)| sheet == args.sheet)
			.map(|(_, area)| area);
		Ok(json!({ "focus": focus.map_or(Value::Null, crate::overview::rect_json) }))
	}

	fn tick_reset(&self) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		let sim = TickSim::new(blueprint, session.catalog(), blueprint.scenario());
		let state = sim.state();
		*self.ticks.lock().unwrap_or_else(PoisonError::into_inner) = Some(TickRun {
			blueprint: blueprint.clone(),
			sim,
		});
		Ok(tick_json(&state))
	}

	fn tick_run(&self, ticks: u64) -> Result<Value, ToolError> {
		if !(1..=MAX_RUN_TICKS).contains(&ticks) {
			return Err(ToolError::new(
				"InvalidArguments",
				format!("ticks must be 1 to {MAX_RUN_TICKS}"),
			));
		}
		self.with_ticks(|sim| {
			sim.run(ticks);
			sim.state()
		})
	}

	fn tick_state(&self) -> Result<Value, ToolError> {
		self.with_ticks(|sim| sim.state())
	}

	/// Runs `play` on the tick simulation, applying a blueprint that changed since the last call first.
	///
	/// The session lock is always taken before the tick lock, in [`Self::tick_reset`] too, so the
	/// two paths share one order and cannot deadlock. The session guard is dropped before `play`,
	/// which runs while still holding the tick lock.
	fn with_ticks(&self, play: impl FnOnce(&mut TickSim) -> TickState) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let mut held = self.ticks.lock().unwrap_or_else(PoisonError::into_inner);
		let run = held
			.as_mut()
			.ok_or_else(|| ToolError::new("NoTickSimulation", "call tick_reset first"))?;
		let blueprint = session.blueprint();
		if &run.blueprint != blueprint {
			run.sim.update(blueprint, session.catalog(), blueprint.scenario());
			run.blueprint = blueprint.clone();
		}
		drop(session);
		Ok(tick_json(&play(&mut run.sim)))
	}

	fn analyze(&self, args: SheetArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let sheet = session
			.blueprint()
			.sheet(args.sheet)
			.ok_or(Error::UnknownSheet(args.sheet))?;
		serde_json::to_value(analysis::analyze(sheet, session.catalog()))
			.map_err(|err| Error::from(err).into())
	}

	fn route(&self, args: RouteArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		if blueprint.sheet(args.sheet).is_none() {
			return Err(Error::UnknownSheet(args.sheet).into());
		}
		let on_sheet = |port: PortRef| {
			blueprint
				.facility(port.facility)
				.is_some_and(|(sheet, _)| sheet == args.sheet)
		};
		if !(on_sheet(args.from) && on_sheet(args.to)) {
			return Err(ToolError::new(
				"InvalidArguments",
				format!("both ports must be on sheet {}", args.sheet.0),
			));
		}
		let connection = blueprint.connection(session.catalog(), args.from, args.to)?;
		if let Some(layer) = args.layer.filter(|&layer| layer != connection.layer) {
			return Err(ToolError::new(
				"InvalidArguments",
				format!("the ports run on {:?}, not {layer:?}", connection.layer),
			));
		}
		let bridges: Vec<Tile> = connection
			.bridges
			.iter()
			.filter_map(|op| match op {
				Op::Place { at, .. } => Some(*at),
				_ => None,
			})
			.collect();
		Ok(json!({
			"layer": connection.layer,
			"from": connection.from,
			"to": connection.to,
			"path": connection.path,
			"bridges": bridges,
		}))
	}

	fn plan_production(&self, args: PlanArgs) -> Result<Value, ToolError> {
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

	fn apply_ops(&self, args: OpsArgs) -> Result<Value, ToolError> {
		let batch = args.into_batch()?;
		let mut session = self.shared.lock();
		let outcome = session.call(Origin::Agent, batch)?;
		let entry = latest_entry(&session);
		let created = serde_json::to_value(&outcome).map_err(Error::from)?;
		let revision = self
			.shared
			.record(Step::Applied { entry }, Change::Applied(outcome));
		Ok(json!({ "created": created, "revision": revision }))
	}

	fn check_ops(&self, args: OpsArgs) -> Result<Value, ToolError> {
		self.shared.lock().check(&args.into_batch()?)?;
		Ok(json!({ "ok": true }))
	}

	fn validate(&self) -> Value {
		let session = self.shared.lock();
		let issues: Vec<Value> = match session.blueprint().validate(session.catalog()) {
			Ok(()) => Vec::new(),
			Err(err) => vec![ToolError::from(err).to_issue()],
		};
		json!({ "issues": issues })
	}

	fn step_history(
		&self,
		step: fn(&mut Session) -> Result<(), Error>,
		recorded: Step,
		change: Change,
	) -> Result<Value, ToolError> {
		let mut session = self.shared.lock();
		step(&mut session)?;
		let revision = self.shared.record(recorded, change);
		Ok(json!({ "revision": revision }))
	}

	fn get_journal(&self, since: u64) -> Value {
		let session = self.shared.lock();
		match self.shared.steps_since(since) {
			(revision, Some(steps)) => {
				let events: Vec<Value> = steps
					.into_iter()
					.map(|(rev, step)| step_json(&session, rev, step))
					.collect();
				json!({ "revision": revision, "reset": false, "events": events })
			}
			(revision, None) => {
				let entries: Vec<Value> = session.journal().map(entry_json).collect();
				json!({ "revision": revision, "reset": true, "entries": entries })
			}
		}
	}
}

/// The tick state without what is empty or zero, which is most of it on a large blueprint.
fn tick_json(state: &TickState) -> Value {
	let facilities: serde_json::Map<String, Value> = state
		.facilities
		.iter()
		.map(|(id, facility)| {
			let mut entry = json!({ "status": facility.status });
			let fields = [
				("inputs", json!(facility.inputs)),
				("outputs", json!(facility.outputs)),
				("produced", json!(facility.produced)),
				("consumed", json!(facility.consumed)),
				("stored", json!(facility.stored)),
				("released", json!(facility.released)),
				("storage", json!(facility.storage)),
			];
			for (name, counts) in fields {
				if counts.as_object().is_some_and(|counts| !counts.is_empty()) {
					entry[name] = counts;
				}
			}
			if facility.progress > 0.0 {
				entry["progress"] = json!(facility.progress);
			}
			if facility.passed > 0 {
				entry["passed"] = json!(facility.passed);
			}
			(id.0.to_string(), entry)
		})
		.collect();
	let conduits: serde_json::Map<String, Value> = state
		.conduits
		.iter()
		.map(|(id, conduit)| {
			let mut entry = json!({ "items": conduit.items.len() });
			if !conduit.entered.is_empty() {
				entry["entered"] = json!(conduit.entered);
			}
			(id.0.to_string(), entry)
		})
		.collect();
	json!({
		"tick": state.tick,
		"seconds": state.tick as f64 / f64::from(sim::TICKS_PER_SECOND),
		"facilities": facilities,
		"conduits": conduits,
		"depot": state.depot,
	})
}

fn parse<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, ToolError> {
	serde_json::from_value(args).map_err(|err| ToolError::new("InvalidArguments", err.to_string()))
}

/// The id of the newest journal entry, which a successful `Session::call` just pushed.
fn latest_entry(session: &Session) -> u64 {
	session.journal().last().map_or(0, |entry| entry.id)
}

fn entry_json(entry: &JournalEntry) -> Value {
	json!({ "id": entry.id, "origin": entry.origin, "op": entry.op })
}

/// An applied step carries its journal entry while that entry is still undoable.
fn step_json(session: &Session, revision: u64, step: Step) -> Value {
	match step {
		Step::Applied { entry } => {
			let found = session
				.journal()
				.find(|candidate| candidate.id == entry)
				.map(entry_json);
			json!({ "revision": revision, "kind": "applied", "entry": found })
		}
		Step::Undone => json!({ "revision": revision, "kind": "undone" }),
		Step::Redone => json!({ "revision": revision, "kind": "redone" }),
	}
}

/// One entry per facility, the way the palette lists it. A facility with several variants (the
/// refining unit with and without pipe ports) lists them all under `variants`, smallest first, and
/// matches when any variant does.
fn catalog_json(session: &Session, keep: impl Fn((&str, &str)) -> bool) -> Value {
	let catalog = session.catalog();
	let buildings: Vec<Value> = catalog
		.facilities()
		.filter_map(|def| {
			let variants = catalog.variants(&def.id);
			variants
				.iter()
				.any(|variant| keep((&variant.id.0, &variant.name)))
				.then(|| facility_json(def, &variants))
		})
		.collect();
	json!({ "version": catalog.version, "buildings": buildings })
}

/// Facilities, items and recipes whose id or name contains the already-lowercased `query`.
fn search_json(session: &Session, query: &str) -> Value {
	let catalog = session.catalog();
	let mut found = catalog_json(session, |(id, name)| contains(query, id, name));
	let items: Vec<&ItemDef> = catalog
		.items
		.values()
		.filter(|item| contains(query, &item.id.0, &item.name))
		.collect();
	let recipes: Vec<&RecipeDef> = catalog
		.recipes
		.values()
		.filter(|recipe| recipe_matches(catalog, recipe, query))
		.collect();
	found["items"] = json!(items);
	found["recipes"] = json!(recipes);
	found
}

fn recipe_matches(catalog: &Catalog, recipe: &RecipeDef, query: &str) -> bool {
	if contains(query, &recipe.id.0, &recipe.building.0) {
		return true;
	}
	let item_matches = |item: &ItemId| {
		catalog
			.item(item)
			.is_some_and(|def| contains(query, &def.id.0, &def.name))
	};
	recipe
		.inputs
		.iter()
		.chain(&recipe.outputs)
		.any(|stack| item_matches(&stack.item))
		|| recipe
			.byproduct
			.as_ref()
			.is_some_and(|extra| item_matches(&extra.item))
		|| recipe.required_environment.as_ref().is_some_and(item_matches)
}

fn contains(query: &str, id: &str, name: &str) -> bool {
	id.to_lowercase().contains(query) || name.to_lowercase().contains(query)
}

fn facility_json(def: &BuildingDef, variants: &[&BuildingDef]) -> Value {
	let mut entry = json!(def);
	if variants.len() > 1 {
		entry["variants"] = json!(variants);
	}
	entry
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

fn joined<'a>(ids: impl Iterator<Item = &'a str>) -> String {
	ids.collect::<Vec<_>>().join(", ")
}
