// SPDX-License-Identifier: MPL-2.0
//! Drives the tool handlers in-process against the bundled catalog.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use protogrid_core::catalog::Catalog;
use protogrid_core::{DiagnosticTarget, Origin, Session, Tile};
use protogrid_mcp::{AgentTools, Change, SharedSession};
use serde_json::{Value, json};

struct Fixture {
	tools: AgentTools,
	shared: SharedSession,
	changes: std::sync::mpsc::Receiver<Change>,
	wakes: Arc<AtomicUsize>,
}

fn fixture() -> Fixture {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let wakes = Arc::new(AtomicUsize::new(0));
	let counter = Arc::clone(&wakes);
	let (shared, changes) = SharedSession::new(Session::new(catalog), move || {
		counter.fetch_add(1, Ordering::SeqCst);
	});
	Fixture {
		tools: AgentTools::new(shared.clone()),
		shared,
		changes,
		wakes,
	}
}

fn place(sheet: u64, x: i32, y: i32) -> Value {
	json!({"op": "place", "sheet": sheet, "building": "refining_unit", "at": {"x": x, "y": y}})
}

fn blueprint(tools: &AgentTools) -> Value {
	tools.call("get_blueprint", json!({})).expect("blueprint")
}

fn sheets_of(tools: &AgentTools) -> Value {
	blueprint(tools)["blueprint"]["sheets"].clone()
}

fn journal(tools: &AgentTools, since: u64) -> Value {
	tools
		.call("get_journal", json!({"since": since}))
		.expect("journal")
}

/// Sheet 1 with one facility (id 2) at the origin; revision 1.
fn with_one_facility() -> Fixture {
	let fx = fixture();
	let ops = json!({"ops": [{"op": "add_sheet", "name": "main", "w": 20, "h": 20}, place(1, 0, 0)]});
	fx.tools.call("apply_ops", ops).expect("apply");
	fx
}

#[test]
fn apply_reads_back_and_journals_as_one_agent_step() {
	let fx = with_one_facility();
	let sheet = &sheets_of(&fx.tools)["1"];
	assert_eq!(sheet["name"], "main");
	assert_eq!(
		sheet["facilities"]["2"],
		json!({"building": "refining_unit", "at": {"x": 0, "y": 0}, "rotation": 0})
	);

	let log = journal(&fx.tools, 0);
	assert_eq!(log["revision"], 1);
	assert_eq!(log["reset"], false);
	assert_eq!(log["events"][0]["kind"], "applied");
	assert_eq!(log["events"][0]["entry"]["origin"], "Agent");
	assert_eq!(log["events"][0]["entry"]["op"]["op"], "batch");
	assert_eq!(journal(&fx.tools, 1)["events"], json!([]));
}

#[test]
fn a_rejected_batch_changes_nothing_even_when_its_first_op_is_valid() {
	let fx = with_one_facility();
	let before = blueprint(&fx.tools);
	let batch = json!({"ops": [place(1, 10, 10), place(1, 1, 1)]});

	let err = fx.tools.call("apply_ops", batch).expect_err("second op overlaps");
	assert_eq!(err.kind, "Overlap");
	assert_eq!(
		err.message,
		"facilities FacilityId(2) and FacilityId(4) overlap at Tile { x: 1, y: 1 }"
	);
	assert_eq!(err.details["op_index"], "1");
	assert_eq!(
		err.hint.as_deref(),
		Some("Move one of them or route around the tile.")
	);
	assert_eq!(
		err.targets,
		[
			DiagnosticTarget::Facility(protogrid_core::FacilityId(2)),
			DiagnosticTarget::Facility(protogrid_core::FacilityId(4)),
			DiagnosticTarget::Tile(Tile::new(1, 1)),
		]
	);
	assert_eq!(blueprint(&fx.tools), before);
	assert_eq!(journal(&fx.tools, 0)["revision"], 1);
	assert_eq!(fx.changes.try_iter().count(), 1);
}

#[test]
fn check_ops_reports_the_verdict_without_touching_anything() {
	let fx = with_one_facility();
	let before = blueprint(&fx.tools);

	let err = fx
		.tools
		.call("check_ops", json!({"ops": [place(1, 1, 1)]}))
		.expect_err("overlap");
	assert_eq!(err.kind, "Overlap");
	assert_eq!(
		fx.tools.call("check_ops", json!({"ops": [place(1, 5, 5)]})),
		Ok(json!({"ok": true}))
	);
	assert_eq!(blueprint(&fx.tools), before);
	assert_eq!(journal(&fx.tools, 0)["revision"], 1);
	assert_eq!(fx.changes.try_iter().count(), 1);
}

#[test]
fn an_empty_batch_is_an_error_and_commits_nothing() {
	let fx = with_one_facility();
	let before = blueprint(&fx.tools);

	for tool in ["apply_ops", "check_ops"] {
		let err = fx.tools.call(tool, json!({"ops": []})).expect_err("empty");
		assert_eq!(
			(err.kind.as_str(), err.message.as_str()),
			("InvalidArguments", "ops must not be empty")
		);
	}
	assert_eq!(blueprint(&fx.tools), before);
	assert_eq!(journal(&fx.tools, 0)["revision"], 1);
	assert_eq!(fx.changes.try_iter().count(), 1);
}

#[test]
fn undo_and_redo_advance_the_revision_and_are_reported_to_pollers() {
	let fx = with_one_facility();

	assert_eq!(fx.tools.call("undo", json!({})), Ok(json!({"revision": 2})));
	assert_eq!(
		fx.tools.call("undo", json!({})).expect_err("empty").kind,
		"NothingToUndo"
	);
	assert_eq!(fx.tools.call("redo", json!({})), Ok(json!({"revision": 3})));

	let since_apply = journal(&fx.tools, 1);
	assert_eq!(since_apply["revision"], 3);
	assert_eq!(
		since_apply["events"],
		json!([{"revision": 2, "kind": "undone"}, {"revision": 3, "kind": "redone"}])
	);
	assert_eq!(journal(&fx.tools, 3)["events"], json!([]));

	let seen: Vec<Change> = fx.changes.try_iter().collect();
	assert_eq!(seen.len(), 3);
	assert_eq!(seen[1..], [Change::Undone, Change::Redone]);
	assert_eq!(fx.wakes.load(Ordering::SeqCst), 3);
}

#[test]
fn a_revision_the_history_no_longer_covers_gets_the_whole_journal() {
	let fx = with_one_facility();
	for _ in 0..protogrid_core::JOURNAL_CAP {
		fx.tools.call("undo", json!({})).expect("undo");
		fx.tools.call("redo", json!({})).expect("redo");
	}
	let covered = journal(&fx.tools, 201);
	assert_eq!(covered["reset"], false);

	let stale = journal(&fx.tools, 0);
	assert_eq!(stale["reset"], true);
	assert_eq!(stale["revision"], 201);
	assert_eq!(stale["entries"][0]["origin"], "Agent");
	assert_eq!(stale["entries"].as_array().map(Vec::len), Some(1));
	assert_eq!(journal(&fx.tools, 999)["reset"], true);
}

#[test]
fn user_edits_through_the_shared_handle_show_up_for_the_agent() {
	let fx = fixture();
	let op = serde_json::from_value(json!({"op": "add_sheet", "name": "mine", "w": 8, "h": 8})).expect("op");
	fx.shared.lock().call(Origin::User, op).expect("user edit");

	assert_eq!(sheets_of(&fx.tools)["1"]["name"], "mine");
	assert_eq!(fx.wakes.load(Ordering::SeqCst), 0);
}

