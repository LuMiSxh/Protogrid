// SPDX-License-Identifier: MPL-2.0
//! The Recipes window: a search over recipes by item, recipe or building, with a pin that keeps a
//! recipe on the canvas as a small card until it is closed. Recipes read as "[icon] 5x Name ->
//! [icon] 1x Name", with names and never ids; the display names of items and buildings live here.

use protogrid_core::catalog::{BuildingId, Catalog, ItemId, ItemKind, ItemStack, RecipeDef, RecipeId};
use rune::{El, ScrollSpec, TextEdit, col, el, row};

use crate::app::State;
use crate::sprites::Sprites;
use crate::ui::{self, Icon, colors};

/// The most recipes listed for a query.
const LISTED: usize = 40;
const CARD_W: f32 = 280.0;
/// Where pinned cards stack: beside the palette, under the top bar.
const CARDS_AT: (f32, f32) = (288.0, 56.0);

/// The recipe search field and the recipes pinned over the canvas, oldest first.
pub struct Browser {
	pub(crate) query: TextEdit,
	pub(crate) pinned: Vec<RecipeId>,
}

impl Default for Browser {
	fn default() -> Browser {
		Browser {
			query: TextEdit::new(""),
			pinned: Vec::new(),
		}
	}
}

impl Browser {
	/// Pins `recipe`, or unpins it when it is pinned already.
	pub(crate) fn toggle_pin(&mut self, recipe: &RecipeId) {
		match self.pinned.iter().position(|pinned| pinned == recipe) {
			Some(at) => {
				self.pinned.remove(at);
			}
			None => self.pinned.push(recipe.clone()),
		}
	}
}

/// Recipes whose id, building name or any item name contains every word of `query` (any case), by id.
pub fn search<'a>(catalog: &'a Catalog, query: &str) -> Vec<&'a RecipeDef> {
	let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
	catalog
		.recipes
		.values()
		.filter(|recipe| {
			let haystack = haystack(catalog, recipe);
			words.iter().all(|word| haystack.contains(word))
		})
		.collect()
}

fn haystack(catalog: &Catalog, recipe: &RecipeDef) -> String {
	let building = catalog
		.building(&recipe.building)
		.map_or("", |def| def.name.as_str());
	format!(
		"{} {building} {} {}",
		recipe.id.0,
		stacks(catalog, &recipe.inputs),
		stacks(catalog, &recipe.outputs)
	)
	.to_lowercase()
}

fn stacks(catalog: &Catalog, stacks: &[ItemStack]) -> String {
	let parts: Vec<String> = stacks
		.iter()
		.map(|stack| {
			let name = catalog
				.item(&stack.item)
				.map_or(stack.item.0.as_str(), |def| def.name.as_str());
			format!("{}x {name}", stack.count)
		})
		.collect();
	parts.join(" + ")
}

/// The name of `item`, or its id when the catalog has no name for it.
pub(crate) fn item_name<'a>(catalog: &'a Catalog, item: &'a ItemId) -> &'a str {
	catalog
		.item(item)
		.map_or(item.0.as_str(), |def| def.name.as_str())
}

pub(crate) fn building_name<'a>(catalog: &'a Catalog, building: &'a BuildingId) -> &'a str {
	catalog
		.building(building)
		.map_or(building.0.as_str(), |def| def.name.as_str())
}

/// The order pickers list item kinds in: solids, then liquids, then gases.
pub(crate) const ITEM_KINDS: [ItemKind; 3] = [ItemKind::Solid, ItemKind::Liquid, ItemKind::Gas];

/// The kinds among `items`, in [`ITEM_KINDS`] order.
pub(crate) fn item_kinds<'a>(
	items: impl IntoIterator<Item = &'a ItemId> + Clone,
	catalog: &Catalog,
) -> Vec<ItemKind> {
	ITEM_KINDS
		.into_iter()
		.filter(|kind| {
			items
				.clone()
				.into_iter()
				.any(|id| catalog.item(id).is_some_and(|def| def.kind == *kind))
		})
		.collect()
}

/// The plural heading of an item kind in a picker.
pub(crate) fn kind_name(kind: ItemKind) -> &'static str {
	match kind {
		ItemKind::Solid => "Solids",
		ItemKind::Liquid => "Liquids",
		ItemKind::Gas => "Gases",
	}
}

/// Where `kind` sorts among [`ITEM_KINDS`].
pub(crate) fn kind_rank(kind: ItemKind) -> usize {
	ITEM_KINDS
		.iter()
		.position(|&other| other == kind)
		.unwrap_or(ITEM_KINDS.len())
}

/// What a recipe makes, by item name, such as "Xiranite" or "Fitting + Part".
pub(crate) fn output_name(catalog: &Catalog, recipe: &RecipeDef) -> String {
	let names: Vec<&str> = recipe
		.outputs
		.iter()
		.map(|stack| item_name(catalog, &stack.item))
		.collect();
	names.join(" + ")
}

/// A recipe in words: "5x Proto Xiran-Cuprium -> 1x Proto Xiran-Cuprium Part".
pub(crate) fn title(catalog: &Catalog, recipe: &RecipeDef) -> String {
	format!(
		"{} -> {}",
		stacks(catalog, &recipe.inputs),
		stacks(catalog, &recipe.outputs)
	)
}

