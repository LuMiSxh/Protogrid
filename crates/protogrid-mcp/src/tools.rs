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
	Blueprint, DiagnosticTarget, Error, ErrorInfo, FacilityId, JournalEntry, Op, Origin, Outcome, PortRef,
	Rect, Session, SheetId, Tile, analysis,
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
	ops: Vec<Value>,
}

impl OpsArgs {
	/// The ops as one batch; an empty batch would only add a no-op undo step.
	fn into_refs(self) -> Result<RefBatch, ToolError> {
		if self.ops.is_empty() {
			return Err(ToolError::new("InvalidArguments", "ops must not be empty"));
		}
		Ok(RefBatch::new(self.ops))
	}
}

/// An op batch whose ops may name what an earlier op creates. A `ref` field is removed before the op
/// reaches core; later ops use that name wherever an id is expected.
struct RefBatch {
	pending: std::vec::IntoIter<Value>,
	refs: BTreeMap<String, u32>,
	last: Option<DeclaredRef>,
	index: usize,
}

struct DeclaredRef {
	name: String,
	kind: RefKind,
}

#[derive(Clone, Copy)]
enum RefKind {
	Facility,
	Conduit,
	Comment,
	Sheet,
}

impl RefKind {
	fn created_by(op: &Op) -> Option<Self> {
		match op {
			Op::Place { .. } | Op::Insert { .. } => Some(Self::Facility),
			Op::Draw { .. } | Op::Connect { .. } | Op::AutoConnect { .. } => Some(Self::Conduit),
			Op::AddComment { .. } => Some(Self::Comment),
			Op::AddSheet { .. } => Some(Self::Sheet),
			_ => None,
		}
	}

	fn label(self) -> &'static str {
		match self {
			Self::Facility => "facility",
			Self::Conduit => "conduit",
			Self::Comment => "comment",
			Self::Sheet => "sheet",
		}
	}
}

impl RefBatch {
	fn new(ops: Vec<Value>) -> Self {
		Self {
			pending: ops.into_iter(),
			refs: BTreeMap::new(),
			last: None,
			index: 0,
		}
	}

	fn next(&mut self, created: &Outcome) -> Result<Option<Op>, ToolError> {
		if let Some(DeclaredRef { name, kind }) = self.last.take() {
			let id = match kind {
				RefKind::Facility => created.facilities.first().map(|id| id.0),
				RefKind::Conduit => created.conduits.first().map(|id| id.0),
				RefKind::Comment => created.comments.first().map(|id| id.0),
				RefKind::Sheet => created.sheets.first().map(|id| id.0),
			};
			let id = id.ok_or_else(|| {
				invalid_at(
					self.index.saturating_sub(1),
					format!("the op that declared ref `{name}` created no {}", kind.label()),
				)
			})?;
			self.refs.insert(name, id);
		}
		let Some(value) = self.pending.next() else {
			return Ok(None);
		};
		let index = self.index;
		self.index += 1;
		let mut value = value;
		let declared = value
			.as_object_mut()
			.ok_or_else(|| invalid_at(index, "each op must be an object"))?
			.remove("ref");
		let declared = match declared {
			None | Some(Value::Null) => None,
			Some(Value::String(name)) if !name.is_empty() => Some(name),
			Some(_) => return Err(invalid_at(index, "`ref` must be a non-empty string")),
		};
		resolve_refs(&mut value, &self.refs, index)?;
		let op: Op = serde_json::from_value(value).map_err(|err| invalid_at(index, err.to_string()))?;
		if let Some(name) = declared {
			let kind = RefKind::created_by(&op).ok_or_else(|| {
				invalid_at(
					index,
					format!("this op creates nothing a ref can name, so `{name}` has no target"),
				)
			})?;
			if self.refs.contains_key(&name) {
				return Err(invalid_at(index, format!("ref `{name}` is already defined")));
			}
			self.last = Some(DeclaredRef { name, kind });
		}
		Ok(Some(op))
	}
}