#[test]
fn catalog_search_finds_items_recipes_and_buildings() {
	let fx = fixture();
	let hits = fx
		.tools
		.call("search_catalog", json!({"query": "REFINING UNIT"}))
		.expect("search");
	assert_eq!(hits["version"], "1.7.2@12286495-6");
	assert_eq!(hits["buildings"].as_array().map(Vec::len), Some(1));
	assert_eq!(hits["buildings"][0]["id"], "refining_unit_solid");
	assert_eq!(hits["buildings"][0]["variants"][1]["id"], "refining_unit");
	assert_eq!(hits["items"][0]["id"], "refining_unit");
	assert_eq!(hits["items"][0]["placeable"], true);
	assert_eq!(hits["recipes"], json!([]));
	let powder = fx
		.tools
		.call("search_catalog", json!({"query": "ferrium powder"}))
		.expect("search items and recipes");
	assert!(
		powder["items"]
			.as_array()
			.is_some_and(|items| items.iter().any(|item| item["id"] == "ferrium_powder")),
		"the item is found by its display name"
	);
	assert!(
		powder["recipes"]
			.as_array()
			.is_some_and(|recipes| recipes.iter().any(|recipe| recipe["id"] == "ferrium_powder")),
		"the recipe that makes the item matches through its output"
	);
	let all = fx.tools.call("list_catalog", json!({})).expect("list");
	assert_eq!(all["buildings"].as_array().map(Vec::len), Some(60));
}

#[test]
fn catalog_search_marks_a_chance_byproduct_as_replacing_the_outputs() {
	let fx = fixture();
	let hits = fx
		.tools
		.call("search_catalog", json!({"query": "clean_lucidolite_gas"}))
		.expect("search");
	let recipes = hits["recipes"].as_array().expect("recipes");
	let recipe = recipes
		.iter()
		.find(|recipe| recipe["id"] == "clean_lucidolite_gas_from_equprium_gas_and_equiragen")
		.expect("the chance recipe is found");
	assert_eq!(
		recipe["outputs"],
		json!([{ "item": "clean_lucidolite_gas", "count": 2 }])
	);
	assert_eq!(
		recipe["byproduct"],
		json!({
			"item": "turbid_lucidolite_gas",
			"count": 2,
			"chance_percent": 50,
			"replaces_outputs": true,
		})
	);
}

/// Sheet 1 with a Mix Pool (facility 3) at (10, 10) and no recipe.
fn with_one_pool() -> Fixture {
	let fx = with_one_facility();
	let ops = json!({"ops": [{"op": "place", "sheet": 1, "building": "expanded_crucible", "at": {"x": 10, "y": 10}}]});
	fx.tools.call("apply_ops", ops).expect("apply");
	fx
}

#[test]
fn set_recipes_hosts_two_recipes_on_an_expanded_crucible() {
	let fx = with_one_pool();
	let ops = json!({"ops": [{
		"op": "set_recipes",
		"facility": 3,
		"recipes": ["hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible", "cuprium_solution_from_cuprium_powder_and_precipitation_acid_in_reactor_crucible"]
	}]});
	fx.tools.call("apply_ops", ops).expect("set both recipes");
	let facility = &sheets_of(&fx.tools)["1"]["facilities"]["3"];
	assert_eq!(
		facility["recipe"],
		"hetonite_from_hetonite_solution_and_ferrium_powder_in_reactor_crucible"
	);
	assert_eq!(
		facility["extra_recipes"],
		json!(["cuprium_solution_from_cuprium_powder_and_precipitation_acid_in_reactor_crucible"])
	);
}

#[test]
fn a_spawner_is_placed_set_to_an_item_and_a_rate_and_stays_within_its_lane() {
	let fx = fixture();
	let setup = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 20, "h": 20},
		{"op": "place", "sheet": 1, "building": "spawner", "at": {"x": 4, "y": 4}},
		{"op": "place", "sheet": 1, "building": "fluid_tank", "at": {"x": 10, "y": 4}},
		{"op": "configure", "facility": 2, "settings": {"item": "clean_water"}},
	]});
	fx.tools.call("apply_ops", setup).expect("setup");
	let port = |facility: u64, port: u64| json!({"facility": facility, "port": port});
	let route = json!({"sheet": 1, "from": port(2, 1), "to": port(3, 0)});
	let route = fx.tools.call("route", route).expect("route");
	let connect = json!({"op": "connect", "layer": "Pipe", "from": port(2, 1), "to": port(3, 0), "path": route["path"]});
	let rate = json!({"op": "set_source_rate", "facility": 2, "rate": 90});
	fx.tools
		.call("apply_ops", json!({"ops": [connect, rate]}))
		.expect("connect and set the rate");

	fx.tools.call("tick_reset", json!({})).expect("reset");
	let entered = |state: &Value| {
		state["conduits"]["4"]["entered"]["clean_water"]
			.as_u64()
			.unwrap_or(0)
	};
	let before = fx
		.tools
		.call("tick_run", json!({"ticks": 3000}))
		.expect("warm up");
	let after = fx
		.tools
		.call("tick_run", json!({"ticks": 3000}))
		.expect("measure");
	let rate = (entered(&after) - entered(&before)) as i64;
	assert!(
		(rate - 90).abs() <= 2,
		"the spawner delivers its 90 a minute through the pipe: {rate}"
	);

	let too_much = json!({"ops": [{"op": "set_source_rate", "facility": 2, "rate": 121}]});
	let err = fx
		.tools
		.call("apply_ops", too_much)
		.expect_err("above the pipe lane");
	assert_eq!(err.kind, "RateAboveLane");
}

#[test]
fn configure_sets_a_control_ports_item_and_limit_and_names_the_rule_it_breaks() {
	let fx = with_one_facility();
	let place = json!({"ops": [{"op": "place", "sheet": 1, "building": "item_control_port", "at": {"x": 10, "y": 10}}]});
	fx.tools.call("apply_ops", place).expect("place");
	let configure =
		|settings: Value| json!({"ops": [{"op": "configure", "facility": 3, "settings": settings}]});

	let err = fx
		.tools
		.call("apply_ops", configure(json!({"limit": 36})))
		.expect_err("a belt port stops at 30");
	assert_eq!(err.kind, "IllegalLimit");

	fx.tools
		.call(
			"apply_ops",
			configure(json!({"item": "ferrium_powder", "limit": 12})),
		)
		.expect("configure");
	assert_eq!(
		sheets_of(&fx.tools)["1"]["facilities"]["3"]["settings"],
		json!({"item": "ferrium_powder", "limit": 12})
	);
}

#[test]
fn set_recipe_attaches_a_recipe_its_building_runs_and_clears_it() {
	let fx = with_one_pool();
	let set = |facility: u64, recipe: Value| json!({"ops": [{"op": "set_recipe", "facility": facility, "recipe": recipe}]});

	let err = fx
		.tools
		.call(
			"apply_ops",
			set(
				2,
				json!("hetonite_from_hetonite_solution_and_ferrium_powder_in_expanded_crucible"),
			),
		)
		.expect_err("a furnace runs no pool recipe");
	assert_eq!(
		(err.kind.as_str(), err.message.as_str()),
		(
			"RecipeNotForBuilding",
			r#"facility FacilityId(2) is a BuildingId("refining_unit"), which does not run recipe RecipeId("hetonite_from_hetonite_solution_and_ferrium_powder_in_expanded_crucible")"#
		)
	);

	fx.tools
		.call(
			"apply_ops",
			set(
				3,
				json!("hetonite_from_hetonite_solution_and_ferrium_powder_in_expanded_crucible"),
			),
		)
		.expect("attach");
	assert_eq!(
		sheets_of(&fx.tools)["1"]["facilities"]["3"]["recipe"],
		"hetonite_from_hetonite_solution_and_ferrium_powder_in_expanded_crucible"
	);
	fx.tools.call("apply_ops", set(3, Value::Null)).expect("clear");
	assert_eq!(
		sheets_of(&fx.tools)["1"]["facilities"]["3"],
		json!({"building": "expanded_crucible", "at": {"x": 10, "y": 10}, "rotation": 0})
	);
}

#[test]
fn place_attaches_the_recipe_its_building_runs() {
	let fx = with_one_facility();
	let place = json!({"ops": [{"op": "place", "sheet": 1, "building": "expanded_crucible", "at": {"x": 10, "y": 10}, "recipe": "hetonite_from_hetonite_solution_and_ferrium_powder_in_expanded_crucible"}]});
	fx.tools.call("apply_ops", place).expect("place");
	assert_eq!(
		sheets_of(&fx.tools)["1"]["facilities"]["3"],
		json!({"building": "expanded_crucible", "at": {"x": 10, "y": 10}, "rotation": 0, "recipe": "hetonite_from_hetonite_solution_and_ferrium_powder_in_expanded_crucible"})
	);
}

