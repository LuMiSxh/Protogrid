// SPDX-License-Identifier: MPL-2.0
//! The card header: the strip with the recipe and item buttons and the variant chips.

use super::*;

/// The compact row: type, recipe, item of a control port, rotate, delete and the expand toggle.
pub(super) fn strip(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites, expanded: bool) -> El {
	let mut strip = row().key("toolbar-strip").h(HEIGHT).px(6.0).gap(4.0).center_y();
	strip = strip.child(ui::label(bar.kind.clone()));
	if !bar.variants.is_empty() {
		strip = bar
			.variants
			.iter()
			.fold(strip, |strip, variant| strip.child(variant_chip(bar, variant)));
	}
	if !bar.recipes.is_empty() {
		strip = strip.child(recipe_button(bar, catalog, sprites));
	}
	if bar.hosted_recipes() < usize::from(bar.max_recipes) && !bar.recipes.is_empty() {
		strip = strip.child(
			ui::chip("toolbar-add-recipe", "+", false).on_press(|s: &mut State| {
				s.editor.handle(Event::Command(Command::OpenExtraRecipePicker));
			}),
		);
	}
	if let Some(control) = &bar.control {
		strip = strip.child(item_button(control));
	}
	strip
		.child(ui::spacer())
		.child(ui::button("toolbar-rotate", "Rotate").on_press(|s: &mut State| {
			s.editor.handle(Event::Command(Command::Rotate));
		}))
		.child(
			ui::button_danger("toolbar-delete", "Delete").on_press(|s: &mut State| {
				s.editor.handle(Event::Command(Command::Delete));
			}),
		)
		.child(
			ui::toggle("toolbar-expand", "Details", expanded)
				.on_press(|s: &mut State| s.expanded = !s.expanded),
		)
}

/// One chip per variant of the facility; the placed one is lit.
fn variant_chip(bar: &Toolbar, variant: &Variant) -> El {
	let (facility, target) = (bar.facility, variant.building.clone());
	ui::chip(
		&format!("toolbar-variant-{}", variant.building.0),
		&variant.label,
		variant.building == bar.building,
	)
	.on_press(move |s: &mut State| {
		s.editor.handle(Event::Command(Command::SetVariant {
			facility,
			building: target.clone(),
		}));
	})
}

/// The recipe slot: what the recipe makes, or a prompt to pick one.
fn recipe_button(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites) -> El {
	let made = bar.recipe.as_ref().and_then(|id| catalog.recipe(id));
	let button = row()
		.key("toolbar-recipe")
		.h(24.0)
		.px(8.0)
		.gap(6.0)
		.center_y()
		.fill(colors().field)
		.hover_fill(colors().raised);
	let button = match made {
		Some(recipe) => button
			.children(
				recipe
					.outputs
					.first()
					.map(|stack| ui::icon(sprites, Icon::Item(&stack.item))),
			)
			.child(ui::label(recipes::output_name(catalog, recipe))),
		None => button.child(ui::dim("Recipe")),
	};
	button.on_press(|s: &mut State| {
		s.editor.handle(Event::Command(Command::OpenRecipePicker));
	})
}

fn item_button(control: &Control) -> El {
	let unset = if control.is_source() { "Item" } else { "Any item" };
	let name = control.item_name.as_deref().unwrap_or(unset);
	ui::button("toolbar-item", name).on_press_tx(|s: &mut State, tx: &mut Tx| {
		s.item_query = TextEdit::new("");
		s.editor.handle(Event::Command(Command::OpenItemPicker));
		tx.focus_when_shown("toolbar-item-search", false);
	})
}