fn invalid_at(index: usize, message: impl Into<String>) -> ToolError {
	let mut error = ToolError::new("InvalidArguments", message);
	error.details.insert("op_index".to_owned(), index.to_string());
	error
}

/// Replaces every id field that names a batch ref with the id that ref received. Other strings
/// (building, recipe, item and mode names) are left alone.
fn resolve_refs(value: &mut Value, refs: &BTreeMap<String, u32>, index: usize) -> Result<(), ToolError> {
	let Some(object) = value.as_object_mut() else {
		return Ok(());
	};
	for key in [
		"sheet", "facility", "inlet", "outlet", "conduit", "comment", "first", "second",
	] {
		if let Some(field) = object.get_mut(key) {
			resolve_id(field, refs, index)?;
		}
	}
	for key in ["facilities", "conduits"] {
		if let Some(Value::Array(items)) = object.get_mut(key) {
			for item in items {
				resolve_id(item, refs, index)?;
			}
		}
	}
	for key in ["from", "to"] {
		if let Some(field) = object.get_mut(key) {
			resolve_refs(field, refs, index)?;
		}
	}
	Ok(())
}

fn resolve_id(value: &mut Value, refs: &BTreeMap<String, u32>, index: usize) -> Result<(), ToolError> {
	match value {
		Value::Number(_) => Ok(()),
		Value::String(name) => {
			let id = refs.get(name).ok_or_else(|| {
				invalid_at(
					index,
					format!("unknown ref `{name}`; declare it with `ref` on the op that creates it"),
				)
			})?;
			*value = json!(id);
			Ok(())
		}
		_ => Err(invalid_at(index, "an id must be a number or a batch ref")),
	}
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlueprintArgs {
	#[serde(default)]
	sheet: Option<SheetId>,
	#[serde(default)]
	area: Option<AreaArgs>,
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
struct FacilityArgs {
	facility: FacilityId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OverviewArgs {
	sheet: SheetId,
	#[serde(default)]
	area: Option<AreaArgs>,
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

/// `area` limited to a `w` by `h` sheet, or an error when it is empty or misses the sheet.
fn sheet_area(area: AreaArgs, w: i32, h: i32) -> Result<Rect, ToolError> {
	let area: Rect = area.into();
	if area.w <= 0 || area.h <= 0 {
		return Err(ToolError::new(
			"InvalidArguments",
			"area must have a positive width and height",
		));
	}
	area.intersection(Rect {
		min: Tile::new(0, 0),
		w,
		h,
	})
	.ok_or_else(|| ToolError::new("InvalidArguments", "area does not intersect the sheet"))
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

/// Most ticks one `tick_run` call plays: one hour of game time at 50 ticks a second.
const MAX_RUN_TICKS: u64 = 180_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TickRunArgs {
	#[serde(default)]
	ticks: Option<u64>,
	#[serde(default)]
	seconds: Option<f64>,
	/// Limits the facility map to these ids.
	#[serde(default)]
	facilities: Option<Vec<FacilityId>>,
	/// Drops the conduit list and a facility's buffers, keeping its status and counters.
	#[serde(default)]
	summary_only: bool,
}

impl TickRunArgs {
	/// The ticks to play: `ticks`, or `seconds` converted at [`sim::TICKS_PER_SECOND`].
	fn ticks(&self) -> Result<u64, ToolError> {
		let ticks = match (self.ticks, self.seconds) {
			(Some(_), Some(_)) => {
				return Err(ToolError::new(
					"InvalidArguments",
					"give ticks or seconds, not both",
				));
			}
			(Some(ticks), None) => ticks,
			(None, Some(seconds)) => (seconds * f64::from(sim::TICKS_PER_SECOND)).round() as u64,
			(None, None) => {
				return Err(ToolError::new("InvalidArguments", "give ticks or seconds"));
			}
		};
		if !(1..=MAX_RUN_TICKS).contains(&ticks) {
			return Err(ToolError::new(
				"InvalidArguments",
				format!("ticks must be 1 to {MAX_RUN_TICKS}"),
			));
		}
		Ok(ticks)
	}

	fn facility_filter(&self) -> Option<BTreeSet<FacilityId>> {
		self.facilities.as_ref().map(|ids| ids.iter().copied().collect())
	}
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct TickStateArgs {
	#[serde(default)]
	facilities: Option<Vec<FacilityId>>,
	#[serde(default)]
	summary_only: bool,
}

impl TickStateArgs {
	fn facility_filter(&self) -> Option<BTreeSet<FacilityId>> {
		self.facilities.as_ref().map(|ids| ids.iter().copied().collect())
	}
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
		let area = json!({
			"type": "object",
			"properties": {
				"x": { "type": "integer" },
				"y": { "type": "integer" },
				"w": { "type": "integer", "minimum": 1 },
				"h": { "type": "integer", "minimum": 1 },
			},
			"required": ["x", "y", "w", "h"],
		});
		vec![
			ToolSpec {
				name: "get_blueprint",
				description: "The whole blueprint as a document: sheets, facilities, conduits, comments. With `sheet`, returns only that sheet; with `sheet` and `area`, only the facilities whose footprint meets the rectangle, the conduits crossing it or ending in them, the comments inside it and the underground lanes with a kept end. Ids are unchanged, so a crop is a read-only view, not a save file. Use overview for the layout and wiring at a glance.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"sheet": { "type": "integer", "minimum": 0 },
						"area": area.clone(),
					},
				}),
				read_only: true,
			},
			ToolSpec {
				name: "overview",
				description: "A compact picture of one sheet. `size` is the buildable rectangle, `aic` the AIC area left inside `margin`, and `focus` the temporary agent region or null. `ascii` is an ASCII map of the facility footprints (one glyph a tile, the same glyph across a footprint), belts as flow arrows (`> < ^ v`), pipes as `- | +`, `*` where a belt and pipe share a tile, `#` comments and `.` empty tiles, with x/y rulers and a generated legend naming each glyph. Pass `area` (x, y, w, h) to limit the picture, legend, connections and comments to a rectangle; when the view holds more facilities than there are glyphs, each glyph stands for a building type instead. `legend` gives each visible facility's id, building, name, footprint, rotation, recipe, settings, source rate and primed start, and every port with its tile, the adjacent `outside` tile, side, flow, layer and `link` (a conduit or a directly touching port, or null). `connections` lists every visible conduit with its ends, every direct port-to-port touch and every underground pair; `comments` lists notes in the view. Exact paths and share data stay in get_blueprint.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"sheet": { "type": "integer", "minimum": 0 },
						"area": area.clone(),
					},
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
							"anyOf": [area.clone(), { "type": "null" }],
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
				description: "Applies ops as one atomic, undoable step; nothing changes if any is rejected. An invalid blueprint (for example one saved before a validation rule was added) opens editable so its errors can be fixed; while it is invalid, a successful apply returns an `issues` list. Each op is an object tagged by \"op\"; unknown fields and unknown refs are rejected. \
					Any op that creates something may add \"ref\":\"name\"; later ops in the same batch use that name wherever an id is expected, e.g. {\"op\":\"place\",...,\"ref\":\"s\"} then {\"op\":\"configure\",\"facility\":\"s\",...}. ref works on place/insert (facility), draw/connect/auto_connect (conduit), add_comment (comment) and add_sheet (sheet). \
					Sheets: add_sheet {name,w,h}, resize_sheet {sheet,w,h,margin}, rename_sheet {sheet,name}, set_sheet_depot {sheet,enabled}, remove_sheet {sheet}. \
					Facilities: place {sheet,building,at,rotation,recipe?}, insert {conduit,building,at,rotation} to drop a bridge/splitter/converger/control port onto a belt or pipe, move {facilities,dx,dy}, rotate {facility,rotation}, delete {facilities,conduits} (attached conduits go with a facility; either list may be empty), set_recipe {facility,recipe|null}, set_recipes {facility,recipes}, set_variant {facility,building}, configure {facility,settings}, set_storage_mode {facility,mode}, set_port_item {facility,port,item|null}, set_source_rate {facility,rate|null}, set_prime {facility,prime:{item,count}|null}, set_formation_kind {facility,slot,kind}. Rotation is 0, 90, 180 or 270. \
					Sources (Depot Unloader, mining rig, pump, Spawner protogrid_spawner) deliver the item in settings.item; a mining rig or pump only takes what search_catalog lists under extraction; its rate is set_source_rate, or comes from game data. \
					Control ports (log_conditioner on belts, log_pipe_conditioner on pipes) take settings.item and settings.limit (belt 6 to 30, pipe 6 to 60, in sixes); omit a field or settings to clear it. \
					Conduits: connect {layer,from,to,path}, auto_connect {from,to} routes and places any bridges in one op, draw {sheet,layer,path,from?,to?}, extend {conduit,end,tiles,port?}, join {first,second}, cut_tiles {conduit,tiles}, disconnect {conduit}. \
					Simulation and links: set_supply {item,rate|null}, pair_underground {inlet,outlet}, unpair {facility}. \
					Comments and clip: add_comment {sheet,at,text}, remove_comment {comment}, update_comment {comment,text}, move_comment {comment,at}, paste {sheet,dx,dy,clip}. \
					Place takes an optional recipe that must run in its facility; a facility with variants (see search_catalog) accepts any variant id, and set_recipe turns it into the variant the recipe needs. A Spawner is Protogrid's own simulation building: it delivers any item, belt or pipe, up to the lane (belt 30, pipe 120), and travels in share codes. Returns the ids it created.",
				input_schema: ops.clone(),
				read_only: false,
			},
			ToolSpec {
				name: "check_ops",
				description: "Dry run of apply_ops with the same ops, refs and strict fields: reports whether they would be accepted, changing nothing.",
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
				description: "The belt or pipe path that connecting two ports would take, without committing it. Ports are {facility, port}; an optional layer must match the ports' layer. `bridges` lists the tiles where a bridge would go over a same-layer conduit the path crosses; apply_ops with {\"op\":\"auto_connect\",\"from\":...} places those bridges and the connection in one atomic op.",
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
				description: "Plays the tick simulation and returns the state, see tick_state. Give `ticks` (1 to 180000; 50 make one second) or `seconds` (up to 3600), not both. Needs tick_reset first; after that, edits to the blueprint apply to the running simulation from the next tick and keep its tick count. Measure a rate by differencing the counters of two states, or run a long while and divide. `facilities` limits the facility map to those ids and `summary_only` drops the conduit list and each facility's buffers, which keeps a long run's answer small.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"ticks": { "type": "integer", "minimum": 1, "maximum": MAX_RUN_TICKS },
						"seconds": { "type": "number", "exclusiveMinimum": 0, "maximum": 3600 },
						"facilities": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
						"summary_only": { "type": "boolean" },
					},
				}),
				read_only: true,
			},
			ToolSpec {
				name: "tick_state",
				description: "The tick simulation now: `tick` and `seconds` played; per facility its status (`running`, `starved` with the missing items, `clogged`, `overfed`, `unpowered`, `unconnected` or `idle`), the craft `progress` 0 to 1, its `inputs` and `outputs` buffers, a Protocol Stash's `storage` contents, the cumulative `produced`, `consumed` (items made and taken, by item) and `passed` counters, and the `stored` and `released` moves of a storage or depot facility (into and out of storage, not production or consumption); per conduit the number of `items` on it and the items put on so far (`entered`); every array area that has converted with the tick it last did (`pulses`, its top-left tile and `at`); and `depots`, each sheet's own pool keyed by sheet id, with fractional `stock` and the cumulative `supplied`, `deposited` and `withdrawn` flows by item. Empty and zero entries are left out. `facilities` limits the facility map to those ids and `summary_only` drops the conduit list and each facility's buffers.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"facilities": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
						"summary_only": { "type": "boolean" },
					},
				}),
				read_only: true,
			},
			ToolSpec {
				name: "get_connections",
				description: "The belts, pipes and underground lanes attached to `facility`, with the full conduit path of each so it can be rewired without loading the whole blueprint. Each conduit names its `id`, `layer`, `from` and `to` ports and its `path` tiles; each lane names its `inlet` and `outlet` ports.",
				input_schema: json!({
					"type": "object",
					"properties": { "facility": { "type": "integer", "minimum": 0 } },
					"required": ["facility"],
				}),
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
			"get_blueprint" => self.get_blueprint(parse(args)?),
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
			"tick_run" => self.tick_run(parse::<TickRunArgs>(args)?),
			"tick_state" => self.tick_state(parse::<TickStateArgs>(args)?),
			"get_connections" => self.get_connections(parse::<FacilityArgs>(args)?.facility),
			"get_journal" => Ok(self.get_journal(parse::<SinceArgs>(args)?.since)),
			other => Err(ToolError::new("UnknownTool", format!("unknown tool `{other}`"))),
		}
	}

	fn get_blueprint(&self, args: BlueprintArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let Some(sheet_id) = args.sheet else {
			if args.area.is_some() {
				return Err(ToolError::new(
					"InvalidArguments",
					"area needs the sheet it is measured on",
				));
			}
			return serde_json::to_value(session.document()).map_err(|err| Error::from(err).into());
		};
		let blueprint = session.blueprint();
		let sheet = blueprint.sheet(sheet_id).ok_or(Error::UnknownSheet(sheet_id))?;
		let area = args
			.area
			.map(|area| sheet_area(area, i32::from(sheet.w), i32::from(sheet.h)))
			.transpose()?;
		let mut document = session.document();
		document.blueprint = blueprint.cropped(session.catalog(), sheet_id, area)?;
		serde_json::to_value(document).map_err(|err| Error::from(err).into())
	}

	fn overview(&self, args: OverviewArgs) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		let sheet = blueprint
			.sheet(args.sheet)
			.ok_or(Error::UnknownSheet(args.sheet))?;
		let focus = session
			.focus()
			.filter(|&(sheet, _)| sheet == args.sheet)
			.map(|(_, area)| area);
		let view = args
			.area
			.map(|area| sheet_area(area, i32::from(sheet.w), i32::from(sheet.h)))
			.transpose()?;
		Ok(crate::overview::json(
			args.sheet,
			sheet,
			blueprint.scenario(),
			session.catalog(),
			focus,
			view,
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
		Ok(tick_json(&state, None, false))
	}

	fn tick_run(&self, args: TickRunArgs) -> Result<Value, ToolError> {
		let ticks = args.ticks()?;
		let filter = args.facility_filter();
		self.with_ticks(filter.as_ref(), args.summary_only, |sim| {
			sim.run(ticks);
			sim.state()
		})
	}

	fn tick_state(&self, args: TickStateArgs) -> Result<Value, ToolError> {
		let filter = args.facility_filter();
		self.with_ticks(filter.as_ref(), args.summary_only, |sim| sim.state())
	}

	fn get_connections(&self, facility: FacilityId) -> Result<Value, ToolError> {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		if blueprint.facility(facility).is_none() {
			return Err(Error::UnknownFacility(facility).into());
		}
		let conduits: Vec<Value> = blueprint
			.sheets()
			.values()
			.flat_map(|sheet| sheet.conduits.iter())
			.filter(|(_, conduit)| conduit.ports().any(|port| port.facility == facility))
			.map(|(&id, conduit)| {
				json!({
					"conduit": id,
					"layer": conduit.layer,
					"from": conduit.from,
					"to": conduit.to,
					"path": conduit.path.tiles(),
				})
			})
			.collect();
		let underground: Vec<Value> = blueprint
			.sheets()
			.values()
			.flat_map(|sheet| sheet.undergrounds.iter())
			.filter(|lane| lane.inlet.facility == facility || lane.outlet.facility == facility)
			.map(|lane| json!({ "inlet": lane.inlet, "outlet": lane.outlet }))
			.collect();
		Ok(json!({ "facility": facility, "conduits": conduits, "underground": underground }))
	}

	/// Runs `play` on the tick simulation, applying a blueprint that changed since the last call first.
	///
	/// The session lock is always taken before the tick lock, in [`Self::tick_reset`] too, so the
	/// two paths share one order and cannot deadlock. The session guard is dropped before `play`,
	/// which runs while still holding the tick lock.
	fn with_ticks(
		&self,
		facilities: Option<&BTreeSet<FacilityId>>,
		summary: bool,
		play: impl FnOnce(&mut TickSim) -> TickState,
	) -> Result<Value, ToolError> {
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
		Ok(tick_json(&play(&mut run.sim), facilities, summary))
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
		let mut batch = args.into_refs()?;
		let mut session = self.shared.lock();
		let outcome = session.call_incremental(Origin::Agent, |created| batch.next(created))?;
		let entry = latest_entry(&session);
		let issues = session
			.blueprint()
			.validate(session.catalog())
			.err()
			.map(|error| ToolError::from(error).to_issue());
		let created = serde_json::to_value(&outcome).map_err(Error::from)?;
		let revision = self
			.shared
			.record(Step::Applied { entry }, Change::Applied(outcome));
		let mut answer = json!({ "created": created, "revision": revision });
		if let Some(issue) = issues {
			answer["issues"] = json!([issue]);
		}
		Ok(answer)
	}

	fn check_ops(&self, args: OpsArgs) -> Result<Value, ToolError> {
		let mut batch = args.into_refs()?;
		self.shared
			.lock()
			.check_incremental(|created| batch.next(created))?;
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
/// `facilities` limits the facility map to those ids, and `summary` drops the conduit list and each
/// facility's buffers.
fn tick_json(state: &TickState, facilities: Option<&BTreeSet<FacilityId>>, summary: bool) -> Value {
	let kept: serde_json::Map<String, Value> = state
		.facilities
		.iter()
		.filter(|(id, _)| facilities.is_none_or(|ids| ids.contains(id)))
		.map(|(id, facility)| {
			let mut entry = json!({ "status": facility.status });
			let fields = if summary {
				vec![
					("produced", json!(facility.produced)),
					("consumed", json!(facility.consumed)),
					("stored", json!(facility.stored)),
					("released", json!(facility.released)),
				]
			} else {
				vec![
					("inputs", json!(facility.inputs)),
					("outputs", json!(facility.outputs)),
					("produced", json!(facility.produced)),
					("consumed", json!(facility.consumed)),
					("stored", json!(facility.stored)),
					("released", json!(facility.released)),
					("storage", json!(facility.storage)),
				]
			};
			for (name, counts) in fields {
				if counts.as_object().is_some_and(|counts| !counts.is_empty()) {
					entry[name] = counts;
				}
			}
			if !summary && facility.progress > 0.0 {
				entry["progress"] = json!(facility.progress);
			}
			if facility.passed > 0 {
				entry["passed"] = json!(facility.passed);
			}
			(id.0.to_string(), entry)
		})
		.collect();
	let mut answer = json!({
		"tick": state.tick,
		"seconds": state.tick as f64 / f64::from(sim::TICKS_PER_SECOND),
		"facilities": kept,
	});
	if !summary {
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
		answer["conduits"] = json!(conduits);
	}
	answer["depots"] = json!(state.depots);
	answer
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