#[test]
fn apply_ops_refuses_a_bad_op_with_its_error_kind() {
	let refused = [
		(json!({"op": "fly"}), "InvalidArguments"),
		(json!({"op": "remove_sheet", "sheet": 1}), "LastSheet"),
		(
			json!({"op": "update_comment", "comment": 99, "text": "x"}),
			"UnknownComment",
		),
		(
			json!({"op": "place", "sheet": 1, "building": "refining_unit", "at": {"x": 10, "y": 10}, "recipe": "hetonite_from_hetonite_solution_and_ferrium_powder_in_expanded_crucible"}),
			"RecipeNotForBuilding",
		),
	];
	for (op, kind) in refused {
		let fx = with_one_facility();
		let err = fx
			.tools
			.call("apply_ops", json!({"ops": [op]}))
			.expect_err("refused");
		assert_eq!(err.kind, kind);
	}
}

#[test]
fn rename_sheet_changes_the_name_and_undo_restores_it() {
	let fx = with_one_facility();
	fx.tools
		.call(
			"apply_ops",
			json!({"ops": [{"op": "rename_sheet", "sheet": 1, "name": "north"}]}),
		)
		.expect("rename");
	assert_eq!(sheets_of(&fx.tools)["1"]["name"], "north");

	fx.tools.call("undo", json!({})).expect("undo");
	assert_eq!(sheets_of(&fx.tools)["1"]["name"], "main");
}

#[test]
fn remove_sheet_drops_its_contents_and_the_last_sheet_stays() {
	let fx = with_one_facility();
	fx.tools
		.call(
			"apply_ops",
			json!({"ops": [{"op": "add_sheet", "name": "spare", "w": 4, "h": 4}]}),
		)
		.expect("add sheet");
	fx.tools
		.call("apply_ops", json!({"ops": [{"op": "remove_sheet", "sheet": 1}]}))
		.expect("remove");
	assert_eq!(
		sheets_of(&fx.tools),
		json!({"3": {"name": "spare", "w": 4, "h": 4, "facilities": {}, "conduits": {}, "comments": {}}})
	);

	let err = fx
		.tools
		.call("apply_ops", json!({"ops": [{"op": "remove_sheet", "sheet": 3}]}))
		.expect_err("last sheet");
	assert_eq!(
		(err.kind.as_str(), err.message.as_str()),
		("LastSheet", "a blueprint needs at least one sheet")
	);
	assert_eq!(sheets_of(&fx.tools)["3"]["name"], "spare");
}

#[test]
fn update_comment_replaces_its_text_and_keeps_its_place() {
	let fx = with_one_facility();
	let comment = json!({"ops": [{"op": "add_comment", "sheet": 1, "at": {"x": 2, "y": 3}, "text": "old"}]});
	fx.tools.call("apply_ops", comment).expect("comment");

	fx.tools
		.call(
			"apply_ops",
			json!({"ops": [{"op": "update_comment", "comment": 3, "text": "new"}]}),
		)
		.expect("update");
	assert_eq!(
		sheets_of(&fx.tools)["1"]["comments"]["3"],
		json!({"at": {"x": 2, "y": 3}, "text": "new"})
	);

	let err = fx
		.tools
		.call(
			"apply_ops",
			json!({"ops": [{"op": "update_comment", "comment": 99, "text": "x"}]}),
		)
		.expect_err("unknown comment");
	assert_eq!(err.kind, "UnknownComment");
}

#[test]
fn a_batch_can_refer_to_a_comment_its_earlier_op_added() {
	let fx = fixture();
	let batch = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 20, "h": 20},
		{"op": "add_comment", "sheet": 1, "at": {"x": 2, "y": 3}, "text": "old", "ref": "note"},
		{"op": "update_comment", "comment": "note", "text": "new"},
	]});
	let applied = fx.tools.call("apply_ops", batch).expect("apply");
	assert_eq!(applied["created"]["comments"], json!([2]));
	assert_eq!(applied["refs"], json!({"note": 2}));
	assert_eq!(
		sheets_of(&fx.tools)["1"]["comments"]["2"],
		json!({"at": {"x": 2, "y": 3}, "text": "new"})
	);
}

#[test]
fn move_comment_changes_only_its_place() {
	let fx = with_one_facility();
	let comment = json!({"ops": [{"op": "add_comment", "sheet": 1, "at": {"x": 2, "y": 3}, "text": "note"}]});
	fx.tools.call("apply_ops", comment).expect("comment");

	fx.tools
		.call(
			"apply_ops",
			json!({"ops": [{"op": "move_comment", "comment": 3, "at": {"x": 7, "y": 1}}]}),
		)
		.expect("move");
	assert_eq!(
		sheets_of(&fx.tools)["1"]["comments"]["3"],
		json!({"at": {"x": 7, "y": 1}, "text": "note"})
	);
}

#[test]
fn validate_reports_no_issues_for_a_blueprint_the_session_accepted() {
	let fx = with_one_facility();
	assert_eq!(fx.tools.call("validate", json!({})), Ok(json!({"issues": []})));
}

#[test]
fn analyze_reviews_one_sheet_and_rejects_an_unknown_one() {
	let fx = with_one_facility();
	let review = fx.tools.call("analyze", json!({"sheet": 1})).expect("analyze");
	assert_eq!(
		review["warnings"],
		json!([
			{"kind": "unpowered", "facility": 2},
			{"kind": "no_recipe", "facility": 2},
		])
	);
	assert_eq!(review["net"], json!({}));
	assert_eq!(
		review["layout"],
		json!({
			"facilities": 1,
			"bridges": 0,
			"belt_tiles": 0,
			"pipe_tiles": 0,
			"bounds": {"min": {"x": 0, "y": 0}, "width": 3, "height": 3},
			"area": 9,
			"occupied_tiles": 9,
			"empty_tiles": 0,
		})
	);
}

#[test]
fn sheet_reads_refuse_a_sheet_that_does_not_exist() {
	let fx = with_one_facility();
	for tool in ["overview", "analyze"] {
		let err = fx.tools.call(tool, json!({"sheet": 9})).expect_err(tool);
		assert_eq!(err.kind, "UnknownSheet", "{tool}");
	}
}

#[test]
fn set_formation_kind_sets_a_slot_and_analyze_lists_the_arrays() {
	let fx = fixture();
	let setup = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 60, "h": 60},
		{"op": "place", "sheet": 1, "building": "bipolar_forge_of_luminance", "at": {"x": 10, "y": 15}},
	]});
	fx.tools.call("apply_ops", setup).expect("apply");

	let set = json!({"ops": [{"op": "set_formation_kind", "facility": 2, "slot": 1, "kind": "turbid"}]});
	fx.tools.call("apply_ops", set).expect("set kind");
	assert_eq!(
		sheets_of(&fx.tools)["1"]["facilities"]["2"]["settings"],
		json!({"formation": ["luminous", "turbid"]})
	);

	let review = fx.tools.call("analyze", json!({"sheet": 1})).expect("analyze");
	let arrays = review["arrays"].as_array().expect("the two slot areas");
	assert_eq!(arrays.len(), 2);
	assert_eq!(arrays[0]["kind"], json!("luminous"));
	assert_eq!(arrays[0]["slots"], json!([[2, 0]]));
	assert_eq!(arrays[1]["kind"], json!("turbid"));
	assert_eq!(arrays[1]["slots"], json!([[2, 1]]));
	assert_eq!(
		arrays[1]["rect"],
		json!({"min": {"x": 19, "y": 15}, "w": 5, "h": 5})
	);

	let refused =
		json!({"ops": [{"op": "set_formation_kind", "facility": 2, "slot": 0, "kind": "equilibrium"}]});
	assert_eq!(
		fx.tools
			.call("apply_ops", refused)
			.expect_err("equilibrium is never set")
			.kind,
		"EquilibriumNotSettable"
	);
}