/// "[icon] 5x Name" for one stack of items.
fn stack(catalog: &Catalog, sprites: &Sprites, stack: &ItemStack) -> El {
	row()
		.gap(4.0)
		.center_y()
		.child(ui::icon(sprites, Icon::Item(&stack.item)))
		.child(ui::number(format!("{}x", stack.count)))
		.child(ui::label(item_name(catalog, &stack.item).to_owned()))
}

fn side(catalog: &Catalog, sprites: &Sprites, items: &[ItemStack]) -> El {
	items
		.iter()
		.enumerate()
		.fold(row().gap(6.0).center_y().flex_wrap(), |side, (at, item)| {
			let side = if at > 0 { side.child(ui::dim("+")) } else { side };
			side.child(stack(catalog, sprites, item))
		})
}

/// What a recipe takes and makes: "[icon] 5x Name -> [icon] 1x Name".
pub(crate) fn flow(catalog: &Catalog, sprites: &Sprites, recipe: &RecipeDef) -> El {
	row()
		.gap(8.0)
		.center_y()
		.flex_wrap()
		.child(side(catalog, sprites, &recipe.inputs))
		.child(ui::dim("→"))
		.child(side(catalog, sprites, &recipe.outputs))
}

/// The gas environment a recipe needs, when it needs one.
pub(crate) fn environment(catalog: &Catalog, sprites: &Sprites, recipe: &RecipeDef) -> Option<El> {
	let gas = recipe.required_environment.as_ref()?;
	Some(
		row()
			.gap(4.0)
			.center_y()
			.child(ui::icon(sprites, Icon::Item(gas)))
			.child(ui::dim(format!("Needs {} environment", item_name(catalog, gas))).color(ui::gas_cover())),
	)
}

/// The building and the time of a recipe, pushed to the right.
pub(crate) fn meta(catalog: &Catalog, sprites: &Sprites, recipe: &RecipeDef) -> El {
	row()
		.gap(8.0)
		.center_y()
		.child(ui::spacer())
		.child(ui::icon(sprites, Icon::Building(&recipe.building)))
		.child(ui::dim(building_name(catalog, &recipe.building).to_owned()))
		.child(
			rune::text(format!("{}s", recipe.duration_seconds))
				.font(ui::NUMBER)
				.color(colors().dim),
		)
}

/// The window: the search field, then a row per matching recipe with its pin button.
pub fn view(s: &State) -> El {
	let catalog = s.editor.catalog();
	let field = ui::framed(
		ui::input(
			&s.shell.recipes.query,
			"recipes-search",
			"Search recipes",
			"Search items, recipes or buildings",
		)
		.on_edit(|s: &mut State| &mut s.shell.recipes.query),
	);
	let list = search(catalog, &s.shell.recipes.query.text)
		.into_iter()
		.take(LISTED)
		.fold(col().key("recipes-tab"), |list, recipe| {
			list.child(entry(s, recipe))
		});
	col()
		.gap(8.0)
		.grow(1.0)
		.min_h(0.0)
		.child(field)
		.child(ui::scrollbar(
			list.scroll(ScrollSpec::default()).shrink().min_h(0.0),
		))
}

fn entry(s: &State, recipe: &RecipeDef) -> El {
	let catalog = s.editor.catalog();
	let pinned = s.shell.recipes.pinned.contains(&recipe.id);
	let id = recipe.id.clone();
	col()
		.key(format!("recipe-row-{}", recipe.id.0))
		.padding(8.0)
		.gap(4.0)
		.hover_fill(colors().raised)
		.label(title(catalog, recipe))
		.child(flow(catalog, &s.sprites, recipe))
		.children(environment(catalog, &s.sprites, recipe))
		.child(
			meta(catalog, &s.sprites, recipe).child(
				ui::toggle(
					&format!("recipe-pin-{}", recipe.id.0),
					if pinned { "Pinned" } else { "Pin" },
					pinned,
				)
				.on_press(move |s: &mut State| s.shell.recipes.toggle_pin(&id)),
			),
		)
}

/// The pinned recipes as cards stacked at the top left of the canvas; empty without pins.
pub fn pins(s: &State) -> El {
	let catalog = s.editor.catalog();
	let cards = s
		.shell
		.recipes
		.pinned
		.iter()
		.filter_map(|id| catalog.recipe(id))
		.fold(
			col()
				.key("pins")
				.absolute(CARDS_AT.0, CARDS_AT.1)
				.w(CARD_W)
				.gap(6.0),
			|stack, recipe| {
				let id = recipe.id.clone();
				stack.child(
					ui::glass(ui::radius::MD)
						.key(format!("pin-{}", recipe.id.0))
						.padding(8.0)
						.gap(4.0)
						.transition(ui::presence())
						.child(
							row()
								.gap(8.0)
								.child(flow(catalog, &s.sprites, recipe).grow(1.0))
								.child(
									ui::button(&format!("pin-close-{}", recipe.id.0), "×")
										.on_press(move |s: &mut State| s.shell.recipes.toggle_pin(&id)),
								),
						)
						.children(environment(catalog, &s.sprites, recipe))
						.child(meta(catalog, &s.sprites, recipe)),
				)
			},
		);
	if s.shell.recipes.pinned.is_empty() {
		el()
	} else {
		cards
	}
}

#[cfg(test)]
mod tests;
