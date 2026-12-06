// SPDX-License-Identifier: MPL-2.0
//! The recipe and item pickers.

use super::*;

use super::rates::el_bar;

/// The recipes of the facility, and a row that clears the recipe.
pub(super) fn recipe_picker(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites, list_h: f32) -> El {
	let facility = bar.facility;
	let rows = bar
		.recipes
		.iter()
		.filter_map(|id| catalog.recipe(id))
		.map(|recipe| {
			let id = recipe.id.clone();
			let selected = if bar.recipe_picker_extra {
				bar.extra_recipes.contains(&recipe.id)
			} else {
				bar.recipe.as_ref() == Some(&recipe.id)
			};
			let extra = bar.recipe_picker_extra;
			picker_row(
				&format!("toolbar-recipe-{}", recipe.id.0),
				recipe_row(catalog, sprites, recipe),
				selected,
			)
			.on_press(move |s: &mut State| {
				if extra {
					add_recipe(s, facility, id.clone());
				} else {
					set_recipe(s, facility, Some(id.clone()));
				}
			})
		});
	let clear = (!bar.recipe_picker_extra).then(|| {
		picker_row("toolbar-recipe-none", ui::label("None"), bar.recipe.is_none())
			.on_press(move |s: &mut State| set_recipe(s, facility, None))
	});
	col()
		.key("toolbar-recipe-picker")
		.child(ui::separator())
		.child(ui::matte(ui::radius::SM).child(ui::scroll_list(col().children(clear).children(rows), list_h)))
}

fn add_recipe(s: &mut State, facility: FacilityId, recipe: RecipeId) {
	s.editor
		.handle(Event::Command(Command::AddRecipe { facility, recipe }));
}

fn set_recipe(s: &mut State, facility: FacilityId, recipe: Option<RecipeId>) {
	s.editor
		.handle(Event::Command(Command::SetRecipe { facility, recipe }));
}

/// A recipe as a picker row: what it makes of what, its time at the right, and the gas it needs.
fn recipe_row(catalog: &Catalog, sprites: &Sprites, recipe: &RecipeDef) -> El {
	col()
		.gap(2.0)
		.child(
			row()
				.gap(8.0)
				.center_y()
				.child(recipes::flow(catalog, sprites, recipe).grow(1.0))
				.child(ui::number(format!("{}s", recipe.duration_seconds))),
		)
		.children(recipes::environment(catalog, sprites, recipe))
}

/// A row of a list in the card; the selected one gets an accent bar and tint at its edge.
pub(super) fn picker_row(key: &str, content: El, selected: bool) -> El {
	let c = colors();
	row()
		.key(key)
		.min_h(24.0)
		.gap(8.0)
		.center_y()
		.radius(ui::radius::SM)
		.fill(if selected {
			c.accent.alpha(0.10)
		} else {
			c.field.alpha(0.55)
		})
		.hover_fill(c.raised)
		.child(el_bar(selected))
		.child(content.grow(1.0).py(3.0).pr(8.0))
}

/// The search field over an item list.
pub(super) fn item_search(query: &TextEdit, placeholder: &str) -> El {
	ui::framed(
		ui::input(query, "toolbar-item-search", placeholder, placeholder)
			.on_edit(|s: &mut State| &mut s.item_query),
	)
}

/// Whether `name` matches the search `query`, ignoring case.
fn matches_query(name: &str, query: &str) -> bool {
	name.to_lowercase().contains(&query.trim().to_lowercase())
}

/// The choices that match `query`, grouped by item kind, and a row that clears the choice while the
/// search is empty.
pub(super) fn item_list(
	items: &[(ItemId, String)],
	chosen: Option<&ItemId>,
	clear: &str,
	query: &TextEdit,
	catalog: &Catalog,
	sprites: &Sprites,
	list_h: f32,
) -> El {
	let matching: Vec<&(ItemId, String)> = items
		.iter()
		.filter(|(id, name)| sprites.has_item_icon(&id.0) && matches_query(name, &query.text))
		.collect();
	let kinds = recipes::item_kinds(matching.iter().map(|(id, _)| id), catalog);
	let grouped = kinds.len() > 1;
	let mut list = col().key("toolbar-item-list");
	if query.text.trim().is_empty() {
		list = list.child(item_choice(None, clear, chosen.is_none(), sprites));
	}
	if grouped {
		for kind in kinds {
			let mut rows = matching
				.iter()
				.filter(|(id, _)| catalog.item(id).is_some_and(|def| def.kind == kind))
				.peekable();
			if rows.peek().is_none() {
				continue;
			}
			list = list.child(ui::dim(recipes::kind_name(kind)).pl(6.0).py(2.0));
			for &(id, name) in rows.by_ref() {
				let selected = chosen == Some(id);
				list = list.child(item_choice(Some(id), name, selected, sprites));
			}
		}
	} else {
		for (id, name) in matching {
			let selected = chosen == Some(id);
			list = list.child(item_choice(Some(id), name, selected, sprites));
		}
	}
	ui::matte(ui::radius::SM).child(ui::scroll_list(list, list_h))
}

/// One picker row: the item's icon and name, pressing it choosing that item; `None` is the clear
/// row, which sends no item.
fn item_choice(item: Option<&ItemId>, name: &str, selected: bool, sprites: &Sprites) -> El {
	let icon = item.map(|id| ui::icon(sprites, Icon::Item(id)));
	let key = format!(
		"toolbar-item-{}",
		item.map_or("any".to_owned(), |id| id.0.clone())
	);
	let picked = item.cloned();
	picker_row(
		&key,
		row().gap(8.0).center_y().children(icon).child(ui::label(name)),
		selected,
	)
	.on_press(move |s: &mut State| {
		s.editor
			.handle(Event::Command(Command::ChoosePickerItem { item: picked.clone() }));
	})
}