#[test]
fn overview_maps_a_fed_belt_and_links_both_ports() {
	let fx = with_a_fed_belt();
	let view = fx
		.tools
		.call("overview", json!({"sheet": 1, "detail": "full"}))
		.expect("overview");
	println!("{}", view["ascii"].as_str().expect("ascii"));
	assert_eq!(view["size"], json!({"w": 20, "h": 20}));
	assert_eq!(view["aic"], json!({"x": 0, "y": 0, "w": 20, "h": 20}));
	assert_eq!(view["focus"], Value::Null);
	assert_eq!(view["area"], json!({"x": 9, "y": 0, "w": 9, "h": 10}));
	assert_eq!(view["legend"][0]["glyph"], "A");
	assert_eq!(view["legend"][0]["facility"], 2);
	assert_eq!(view["legend"][0]["settings"]["port_items"]["0"], "ferrium_powder");
	assert_eq!(
		view["legend"][0]["ports"][0]["link"],
		json!({"kind": "conduit", "conduit": 6, "other": {"facility": 3, "port": 0}})
	);
	assert_eq!(
		view["legend"][1]["ports"][0]["link"],
		json!({"kind": "conduit", "conduit": 6, "other": {"facility": 2, "port": 0}})
	);
	assert_eq!(
		(
			view["legend"][2]["glyph"].as_str(),
			view["legend"][2]["facility"].as_u64(),
			view["legend"][2]["building"].as_str()
		),
		(Some("C"), Some(4), Some("depot_bus_port"))
	);
	assert_eq!(
		(
			view["legend"][3]["glyph"].as_str(),
			view["legend"][3]["facility"].as_u64(),
			view["legend"][3]["building"].as_str()
		),
		(Some("D"), Some(5), Some("depot_bus_port"))
	);
	assert_eq!(
		view["connections"],
		json!([{
			"kind": "conduit",
			"conduit": 6,
			"layer": "Belt",
			"from": {"facility": 2, "port": 0},
			"to": {"facility": 3, "port": 0},
			"tiles": 3,
		}])
	);
	assert_eq!(
		view["ascii"],
		concat!(
			"sheet 1 \"main\" 20x20, showing x 9..17 and y 0..9\n",
			"     011111111\n",
			"     901234567\n",
			" 0 | .........\n",
			" 1 | ....CCCC.\n",
			" 2 | .AAACCCC.\n",
			" 3 | ..v.CCCC.\n",
			" 4 | ..v.CCCC.\n",
			" 5 | ..v.DDDD.\n",
			" 6 | .BBBDDDD.\n",
			" 7 | ....DDDD.\n",
			" 8 | ....DDDD.\n",
			" 9 | .........\n",
			"legend:\n",
			"  A  #2  Depot Unloader (depot_unloader)  3x1 at (10,2) rot 0\n",
			"  B  #3  Depot Loader (depot_loader)  3x1 at (10,6) rot 0\n",
			"  C  #4  Depot Bus Port (depot_bus_port)  4x4 at (13,1) rot 0\n",
			"  D  #5  Depot Bus Port (depot_bus_port)  4x4 at (13,5) rot 0\n",
			"  belt: > < ^ v (flow)  pipe: - | +  belt and pipe on a tile: *  comment: #  empty: .\n",
		)
	);
}

#[test]
fn overview_defaults_to_the_picture_and_full_adds_the_json_detail() {
	let fx = with_a_fed_belt();
	let ascii = fx.tools.call("overview", json!({"sheet": 1})).expect("overview");
	let named = fx
		.tools
		.call("overview", json!({"sheet": 1, "detail": "ascii"}))
		.expect("overview");
	assert_eq!(ascii, named);
	assert_eq!(
		ascii,
		json!({
			"sheet": 1,
			"name": "main",
			"size": {"w": 20, "h": 20},
			"aic": {"x": 0, "y": 0, "w": 20, "h": 20},
			"focus": null,
			"area": {"x": 9, "y": 0, "w": 9, "h": 10},
			"ascii": concat!(
				"sheet 1 \"main\" 20x20, showing x 9..17 and y 0..9\n",
				"     011111111\n",
				"     901234567\n",
				" 0 | .........\n",
				" 1 | ....CCCC.\n",
				" 2 | .AAACCCC.\n",
				" 3 | ..v.CCCC.\n",
				" 4 | ..v.CCCC.\n",
				" 5 | ..v.DDDD.\n",
				" 6 | .BBBDDDD.\n",
				" 7 | ....DDDD.\n",
				" 8 | ....DDDD.\n",
				" 9 | .........\n",
				"legend:\n",
				"  A  #2  Depot Unloader (depot_unloader)  3x1 at (10,2) rot 0\n",
				"  B  #3  Depot Loader (depot_loader)  3x1 at (10,6) rot 0\n",
				"  C  #4  Depot Bus Port (depot_bus_port)  4x4 at (13,1) rot 0\n",
				"  D  #5  Depot Bus Port (depot_bus_port)  4x4 at (13,5) rot 0\n",
				"  belt: > < ^ v (flow)  pipe: - | +  belt and pipe on a tile: *  comment: #  empty: .\n",
			),
		})
	);

	let full = fx
		.tools
		.call("overview", json!({"sheet": 1, "detail": "full"}))
		.expect("overview");
	let mut reduced = full.clone();
	for key in ["legend", "connections", "comments"] {
		reduced.as_object_mut().expect("object").remove(key);
	}
	assert_eq!(
		reduced, ascii,
		"full only adds the legend, connections and comments"
	);
	assert_eq!(full["legend"].as_array().expect("legend").len(), 4);
	assert_eq!(full["connections"].as_array().expect("connections").len(), 1);
}

#[test]
fn set_focus_marks_an_area_and_clears_it_without_a_revision() {
	let fx = with_one_facility();
	let before = blueprint(&fx.tools);
	let area = json!({"x": 1, "y": 2, "w": 4, "h": 3});

	let focused = fx
		.tools
		.call("set_focus", json!({"sheet": 1, "area": area}))
		.expect("focus");
	assert_eq!(focused["focus"], area);
	let view = fx.tools.call("overview", json!({"sheet": 1})).expect("overview");
	assert_eq!(view["focus"], area);
	assert_eq!(journal(&fx.tools, 0)["revision"], 1, "focus adds no revision");
	assert_eq!(blueprint(&fx.tools), before, "focus changes no blueprint");

	let cleared = fx
		.tools
		.call("set_focus", json!({"sheet": 1, "area": null}))
		.expect("clear");
	assert_eq!(cleared["focus"], Value::Null);
	let view = fx.tools.call("overview", json!({"sheet": 1})).expect("overview");
	assert_eq!(view["focus"], Value::Null);
	assert_eq!(journal(&fx.tools, 0)["revision"], 1, "clearing adds no revision");
}

#[test]
fn set_focus_reports_an_area_outside_the_sheet() {
	let fx = with_one_facility();
	let error = fx
		.tools
		.call(
			"set_focus",
			json!({"sheet": 1, "area": {"x": 18, "y": 0, "w": 4, "h": 4}}),
		)
		.expect_err("outside");
	assert_eq!(error.kind, "InvalidFocus");
}

#[test]
fn overview_draws_pipe_flow_turns_and_a_comment() {
	let fx = fixture();
	let setup = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 10, "h": 10},
		{"op": "draw", "sheet": 1, "layer": "Pipe", "path": [
			{"x": 1, "y": 1}, {"x": 2, "y": 1}, {"x": 2, "y": 2},
		]},
		{"op": "draw", "sheet": 1, "layer": "Belt", "path": [
			{"x": 2, "y": 2}, {"x": 2, "y": 3},
		]},
		{"op": "add_comment", "sheet": 1, "at": {"x": 0, "y": 0}, "text": "note"},
	]});
	fx.tools.call("apply_ops", setup).expect("setup");
	let view = fx
		.tools
		.call("overview", json!({"sheet": 1, "detail": "full"}))
		.expect("overview");
	assert_eq!(
		view["comments"],
		json!([{"comment": 4, "at": {"x": 0, "y": 0}, "text": "note"}])
	);
	assert_eq!(
		view["ascii"],
		concat!(
			"sheet 1 \"main\" 10x10, showing x 0..3 and y 0..4\n",
			"     0123\n",
			" 0 | #...\n",
			" 1 | .-+.\n",
			" 2 | ..*.\n",
			" 3 | ..v.\n",
			" 4 | ....\n",
			"legend:\n",
			"  note at (0,0): note\n",
			"  belt: > < ^ v (flow)  pipe: - | +  belt and pipe on a tile: *  comment: #  empty: .\n",
		)
	);
}

