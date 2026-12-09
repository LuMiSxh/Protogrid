// SPDX-License-Identifier: MPL-2.0
//! The tool list a client sees: names, descriptions and input schemas.

use serde_json::{Value, json};

use super::AgentTools;
use super::tick::MAX_RUN_TICKS;

/// How a tool is advertised to the client.
#[derive(Debug, Clone)]
pub struct ToolSpec {
	pub name: &'static str,
	pub description: &'static str,
	pub input_schema: Value,
	pub read_only: bool,
}

impl AgentTools {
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
				description: "A compact picture of one sheet. By default (`detail: \"ascii\"`) it returns only `size`, `aic`, `focus`, `area` and `ascii`, whose text legend already lists each facility with its #id, glyph, building, footprint, rotation and recipe; `detail: \"full\"` adds the JSON fields below. `size` is the buildable rectangle, `aic` the AIC area left inside `margin`, and `focus` the temporary agent region or null. `ascii` is an ASCII map of the facility footprints (one glyph a tile, the same glyph across a footprint), belts as flow arrows (`> < ^ v`), pipes as `- | +`, `*` where a belt and pipe share a tile, `#` comments and `.` empty tiles, with x/y rulers and a generated legend naming each glyph. Pass `area` (x, y, w, h) to limit the picture and, with full detail, the legend, connections and comments to a rectangle; when the view holds more facilities than there are glyphs, each glyph stands for a building type instead. Full detail only: `legend` gives each visible facility's id, building, name, footprint, rotation, recipe, settings, source rate and primed start, and every port with its tile, the adjacent `outside` tile, side, flow, layer and `link` (a conduit or a directly touching port, or null). `connections` lists every visible conduit with its ends, every direct port-to-port touch and every underground pair; `comments` lists notes in the view. Exact paths and share data stay in get_blueprint.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"sheet": { "type": "integer", "minimum": 0 },
						"area": area.clone(),
						"detail": { "type": "string", "enum": ["ascii", "full"], "default": "ascii" },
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
				description: "Catalog entries whose id or name contains the query, ignoring case. `buildings` lists facilities (and their variants), `items` lists every carried good and placing item, and `recipes` lists recipes whose id, building, input, output, byproduct or required gas matches. A recipe's `byproduct` is not an extra output: when present, it replaces the outputs for that craft (one roll per craft), and its `replaces_outputs: true` says so. Use it to turn an item or building name into the id an op needs.",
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
					Any op that creates something may add \"ref\":\"name\"; later ops in the same batch use that name wherever an id is expected, e.g. {\"op\":\"place\",...,\"ref\":\"s\"} then {\"op\":\"configure\",\"facility\":\"s\",...}. ref works on place/insert (facility), draw/connect/auto_connect (conduit), add_comment (comment), add_sheet and duplicate_sheet (sheet). \
					Sheets: add_sheet {name,w,h,margin?} (the AIC area is inset by `margin` tiles, none when omitted), duplicate_sheet {sheet,name} (a new sheet with a copy of everything on `sheet` under fresh ids, including its size, margin and depot setting; the new sheet id is in `created.sheets`, or use its ref), resize_sheet {sheet,w,h,margin}, rename_sheet {sheet,name}, set_sheet_depot {sheet,enabled}, remove_sheet {sheet}. \
					Facilities: place {sheet,building,at,rotation,recipe?}, insert {conduit,building,at,rotation} to drop a bridge/splitter/converger/control port onto a belt or pipe, move {facilities,dx,dy}, move_to {facility,at,rotation?} (puts one facility at the anchor tile, optionally turning it; conduits behave as under move and rotate), rotate {facility,rotation}, delete {facilities,conduits} (attached conduits go with a facility; either list may be empty), set_recipe {facility,recipe|null}, set_recipes {facility,recipes}, set_variant {facility,building}, configure {facility,settings}, set_storage_mode {facility,mode}, set_port_item {facility,port,item|null}, set_source_rate {facility,rate|null}, set_prime {facility,prime:{item,count}|null}, set_formation_kind {facility,slot,kind}. Rotation is 0, 90, 180 or 270. \
					Sources (Depot Unloader, mining rig, pump, Spawner spawner) deliver the item in settings.item; a mining rig or pump only takes what search_catalog lists under extraction; its rate is set_source_rate, or comes from game data. \
					Control ports (item_control_port on belts, pipe_control_port on pipes) take settings.item and settings.limit (belt 6 to 30, pipe 6 to 60, in sixes); omit a field or settings to clear it. \
					Conduits: connect {layer,from,to,path}, auto_connect {from,to,waypoints?,max_length?} routes and places any bridges in one op (waypoints and max_length as in route), draw {sheet,layer,path,from?,to?}, extend {conduit,end,tiles,port?}, join {first,second}, cut_tiles {conduit,tiles}, disconnect {conduit}. \
					Simulation and links: set_supply {item,rate|null}, pair_underground {inlet,outlet}, unpair {facility}. \
					Comments and clip: add_comment {sheet,at,text}, remove_comment {comment}, update_comment {comment,text}, move_comment {comment,at}, paste {sheet,dx,dy,clip}, copy_area {from_sheet,area:{min:{x,y},w,h},to_sheet,dx,dy} (copies the facilities wholly inside `area`, the runs between them or wholly inside, and the comments inside, onto `to_sheet` shifted by dx,dy under fresh ids; the sheets may be the same). \
					Place takes an optional recipe that must run in its facility; a facility with variants (see search_catalog) accepts any variant id, and set_recipe turns it into the variant the recipe needs. A Spawner is Protogrid's own simulation building: it delivers any item, belt or pipe, up to the lane (belt 30, pipe 120), and travels in share codes. Returns `created` (`sheets`, `facilities`, `conduits` and `comments` ids), `refs` (an object mapping each declared ref name to the id it received, for follow-up calls; empty when none was declared) and the new `revision`.",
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
				description: "Reviews one sheet: warnings (unpowered facilities, facilities without a recipe, unconnected ports, a conduit into a recipe that takes none of what it carries, a conduit end that starts or ends in nothing, with its tile, a belt (`ConduitOutsideAic`) or building (`FacilityOutsideAic`) with a tile outside the AIC area; pipes, pipe units, underground ends and the sim-only Spawner may lie outside it; a Depot Bus Section with no chain back to a Depot Bus Port, `DepotSectionOrphan`), net items per minute, and layout metrics: bounding box, occupied and empty tiles inside it, belt and pipe tiles, bridges. Warnings are advice; nothing changes.",
				input_schema: json!({
					"type": "object",
					"properties": { "sheet": { "type": "integer", "minimum": 0 } },
					"required": ["sheet"],
				}),
				read_only: true,
			},
			ToolSpec {
				name: "route",
				description: "The belt or pipe path that connecting two ports would take, without committing it. Ports are {facility, port}; an optional layer must match the ports' layer. `bridges` lists the tiles where a bridge would go over a same-layer conduit the path crosses; apply_ops with {\"op\":\"auto_connect\",\"from\":...} places those bridges and the connection in one atomic op. `waypoints` are tiles the path passes in order without reusing a tile; `max_length` (in path tiles) refuses a longer path with RouteTooLong.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"sheet": { "type": "integer", "minimum": 0 },
						"from": port.clone(),
						"to": port,
						"layer": { "type": "string", "enum": ["Belt", "Pipe"] },
						"waypoints": {
							"type": "array",
							"items": {
								"type": "object",
								"properties": { "x": { "type": "integer" }, "y": { "type": "integer" } },
								"required": ["x", "y"],
							},
						},
						"max_length": { "type": "integer", "minimum": 1 },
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
				description: "Starts the tick simulation over at tick 0 on the current blueprint: the sources, rates and wiring as they are, with discrete items on every belt and pipe, machine buffers and crafts (50 ticks a second of game time). Every random roll (an array converting an item, a chance byproduct per craft) comes from the run `seed`: an integer, or \"random\" for a fresh one; the default seed when left out. The same seed on the same blueprint plays the same run, so compare seeds to see the chance facilities really vary. Returns the state, see tick_state. Changes nothing in the blueprint; an edit made while the simulation runs is applied in place instead of needing this. `sheet` limits the answer to that sheet; `summary_only` answers as tick_state does.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"seed": {
							"oneOf": [
								{ "type": "integer", "minimum": 0 },
								{ "const": "random" },
							],
						},
						"sheet": { "type": "integer", "minimum": 0 },
						"summary_only": { "type": "boolean" },
					},
				}),
				read_only: true,
			},
			ToolSpec {
				name: "tick_run",
				description: "Plays the tick simulation and returns the state, see tick_state. Give `ticks` (1 to 30240000; 50 make one second) or `seconds` (up to 604800, seven game days), not both. Needs tick_reset first; after that, edits to the blueprint apply to the running simulation from the next tick and keep its tick count. Measure a rate by differencing the counters of two states, or run a long while and divide. `facilities` limits the facility map to those ids and `summary_only` drops the conduit list and each facility's buffers, which keeps a long run's answer small. `sheet` limits the answer to that sheet's facilities, conduits, depot and Rebuilding Depot; the whole blueprint is still simulated.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"ticks": { "type": "integer", "minimum": 1, "maximum": MAX_RUN_TICKS },
						"seconds": { "type": "number", "exclusiveMinimum": 0, "maximum": 604800 },
						"facilities": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
						"sheet": { "type": "integer", "minimum": 0 },
						"summary_only": { "type": "boolean" },
					},
				}),
				read_only: true,
			},
			ToolSpec {
				name: "tick_state",
				description: "The tick simulation now: `tick` and `seconds` played, and the run `seed`; per facility its status (`running`, `starved` with the missing items, `clogged`, `overfed`, `unpowered`, `unconnected` or `idle`), the craft `progress` 0 to 1, its `inputs` and `outputs` buffers, a Protocol Stash's `storage`: every slot in order as `{slot, item, count}` or `{slot, empty: true}`, also in a summary, the cumulative `produced`, `consumed` (items made and taken, by item) and `passed` counters, and the `stored` and `released` moves of a storage or depot facility (into and out of storage, not production or consumption); per conduit the number of `items` on it and the items put on so far (`entered`); every array area that has converted with the tick it last did (`pulses`, its top-left tile and `at`); `depots`, each sheet's own pool keyed by sheet id, with fractional `stock` and the cumulative `supplied`, `deposited` and `withdrawn` flows by item; and `rebuilding`, a sheet's shared Rebuilding Depot when a Rebuilding Supply Port stands there, with whole-item `stock` and the cumulative `deposited` and `spent` flows by item. Empty and zero entries are left out. `facilities` limits the facility map to those ids, `sheet` limits the answer to that sheet, and `summary_only` drops the conduit list and each facility's buffers and adds `sheets`: per sheet id the number of facilities in each status (`statuses`, by status name), a Protocol Stash's summed `storage` and the depot and Rebuilding Depot `stock` in whole items.",
				input_schema: json!({
					"type": "object",
					"properties": {
						"facilities": { "type": "array", "items": { "type": "integer", "minimum": 0 } },
						"sheet": { "type": "integer", "minimum": 0 },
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
}
