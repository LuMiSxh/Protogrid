// SPDX-License-Identifier: MPL-2.0
use super::*;

fn id(item: &str) -> ItemId {
	ItemId(item.to_owned())
}

#[test]
fn the_prompt_names_target_rate_inputs_and_sheet() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let all = Form::new(Some(id("item_iron_nugget")), "7.5", false, BTreeSet::new());
	assert_eq!(
		prompt(&all, &catalog, SheetId(3), "Main").as_deref(),
		Some(
			"Build 7.5 Ferrium per minute on sheet \"Main\" (sheet 3) in protogrid. \
			 Draw on the base materials (inputs: \"all_base\"). \
			 Call plan_production with targets [{\"item\": \"item_iron_nugget\", \"per_minute\": 7.5}] and those inputs, \
			 then place and connect the machines on that sheet with check_ops and apply_ops, \
			 and finish with analyze to confirm it has no warnings."
		)
	);
	let only = Form::new(
		Some(id("item_iron_nugget")),
		"60",
		true,
		[id("item_iron_ore")].into(),
	);
	let prompt = prompt(&only, &catalog, SheetId(1), "A").expect("target and rate are set");
	assert!(prompt.contains("only these items (inputs: [\"item_iron_ore\"])"));
}

fn step(recipe: &str, inputs: &[&str], outputs: &[&str]) -> PlanStep {
	let rates = |items: &[&str]| items.iter().map(|item| (id(item), 30.0)).collect();
	PlanStep {
		recipe: protogrid_core::catalog::RecipeId(recipe.to_owned()),
		building: protogrid_core::catalog::BuildingId("grinder_1".to_owned()),
		runs_per_minute: 1.0,
		inputs: rates(inputs),
		outputs: rates(outputs),
		machines: 1.0,
		machines_rounded_up: 1,
	}
}

#[test]
fn the_tree_puts_feeders_one_level_down_and_shows_a_shared_step_once() {
	let plan = Plan {
		steps: vec![
			step("top", &["mid", "side"], &["top"]),
			step("mid", &["ore", "side"], &["mid"]),
			step("side", &["ore"], &["side"]),
		],
		raw_inputs: [(id("ore"), 90.0)].into(),
		..Plan::default()
	};
	let target = id("top");
	let shape: Vec<(usize, &str)> = tree(&plan, &target)
		.iter()
		.map(|node| match node {
			Node::Machine { depth, item, .. } => (*depth, item.0.as_str()),
			Node::Shared { depth, item } => (*depth, item.0.as_str()),
			Node::Raw { depth, item, .. } => (*depth, item.0.as_str()),
		})
		.collect();
	assert_eq!(
		shape,
		[
			(0, "top"),
			(1, "mid"),
			(2, "ore"),
			(2, "side"),
			(3, "ore"),
			(1, "side")
		]
	);
}

#[test]
fn item_search_leaves_out_items_the_sprite_set_cannot_draw() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let sprites = Sprites::silent(&catalog);
	let ids = |query: &str| -> Vec<String> {
		matching_items(&catalog, &sprites, query)
			.iter()
			.map(|def| def.id.0.clone())
			.collect()
	};
	assert_eq!(ids("fertilize"), Vec::<String>::new());
	assert_eq!(
		ids("xiranite"),
		[
			"item_fbottle_glass_xiranite_lowpoly",
			"item_fbottle_glass_xiranite_enr",
			"item_fbottle_glass_xiranite",
			"item_fbottle_glass_xiranite_poly",
			"item_muck_xiranite_1",
			"item_fbottle_glassenr_xiranite_lowpoly",
		]
	);
}

#[test]
fn no_prompt_without_a_target_or_a_valid_rate() {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	let none = Form::new(None, "60", false, BTreeSet::new());
	let zero = Form::new(Some(id("item_iron_nugget")), "0", false, BTreeSet::new());
	assert_eq!(prompt(&none, &catalog, SheetId(1), "A"), None);
	assert_eq!(prompt(&zero, &catalog, SheetId(1), "A"), None);
}