#[test]
fn overview_reports_a_direct_port_touch_and_an_underground_pair() {
	let fx = fixture();
	let setup = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 20, "h": 20},
		{"op": "place", "sheet": 1, "building": "refining_unit", "at": {"x": 5, "y": 5}},
		{"op": "place", "sheet": 1, "building": "item_control_port", "at": {"x": 5, "y": 4}},
		{"op": "place", "sheet": 1, "building": "conduit_inlet", "at": {"x": 12, "y": 2}},
		{"op": "place", "sheet": 1, "building": "conduit_outlet", "at": {"x": 16, "y": 2}},
		{"op": "pair_underground", "inlet": 4, "outlet": 5},
	]});
	fx.tools.call("apply_ops", setup).expect("setup");
	let view = fx
		.tools
		.call("overview", json!({"sheet": 1, "detail": "full"}))
		.expect("overview");
	let touching = json!({"kind": "touching", "other": {"facility": 3, "port": 1}});
	assert_eq!(view["legend"][0]["ports"][0]["link"], touching);
	assert_eq!(
		view["legend"][1]["ports"][1]["link"],
		json!({"kind": "touching", "other": {"facility": 2, "port": 0}})
	);
	assert_eq!(view["legend"][1]["ports"][0]["link"], Value::Null);
	assert_eq!(
		view["connections"],
		json!([
			{
				"kind": "touching",
				"layer": "Belt",
				"from": {"facility": 3, "port": 1},
				"to": {"facility": 2, "port": 0},
			},
			{
				"kind": "underground",
				"inlet": {"facility": 4, "port": 0},
				"outlet": {"facility": 5, "port": 0},
			},
		])
	);
}

#[test]
fn route_previews_the_path_and_leaves_the_blueprint_alone() {
	let fx = with_one_facility();
	let created = fx
		.tools
		.call("apply_ops", json!({"ops": [place(1, 0, 8)]}))
		.expect("apply");
	let lower = created["created"]["facilities"][0].clone();
	let ends = |port: u64| json!({"sheet": 1, "from": {"facility": 2, "port": 4}, "to": {"facility": lower, "port": port}});

	let preview = fx.tools.call("route", ends(0)).expect("route");
	assert_eq!(preview["layer"], "Belt");
	assert_eq!(
		preview["path"],
		json!([{"x": 0, "y": 3}, {"x": 0, "y": 4}, {"x": 0, "y": 5}, {"x": 0, "y": 6}, {"x": 0, "y": 7}])
	);
	assert_eq!(journal(&fx.tools, 0)["revision"], 2);
	assert_eq!(sheets_of(&fx.tools)["1"]["conduits"], json!({}));

	let mut pipe = ends(0);
	pipe["layer"] = json!("Pipe");
	assert_eq!(
		fx.tools.call("route", pipe).expect_err("layer").kind,
		"InvalidArguments"
	);
	assert_eq!(
		fx.tools.call("route", ends(99)).expect_err("port").kind,
		"UnknownPort"
	);
}

/// Sheet 1 with an unloader (facility 2) and a loader (facility 3) and a belt drawn across the
/// sheet at y 4 that a connection between them has to cross.
fn with_a_crossing() -> Fixture {
	let fx = fixture();
	let unit = |building: &str, x: i32, y: i32| json!({"op": "place", "sheet": 1, "building": building, "at": {"x": x, "y": y}});
	let across: Vec<Value> = (12..=18).map(|x| json!({"x": x, "y": 4})).collect();
	let setup = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 30, "h": 20},
		unit("depot_unloader", 12, 2),
		unit("depot_loader", 12, 6),
		unit("depot_bus_port", 8, 1),
		unit("depot_bus_port", 8, 5),
		{"op": "draw", "sheet": 1, "layer": "Belt", "path": across},
	]});
	fx.tools.call("apply_ops", setup).expect("setup");
	fx
}

#[test]
fn route_lists_the_bridges_a_crossing_needs() {
	let fx = with_a_crossing();
	let port = |facility: u64| json!({"facility": facility, "port": 0});
	let route = fx
		.tools
		.call("route", json!({"sheet": 1, "from": port(2), "to": port(3)}))
		.expect("route");
	assert_eq!(route["bridges"], json!([{"x": 13, "y": 4}]));
}

#[test]
fn route_passes_the_waypoints_and_honours_max_length() {
	let fx = with_a_crossing();
	let port = |facility: u64| json!({"facility": facility, "port": 0});
	let ends = json!({"sheet": 1, "from": port(2), "to": port(3)});
	let with = |extra: Value| {
		let mut args = ends.clone();
		args.as_object_mut()
			.expect("object")
			.extend(extra.as_object().expect("object").clone());
		args
	};
	let direct = fx.tools.call("route", ends.clone()).expect("route");
	assert_eq!(direct["path"].as_array().expect("path").len(), 3);

	let around = fx
		.tools
		.call("route", with(json!({"waypoints": [{"x": 16, "y": 3}]})))
		.expect("route via a waypoint");
	assert!(
		around["path"]
			.as_array()
			.expect("path")
			.contains(&json!({"x": 16, "y": 3}))
	);

	let refused = fx
		.tools
		.call("route", with(json!({"max_length": 2})))
		.expect_err("too long");
	assert_eq!(refused.kind, "RouteTooLong");
	fx.tools
		.call("route", with(json!({"max_length": 3})))
		.expect("exactly max_length");

	let op = json!({"op": "auto_connect", "from": port(2), "to": port(3), "max_length": 2});
	let refused = fx
		.tools
		.call("apply_ops", json!({"ops": [op]}))
		.expect_err("too long");
	assert_eq!(refused.kind, "RouteTooLong");
}

#[test]
fn plan_production_gives_the_steps_names_and_totals() {
	let fx = fixture();
	let plan = fx
		.tools
		.call(
			"plan_production",
			json!({"targets": [{"item": "flour", "per_minute": 135.0}], "inputs": "all_base"}),
		)
		.expect("plan");
	assert_eq!(
		plan,
		json!({
			"steps": [{
				"recipe": "flour",
				"building": {"id": "shredding_unit", "name": "Shredding Unit"},
				"runs_per_minute": 45.0,
				"machines": 1.5,
				"machines_rounded_up": 2,
				"inputs_per_minute": [{"item": "reed_rye", "name": "Reed Rye", "per_minute": 45.0}],
				"outputs_per_minute": [{"item": "flour", "name": "Flour", "per_minute": 135.0}],
			}],
			"raw_inputs": [{"item": "reed_rye", "name": "Reed Rye", "per_minute": 45.0}],
			"byproducts": [],
			"seeded": [],
			"power_draw": 10,
			"footprint_tiles": 18,
		})
	);
}

#[test]
fn plan_production_stops_at_the_inputs_it_is_given() {
	let fx = fixture();
	let plan = fx
		.tools
		.call(
			"plan_production",
			json!({"targets": [{"item": "ferrium_powder", "per_minute": 60.0}], "inputs": ["ferrium"]}),
		)
		.expect("plan");
	assert_eq!(
		plan,
		json!({
			"steps": [{
				"recipe": "ferrium_powder",
				"building": {"id": "shredding_unit", "name": "Shredding Unit"},
				"runs_per_minute": 60.0,
				"machines": 2.0,
				"machines_rounded_up": 2,
				"inputs_per_minute": [{"item": "ferrium", "name": "Ferrium", "per_minute": 60.0}],
				"outputs_per_minute": [{"item": "ferrium_powder", "name": "Ferrium Powder", "per_minute": 60.0}],
			}],
			"raw_inputs": [{"item": "ferrium", "name": "Ferrium", "per_minute": 60.0}],
			"byproducts": [],
			"seeded": [],
			"power_draw": 10,
			"footprint_tiles": 18,
		})
	);
}

#[test]
fn plan_production_names_the_inputs_it_lacks() {
	let fx = fixture();
	let err = fx
		.tools
		.call(
			"plan_production",
			json!({"targets": [{"item": "ferrium_powder", "per_minute": 60.0}], "inputs": []}),
		)
		.expect_err("unsupplied");
	assert_eq!(
		(err.kind.as_str(), err.message.as_str()),
		("Unsupplied", "the inputs lack ferrium_ore")
	);
}

/// Source (facility 2) to sink (facility 3) over belt 4, delivering 15 iron powder a minute. Each
/// depot part keeps a bus to its east, out of the belt's way.
fn with_a_fed_belt() -> Fixture {
	let fx = fixture();
	let unit = |building: &str, x: i32, y: i32| json!({"op": "place", "sheet": 1, "building": building, "at": {"x": x, "y": y}});
	let setup = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 20, "h": 20},
		unit("depot_unloader", 10, 2),
		unit("depot_loader", 10, 6),
		unit("depot_bus_port", 13, 1),
		unit("depot_bus_port", 13, 5),
	]});
	fx.tools.call("apply_ops", setup).expect("setup");
	let port = |facility: u64| json!({"facility": facility, "port": 0});
	let route = fx
		.tools
		.call("route", json!({"sheet": 1, "from": port(2), "to": port(3)}))
		.expect("route");
	let connect =
		json!({"op": "connect", "layer": "Belt", "from": port(2), "to": port(3), "path": route["path"]});
	let item = json!({"op": "set_port_item", "facility": 2, "port": 0, "item": "ferrium_powder"});
	let supply = json!({"op": "set_supply", "item": "ferrium_powder", "rate": 16});
	fx.tools
		.call("apply_ops", json!({"ops": [connect, item, supply]}))
		.expect("connect and fill the depot");
	fx
}

#[test]
fn tick_state_lists_every_slot_of_a_protocol_stash_in_order() {
	let fx = fixture();
	let spawner = |x: i32| json!({"op": "place", "sheet": 1, "building": "spawner", "at": {"x": x, "y": 8}, "rotation": 90});
	let setup = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 20, "h": 20},
		{"op": "place", "sheet": 1, "building": "protocol_stash", "at": {"x": 10, "y": 10}},
		{"op": "set_storage_mode", "facility": 2, "mode": "local"},
		spawner(10),
		spawner(11),
		{"op": "configure", "facility": 3, "settings": {"item": "ferrium_powder"}},
		{"op": "configure", "facility": 4, "settings": {"item": "hetonite"}},
		{"op": "set_source_rate", "facility": 3, "rate": 30},
		{"op": "set_source_rate", "facility": 4, "rate": 30},
		{"op": "place", "sheet": 1, "building": "relay_tower", "at": {"x": 14, "y": 10}},
	]});
	fx.tools.call("apply_ops", setup).expect("setup");
	let belt = |from: u64, to_port: u64, x: i32| json!({"op": "connect", "layer": "Belt", "from": {"facility": from, "port": 0}, "to": {"facility": 2, "port": to_port}, "path": [{"x": x, "y": 9}]});
	fx.tools
		.call("apply_ops", json!({"ops": [belt(3, 0, 10), belt(4, 1, 11)]}))
		.expect("belts");

	let empty = fx.tools.call("tick_reset", json!({})).expect("reset");
	let slots = |n: u64| json!({"slot": n, "empty": true});
	assert_eq!(
		empty["facilities"]["2"]["storage"],
		json!([slots(1), slots(2), slots(3), slots(4), slots(5), slots(6)])
	);

	let played = fx.tools.call("tick_run", json!({"ticks": 1500})).expect("run");
	assert_eq!(
		played["facilities"]["2"]["storage"],
		json!([
			{"slot": 1, "item": "ferrium_powder", "count": 12},
			{"slot": 2, "item": "hetonite", "count": 12},
			{"slot": 3, "item": "ferrium_powder", "count": 1},
			{"slot": 4, "item": "hetonite", "count": 1},
			{"slot": 5, "item": "ferrium_powder", "count": 1},
			{"slot": 6, "item": "hetonite", "count": 1}
		])
	);
	let summary = fx
		.tools
		.call("tick_state", json!({"summary_only": true}))
		.expect("summary");
	assert_eq!(
		summary["facilities"]["2"]["storage"],
		played["facilities"]["2"]["storage"]
	);
}

#[test]
fn a_batch_can_refer_to_what_its_earlier_ops_created() {
	let fx = fixture();
	let batch = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 30, "h": 20},
		{"op": "place", "sheet": 1, "building": "spawner", "at": {"x": 2, "y": 2}, "ref": "src"},
		{"op": "place", "sheet": 1, "building": "refining_unit", "at": {"x": 2, "y": 6}, "ref": "machine"},
		{"op": "configure", "facility": "src", "settings": {"item": "ferrium_powder"}},
		{"op": "set_source_rate", "facility": "src", "rate": 30},
		{"op": "auto_connect", "from": {"facility": "src", "port": 0}, "to": {"facility": "machine", "port": 0}, "ref": "belt"},
		{"op": "delete", "conduits": ["belt"]},
	]});
	let applied = fx.tools.call("apply_ops", batch).expect("apply");
	assert_eq!(applied["created"]["facilities"], json!([2, 3]));
	assert_eq!(applied["created"]["conduits"], json!([4]));
	assert_eq!(applied["refs"], json!({"src": 2, "machine": 3, "belt": 4}));
	assert_eq!(applied["revision"], 1);

	let sheet = &sheets_of(&fx.tools)["1"];
	assert_eq!(sheet["facilities"]["2"]["settings"]["item"], "ferrium_powder");
	assert_eq!(
		sheet["conduits"],
		json!({}),
		"the ref named the conduit it deleted"
	);
	assert_eq!(
		blueprint(&fx.tools)["blueprint"]["scenario"]["sources"]["2"],
		30.0
	);
}

#[test]
fn apply_ops_rejects_unknown_fields_and_refs() {
	let fx = with_one_facility();
	let unknown = fx
		.tools
		.call(
			"apply_ops",
			json!({"ops": [{"op": "delete", "facilities": [], "bogus": 1}]}),
		)
		.expect_err("unknown field");
	assert_eq!(unknown.kind, "InvalidArguments");
	assert_eq!(unknown.details["op_index"], "0");
	assert!(unknown.message.contains("bogus"), "{}", unknown.message);

	let missing = fx
		.tools
		.call(
			"check_ops",
			json!({"ops": [{"op": "configure", "facility": "missing", "settings": {}}]}),
		)
		.expect_err("unknown ref");
	assert_eq!(missing.kind, "InvalidArguments");
	assert!(missing.message.contains("unknown ref"), "{}", missing.message);
}

#[test]
fn auto_connect_places_the_bridges_and_the_connection_in_one_op() {
	let fx = with_a_crossing();
	let port = |facility: u64| json!({"facility": facility, "port": 0});
	let applied = fx
		.tools
		.call(
			"apply_ops",
			json!({"ops": [{"op": "auto_connect", "from": port(2), "to": port(3)}]}),
		)
		.expect("auto connect");
	assert_eq!(
		applied["created"]["facilities"]
			.as_array()
			.expect("facilities")
			.len(),
		1
	);
	assert_eq!(
		applied["created"]["conduits"].as_array().expect("conduits").len(),
		1
	);
	let blueprint = blueprint(&fx.tools);
	let facilities = blueprint["blueprint"]["sheets"]["1"]["facilities"]
		.as_object()
		.expect("facilities");
	assert!(facilities.values().any(|facility| {
		facility["building"] == "belt_bridge" && facility["at"] == json!({"x": 13, "y": 4})
	}));
}

#[test]
fn overview_reports_the_tile_outside_each_port() {
	let fx = with_one_facility();
	let view = fx
		.tools
		.call("overview", json!({"sheet": 1, "detail": "full"}))
		.expect("overview");
	let port = &view["legend"][0]["ports"][0];
	assert_eq!(port["tile"], json!({"x": 0, "y": 0}));
	assert_eq!(port["outside"], json!({"x": 0, "y": -1}));
}

#[test]
fn overview_and_get_blueprint_crop_to_a_rectangle() {
	let fx = fixture();
	let ops = json!({"ops": [
		{"op": "add_sheet", "name": "main", "w": 20, "h": 20},
		{"op": "place", "sheet": 1, "building": "refining_unit", "at": {"x": 0, "y": 0}},
		{"op": "place", "sheet": 1, "building": "refining_unit", "at": {"x": 15, "y": 15}},
	]});
	fx.tools.call("apply_ops", ops).expect("setup");

	let crop = json!({"sheet": 1, "area": {"x": 0, "y": 0, "w": 4, "h": 4}});
	let mut full = crop.clone();
	full["detail"] = json!("full");
	let overview = fx.tools.call("overview", full).expect("overview");
	assert_eq!(overview["legend"].as_array().expect("legend").len(), 1);
	assert_eq!(overview["area"], json!({"x": 0, "y": 0, "w": 4, "h": 4}));

	let cropped = fx.tools.call("get_blueprint", crop).expect("blueprint crop");
	let facilities = &cropped["blueprint"]["sheets"]["1"]["facilities"];
	assert!(facilities.get("2").is_some());
	assert!(facilities.get("3").is_none());

	let err = fx
		.tools
		.call("get_blueprint", json!({"area": {"x": 0, "y": 0, "w": 4, "h": 4}}))
		.expect_err("area needs a sheet");
	assert_eq!(err.kind, "InvalidArguments");
}

#[test]
fn a_large_view_groups_glyphs_by_building_type() {
	let fx = fixture();
	let mut ops = vec![json!({"op": "add_sheet", "name": "main", "w": 60, "h": 60})];
	for index in 0..63 {
		ops.push(json!({
			"op": "place",
			"sheet": 1,
			"building": "relay_tower",
			"at": {"x": (index % 8) * 4, "y": (index / 8) * 4},
		}));
	}
	fx.tools.call("apply_ops", json!({"ops": ops})).expect("setup");
	let view = fx
		.tools
		.call("overview", json!({"sheet": 1, "detail": "full"}))
		.expect("overview");
	let legend = view["legend"].as_array().expect("legend");
	assert_eq!(legend.len(), 63);
	assert_eq!(legend[0]["glyph"], "A");
	assert_eq!(legend[62]["glyph"], "A");
	assert!(
		view["ascii"]
			.as_str()
			.expect("ascii")
			.contains("glyphs group facilities by building type")
	);
}

#[test]
fn unknown_and_removed_tool_names_are_refused() {
	let fx = fixture();
	for tool in ["nope", "simulate"] {
		let err = fx.tools.call(tool, json!({})).expect_err(tool);
		assert_eq!(err.kind, "UnknownTool", "{tool}");
	}
}

#[test]
fn the_tick_tools_reset_run_and_read_a_compact_state() {
	let fx = with_a_fed_belt();
	let start = fx.tools.call("tick_reset", json!({})).expect("reset");
	assert_eq!(start["tick"], 0);
	assert_eq!(start["seconds"], 0.0);
	assert_eq!(start["conduits"]["6"], json!({"items": 0}));

	let played = fx.tools.call("tick_run", json!({"ticks": 1500})).expect("run");
	assert_eq!(played["tick"], 1500);
	assert_eq!(played["seconds"], 30.0);
	assert_eq!(
		played["facilities"]["2"]["released"],
		json!({"ferrium_powder": 13})
	);
	assert_eq!(played["facilities"]["3"]["stored"], json!({"ferrium_powder": 10}));
	assert_eq!(played["conduits"]["6"]["entered"], json!({"ferrium_powder": 13}));
	assert_eq!(played["conduits"]["6"]["items"], 3);
	assert_eq!(fx.tools.call("tick_state", json!({})).expect("state"), played);
}

#[test]
fn the_tick_tools_need_a_reset_and_apply_a_blueprint_change_in_place() {
	let fx = with_a_fed_belt();
	let no_reset = fx
		.tools
		.call("tick_run", json!({"ticks": 1}))
		.expect_err("no reset");
	assert_eq!(no_reset.kind, "NoTickSimulation");

	let start = fx.tools.call("tick_reset", json!({})).expect("reset");
	assert_eq!(start["tick"], 0);
	let played = fx.tools.call("tick_run", json!({"ticks": 100})).expect("run");
	assert_eq!(played["tick"], 100);

	let rate = json!({"ops": [{"op": "set_source_rate", "facility": 2, "rate": 30}]});
	fx.tools.call("apply_ops", rate).expect("change the rate");
	let edited = fx
		.tools
		.call("tick_state", json!({}))
		.expect("state after the edit");
	assert_eq!(edited["tick"], 100, "an edit keeps the run's tick");

	let more = fx.tools.call("tick_run", json!({"ticks": 50})).expect("run on");
	assert_eq!(more["tick"], 150);
}

#[test]
fn a_ui_edit_between_two_tick_runs_reaches_the_simulation() {
	let fx = with_a_fed_belt();
	fx.tools.call("tick_reset", json!({})).expect("reset");
	let before = fx.tools.call("tick_run", json!({"ticks": 400})).expect("run");

	let stop: protogrid_core::Op = serde_json::from_value(json!(
		{"op": "set_supply", "item": "ferrium_powder", "rate": 0}
	))
	.expect("op");
	fx.shared.lock().call(Origin::User, stop).expect("ui edit");
	let after = fx.tools.call("tick_run", json!({"ticks": 400})).expect("run on");

	assert_eq!(after["tick"], 800);
	let supplied = |state: &Value| state["depots"]["1"]["supplied"]["ferrium_powder"].clone();
	assert_eq!(supplied(&before), json!(2.133333333333342));
	assert_eq!(
		supplied(&after),
		json!(2.133333333333342),
		"the supply the UI stopped supplied nothing more"
	);
}

#[test]
fn tick_run_refuses_a_bad_length() {
	let fx = with_a_fed_belt();
	fx.tools.call("tick_reset", json!({})).expect("reset");
	for args in [json!({"ticks": 1, "seconds": 1.0}), json!({})] {
		let err = fx.tools.call("tick_run", args).expect_err("bad length");
		assert_eq!(err.kind, "InvalidArguments");
	}
}

#[test]
fn tick_run_takes_seconds_and_a_facility_summary() {
	let fx = with_a_fed_belt();
	fx.tools.call("tick_reset", json!({})).expect("reset");
	let played = fx
		.tools
		.call(
			"tick_run",
			json!({"seconds": 2.0, "facilities": [2], "summary_only": true}),
		)
		.expect("run");
	assert_eq!(played["tick"], 100);
	assert_eq!(played["seconds"], 2.0);
	assert!(played.get("conduits").is_none(), "a summary drops the conduits");
	assert!(played["facilities"].get("2").is_some());
	assert!(played["facilities"].get("3").is_none());
}

/// The fed belt on sheet 1 plus a second sheet 7 holding one furnace, facility 8.
fn with_a_second_sheet() -> Fixture {
	let fx = with_a_fed_belt();
	let more = json!({"ops": [{"op": "add_sheet", "name": "side", "w": 10, "h": 10}, place(7, 0, 0)]});
	fx.tools.call("apply_ops", more).expect("second sheet");
	fx
}

#[test]
fn tick_reset_and_run_scope_the_report_to_one_sheet() {
	let fx = with_a_second_sheet();
	let start = fx.tools.call("tick_reset", json!({"sheet": 7})).expect("reset");
	assert_eq!(start["facilities"], json!({"8": {"status": "unpowered"}}));
	assert_eq!(start["depots"], json!({"7": {}}));
	assert_eq!(start.get("conduits"), Some(&json!({})));

	let played = fx
		.tools
		.call("tick_run", json!({"ticks": 1500, "sheet": 1}))
		.expect("run");
	let ids = |key: &str| {
		played[key]
			.as_object()
			.map(|map| map.keys().cloned().collect::<Vec<_>>())
	};
	assert_eq!(
		ids("facilities"),
		Some(vec!["2".into(), "3".into(), "4".into(), "5".into()])
	);
	assert_eq!(ids("conduits"), Some(vec!["6".into()]));
	assert_eq!(ids("depots"), Some(vec!["1".into()]));

	let unknown = fx
		.tools
		.call("tick_run", json!({"ticks": 1, "sheet": 99}))
		.expect_err("unknown sheet");
	assert_eq!(unknown.kind, "UnknownSheet");
}

#[test]
fn a_summary_adds_a_compact_summary_per_sheet() {
	let fx = with_a_second_sheet();
	fx.tools.call("tick_reset", json!({})).expect("reset");
	let played = fx
		.tools
		.call("tick_run", json!({"ticks": 1500, "summary_only": true}))
		.expect("run");
	assert_eq!(
		played["sheets"],
		json!({
			"1": {
				"statuses": {"idle": 2, "running": 2},
				"stock": {"cuprium_ore": 500, "ferrium_ore": 500, "originium_ore": 500, "amethyst_ore": 500, "ferrium_powder": 5},
			},
			"7": {
				"statuses": {"unpowered": 1},
				"stock": {"cuprium_ore": 500, "ferrium_ore": 500, "originium_ore": 500, "amethyst_ore": 500, "ferrium_powder": 8},
			},
		})
	);
}

#[test]
fn a_summary_counts_statuses_by_name_and_keeps_only_whole_stock() {
	let fx = with_a_second_sheet();
	fx.tools.call("tick_reset", json!({})).expect("reset");
	// At tick 500 a facility on sheet 1 is starved (a status with fields); its iron powder is under one.
	let played = fx
		.tools
		.call("tick_run", json!({"ticks": 500, "summary_only": true}))
		.expect("run");
	assert_eq!(
		played["sheets"]["1"],
		json!({
			"statuses": {"idle": 2, "running": 1, "starved": 1},
			"stock": {"cuprium_ore": 166, "ferrium_ore": 166, "originium_ore": 166, "amethyst_ore": 166},
		})
	);
}

#[test]
fn tick_reset_with_a_summary_reports_only_the_chosen_sheet() {
	let fx = with_a_second_sheet();
	let start = fx
		.tools
		.call("tick_reset", json!({"sheet": 7, "summary_only": true}))
		.expect("reset");
	assert_eq!(
		start,
		json!({
			"tick": 0,
			"seconds": 0.0,
			"seed": 0x9E37_79B9_7F4A_7C15_u64,
			"facilities": {"8": {"status": "unpowered"}},
			"depots": {"7": {}},
			"sheets": {"7": {"statuses": {"unpowered": 1}}},
		})
	);
}

#[test]
fn apply_ops_duplicates_a_sheet_copies_an_area_and_moves_a_facility() {
	let fx = with_one_facility();
	let ops = json!({"ops": [
		{"op": "duplicate_sheet", "sheet": 1, "name": "copy"},
		{"op": "copy_area", "from_sheet": 1, "area": {"min": {"x": 0, "y": 0}, "w": 5, "h": 5}, "to_sheet": 3, "dx": 10, "dy": 3},
		{"op": "move_to", "facility": 2, "at": {"x": 6, "y": 6}, "rotation": 90},
	]});
	let applied = fx.tools.call("apply_ops", ops).expect("apply");
	assert_eq!(applied["created"]["sheets"], json!([3]));
	assert_eq!(applied["created"]["facilities"], json!([4, 5]));
	assert_eq!(applied["refs"], json!({}));

	let sheets = sheets_of(&fx.tools);
	let facility =
		|at: Value, rotation: u32| json!({"building": "refining_unit", "at": at, "rotation": rotation});
	assert_eq!(
		sheets["1"]["facilities"]["2"],
		facility(json!({"x": 6, "y": 6}), 90)
	);
	assert_eq!(sheets["3"]["name"], "copy");
	assert_eq!(
		sheets["3"]["facilities"]["4"],
		facility(json!({"x": 0, "y": 0}), 0)
	);
	assert_eq!(
		sheets["3"]["facilities"]["5"],
		facility(json!({"x": 10, "y": 3}), 0)
	);
}

#[test]
fn a_duplicated_sheet_can_be_named_by_ref_in_the_same_batch() {
	let fx = with_one_facility();
	let ops = json!({"ops": [
		{"op": "duplicate_sheet", "sheet": 1, "name": "copy", "ref": "copy"},
		{"op": "rename_sheet", "sheet": "copy", "name": "renamed"},
	]});
	let applied = fx.tools.call("apply_ops", ops).expect("apply");
	assert_eq!(applied["created"]["sheets"], json!([3]));
	assert_eq!(applied["refs"], json!({"copy": 3}));
	assert_eq!(sheets_of(&fx.tools)["3"]["name"], "renamed");
}

#[test]
fn get_connections_lists_the_paths_attached_to_a_facility() {
	let fx = with_a_fed_belt();
	let connections = fx
		.tools
		.call("get_connections", json!({"facility": 2}))
		.expect("connections");
	let conduits = connections["conduits"].as_array().expect("conduits");
	assert_eq!(conduits.len(), 1);
	assert_eq!(conduits[0]["conduit"], 6);
	assert_eq!(conduits[0]["from"], json!({"facility": 2, "port": 0}));
	assert!(
		conduits[0]["path"]
			.as_array()
			.is_some_and(|path| !path.is_empty())
	);

	let unknown = fx
		.tools
		.call("get_connections", json!({"facility": 99}))
		.expect_err("unknown facility");
	assert_eq!(unknown.kind, "UnknownFacility");
}

#[test]
fn tick_run_accepts_up_to_seven_game_days_and_rejects_more() {
	let fx = with_a_fed_belt();
	let rejected = |args: Value| {
		let err = fx.tools.call("tick_run", args).expect_err("over seven days");
		(err.kind, err.message)
	};
	let over = (
		"InvalidArguments".to_owned(),
		"ticks must be 1 to 30240000".to_owned(),
	);
	assert_eq!(rejected(json!({"ticks": 30_240_001})), over);
	assert_eq!(rejected(json!({"seconds": 604_800.02})), over);

	// Seven days pass validation; only the missing reset stops it, so the test plays nothing.
	for args in [json!({"ticks": 30_240_000}), json!({"seconds": 604_800})] {
		let err = fx.tools.call("tick_run", args).expect_err("no reset");
		assert_eq!(err.kind, "NoTickSimulation");
	}
}

#[test]
fn a_run_longer_than_one_chunk_plays_every_tick() {
	let fx = with_a_fed_belt();
	fx.tools.call("tick_reset", json!({})).expect("reset");
	let played = fx
		.tools
		.call("tick_run", json!({"ticks": 50_001, "summary_only": true}))
		.expect("run");
	assert_eq!(played["tick"], 50_001);
}

#[test]
fn tick_reset_takes_a_seed_and_reports_it_in_every_tick_answer() {
	let fx = with_a_fed_belt();
	let default = fx.tools.call("tick_reset", json!({})).expect("reset");
	assert_eq!(default["seed"], 0x9E37_79B9_7F4A_7C15_u64);

	let first = fx.tools.call("tick_reset", json!({"seed": 42})).expect("reset");
	assert_eq!(first["seed"], 42);
	let played = fx.tools.call("tick_run", json!({"ticks": 1500})).expect("run");
	assert_eq!(played["seed"], 42);

	let again = fx.tools.call("tick_reset", json!({"seed": 42})).expect("reset");
	assert_eq!(again, first);
	let replayed = fx.tools.call("tick_run", json!({"ticks": 1500})).expect("run");
	assert_eq!(replayed, played);
	assert_eq!(fx.tools.call("tick_state", json!({})).expect("state")["seed"], 42);
}

#[test]
fn tick_reset_random_draws_a_fresh_seed_a_json_number_carries_exactly() {
	let fx = with_a_fed_belt();
	let seeds: Vec<u64> = (0..2)
		.map(|_| {
			let reset = fx
				.tools
				.call("tick_reset", json!({"seed": "random"}))
				.expect("reset");
			reset["seed"].as_u64().expect("an integer seed")
		})
		.collect();
	assert_ne!(seeds[0], seeds[1]);
	assert!(seeds.iter().all(|seed| *seed < 1 << 53));

	let err = fx
		.tools
		.call("tick_reset", json!({"seed": "tomorrow"}))
		.expect_err("not a seed");
	assert_eq!(err.kind, "InvalidArguments");
}
