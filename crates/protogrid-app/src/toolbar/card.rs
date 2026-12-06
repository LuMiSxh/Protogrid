// SPDX-License-Identifier: MPL-2.0
//! The toolbar card and picker drawing, in world units so it follows the facility.

use super::*;

/// The card for the facility, placed in world units but scaled back by the camera's `scale` so it keeps
/// its size on screen. `expanded` adds the details.
/// `reserved_top` is the top of the free pane area: the card, when it floats above its facility, keeps
/// below it. Simulate mode raises it to clear the tick controls.
pub fn view(
	bar: &Toolbar,
	catalog: &Catalog,
	sprites: &Sprites,
	camera: Camera,
	expanded: bool,
	query: &TextEdit,
	reserved_top: f32,
) -> El {
	let mut card = ui::glass(ui::radius::MD)
		.key("toolbar")
		.w(WIDTH)
		.transition(ui::presence())
		.child(strip(bar, catalog, sprites, expanded));
	if let Some(storage) = &bar.storage {
		card = card.child(storage_row(bar.facility, storage));
	}
	if let Some(outlets) = bar.outlets.as_ref().filter(|outlets| !outlets.ports.is_empty()) {
		card = card
			.child(ui::separator())
			.child(outlet_rows(bar.facility, outlets, sprites));
	}
	if let Some(card_sim) = &bar.sim {
		card = card
			.child(ui::separator())
			.child(sim_section(bar.facility, card_sim, catalog));
	}
	if let Some(control) = bar.control.as_ref().filter(|control| !control.is_source()) {
		card = card.child(limits(bar.facility, control));
	}
	if let Some(environment) = &bar.environment {
		card = card
			.child(ui::separator())
			.child(
				col()
					.padding(8.0)
					.child(environment_row(bar.facility, environment, catalog)),
			);
	}
	if let Some(formation) = &bar.formation {
		let body = formation.slots.iter().fold(
			col().key("toolbar-formation").padding(8.0).gap(4.0),
			|body, slot| {
				let body = body.child(formation_row(bar.facility, slot));
				if slot.picker_open {
					body.child(formation_picker(bar.facility, slot))
				} else {
					body
				}
			},
		);
		card = card.child(ui::separator()).child(body);
	}
	let list_h = fitted_list_height(bar, list_height(bar, expanded), catalog, sprites);
	if bar.recipe_picker_open {
		card = card.child(recipe_picker(bar, catalog, sprites, list_h));
	}
	if let Some(control) = bar.control.as_ref().filter(|control| control.item_picker_open) {
		let clear = if control.is_source() { "None" } else { "Any" };
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search items"))
			.child(item_list(
				&control.items,
				control.settings.item.as_ref(),
				clear,
				query,
				catalog,
				sprites,
				list_h,
			));
	}
	if let Some(outlets) = &bar.outlets
		&& let Some(open) = bar.open_outlet()
	{
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search items"))
			.child(item_list(
				&outlets.items,
				open.item.as_ref(),
				"Auto",
				query,
				catalog,
				sprites,
				list_h,
			));
	}
	if let Some(sim) = &bar.sim
		&& let Some(prime) = sim.prime.as_ref().filter(|prime| prime.picker_open)
	{
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search items"))
			.child(item_list(
				&prime.items,
				prime.item.as_ref(),
				"Off",
				query,
				catalog,
				sprites,
				list_h,
			));
	}
	if let Some(environment) = bar
		.environment
		.as_ref()
		.filter(|environment| environment.picker_open)
	{
		card = card
			.child(ui::separator())
			.child(item_search(query, "Search gases"))
			.child(item_list(
				&environment.gases,
				environment.gas.as_ref(),
				"None",
				query,
				catalog,
				sprites,
				list_h,
			));
	}
	if expanded {
		card = card.child(ui::separator()).child(details(bar, sprites));
	}
	place(
		card,
		bar.rect,
		bar.pane,
		camera,
		placement(bar, catalog, sprites, camera, expanded, reserved_top),
	)
}

/// The card's left edge in world units: centred over the facility's `rect`, then moved in so it stays `MARGIN`
/// screen points from each side of the `pane`.
pub(crate) fn card_left([x, _, w, _]: WorldRect, camera: Camera, pane: [f32; 2]) -> f32 {
	let centred = camera.pan[0] + camera.scale * x + (camera.scale * w - WIDTH) / 2.0;
	let rightmost = (pane[0] - WIDTH - MARGIN).max(MARGIN);
	let screen = centred.clamp(MARGIN, rightmost);
	(screen - camera.pan[0]) / camera.scale
}

/// `card` centred over the facility's `rect` and kept inside the `pane`'s sides, above it and its label, or
/// below it on `side`.
fn place(card: El, rect: WorldRect, pane: [f32; 2], camera: Camera, side: Side) -> El {
	let scale = camera.scale;
	let left = card_left(rect, camera, pane);
	let [_, y, _, h] = rect;
	let card = match side {
		Side::Above => card
			.pin(Some(left), None, None, Some(WORLD - y + GAP / scale))
			.origin(0.0, 1.0),
		Side::Below => card.absolute(left, y + h + GAP / scale).origin(0.0, 0.0),
	};
	card.scale(1.0 / scale)
		.on_hover_change(|s: &mut State, hovered, tx: &mut Tx| s.hover_card(hovered, tx))
}

/// Which side of its facility the card floats on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
	Above,
	Below,
}

/// The side the card floats on: above when the top bar, the card, the gap and the label fit between
/// `top` (the top of the free pane area) and the facility, else below.
pub fn placement(
	bar: &Toolbar,
	catalog: &Catalog,
	sprites: &Sprites,
	camera: Camera,
	expanded: bool,
	top: f32,
) -> Side {
	let facility_top = camera.pan[1] + bar.rect[1] * camera.scale;
	let needed = top + card_height(bar, catalog, sprites, expanded) + GAP;
	if facility_top >= needed {
		Side::Above
	} else {
		Side::Below
	}
}

/// The card's height in screen points in its current state: the compact row, and whichever limits,
/// lists and details are open.
fn card_height(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites, expanded: bool) -> f32 {
	let search = if bar.item_picker_open() {
		SEPARATOR + FIELD_H
	} else {
		0.0
	};
	chrome_height(bar, expanded)
		+ search
		+ fitted_list_height(bar, list_height(bar, expanded), catalog, sprites)
}

/// The height the open list needs for its rows, up to `max`: a short list keeps the card compact.
fn fitted_list_height(bar: &Toolbar, max: f32, catalog: &Catalog, sprites: &Sprites) -> f32 {
	let rows = bar.list_rows(catalog, sprites);
	if rows == 0 {
		0.0
	} else {
		(rows as f32 * LIST_ROW_H + 8.0).min(max)
	}
}

/// What the card takes besides its lists.
fn chrome_height(bar: &Toolbar, expanded: bool) -> f32 {
	let limits = if bar.control.as_ref().is_some_and(|control| !control.is_source()) {
		HEIGHT
	} else {
		0.0
	};
	let rule = if bar.recipe_picker_open { SEPARATOR } else { 0.0 };
	let details = if expanded {
		SEPARATOR + details_height(bar)
	} else {
		0.0
	};
	let environment = if bar.environment.is_some() {
		SEPARATOR + DETAILS_PADDING + ROW
	} else {
		0.0
	};
	let formation = formation_height(bar);
	let storage = if bar.storage.is_some() { ROW } else { 0.0 };
	let outlets = bar.outlets.as_ref().map_or(0.0, |outlets| {
		if outlets.ports.is_empty() {
			0.0
		} else {
			SEPARATOR + DETAILS_PADDING + outlets.ports.len() as f32 * (ROW + 4.0)
		}
	});
	HEIGHT + outlets + limits + environment + formation + storage + rule + details + sim_height(bar)
}

/// The array rows of a forge, and the two choices of each slot whose picker is open.
fn formation_height(bar: &Toolbar) -> f32 {
	let Some(formation) = &bar.formation else {
		return 0.0;
	};
	let rows = formation.slots.len() as f32 * ROW;
	let open = formation.slots.iter().filter(|slot| slot.picker_open).count() as f32;
	SEPARATOR + DETAILS_PADDING + rows + open * 2.0 * LIST_ROW_H
}

/// The Simulate section: a rule, padding, the status line, the primed row and, for a source, its
/// rate row.
fn sim_height(bar: &Toolbar) -> f32 {
	let Some(card) = &bar.sim else {
		return 0.0;
	};
	let rate = if card.delivery.is_some() { ROW } else { 0.0 };
	let prime = if card.prime.is_some() { ROW } else { 0.0 };
	let covered = if card.covered_by.is_some() { LINE } else { 0.0 };
	SEPARATOR + DETAILS_PADDING + LINE * (1 + card.details.len()) as f32 + rate + prime + covered
}

/// The height of an open list: what the card's cap leaves after the rest, within the list's bounds.
fn list_height(bar: &Toolbar, expanded: bool) -> f32 {
	(MAX_H - chrome_height(bar, expanded)).clamp(MIN_LIST_H, LIST_H)
}

/// The details are padding, the size line, then one line per flow; with no flows, "No recipe set".
fn details_height(bar: &Toolbar) -> f32 {
	let flow_lines: usize = [&bar.inputs, &bar.outputs]
		.into_iter()
		.filter(|flows| !flows.is_empty())
		.map(|flows| flows.len() + 1)
		.sum();
	let lines = 1 + flow_lines.max(1);
	DETAILS_PADDING + lines as f32 * LINE
}

/// The compact row: type, recipe, item of a control port, rotate, delete and the expand toggle.
fn strip(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites, expanded: bool) -> El {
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

/// A Protocol Stash's mode: local holds items, remote sends them to the depot every 15 seconds.
fn storage_row(facility: FacilityId, storage: &StorageCard) -> El {
	let remote = storage.mode == StorageMode::Remote;
	let mode = |key: &str, label: &str, lit: bool, target: StorageMode| {
		ui::chip(key, label, lit).on_press(move |s: &mut State| {
			s.editor.handle(Event::Command(Command::SetStorageMode {
				facility,
				mode: target,
			}));
		})
	};
	row()
		.key("toolbar-storage")
		.h(ROW)
		.px(8.0)
		.gap(6.0)
		.center_y()
		.child(ui::label("Storage"))
		.child(ui::spacer())
		.child(mode(
			"toolbar-storage-remote",
			"Remote",
			remote,
			StorageMode::Remote,
		))
		.child(mode(
			"toolbar-storage-local",
			"Local",
			!remote,
			StorageMode::Local,
		))
}

/// The Simulate section: a dot in the status colour and its line, then for a source its rate: raised, lowered
/// or cleared by buttons, or read-only when its game data gives it.
fn sim_section(facility: FacilityId, card: &SimCard, catalog: &Catalog) -> El {
	let dot = ui::tone_color(card.tone).map(|color| el().w(8.0).h(8.0).fill(color));
	let status = row()
		.gap(8.0)
		.center_y()
		.children(dot)
		.child(ui::label(card.line.clone()));
	let body = card.details.iter().fold(
		col().key("toolbar-sim").padding(8.0).gap(4.0).child(status),
		|body, line| body.child(ui::dim(line.clone())),
	);
	let body = match &card.covered_by {
		Some(gas) => body.child(ui::dim(format!("In the {gas} environment")).color(ui::gas_cover())),
		None => body,
	};
	let body = match &card.prime {
		Some(prime) => body.child(prime_row(facility, prime, catalog)),
		None => body,
	};
	match &card.delivery {
		None => body,
		Some(Delivery::NoItem) => body.child(ui::dim("Pick an item to set its rate")),
		Some(Delivery::Data(per_minute)) => body.child(
			row()
				.key("toolbar-source-data")
				.h(ROW)
				.gap(6.0)
				.center_y()
				.child(ui::label("Delivers per minute (game data)"))
				.child(ui::spacer())
				.child(ui::number(format!("{per_minute:.1}"))),
		),
		Some(Delivery::Set { per_minute, cap }) => body.child(rate_row(facility, *per_minute, *cap)),
	}
}

/// One row per output belt port of a PAC: its item, and the button that opens that port's picker.
fn outlet_rows(facility: FacilityId, outlets: &OutletCard, sprites: &Sprites) -> El {
	outlets.ports.iter().enumerate().fold(
		col().key("toolbar-outlets").padding(8.0).gap(4.0),
		|body, (index, outlet)| {
			let port = outlet.port;
			body.child(
				row()
					.key(format!("toolbar-outlet-{port}"))
					.h(ROW)
					.gap(6.0)
					.center_y()
					.child(ui::label(format!("Output {}", index + 1)))
					.child(ui::spacer())
					.children(
						outlet
							.item
							.as_ref()
							.map(|item| ui::icon(sprites, Icon::Item(item))),
					)
					.child(
						ui::chip(
							&format!("toolbar-outlet-{port}-open"),
							if outlet.picker_open { "Close" } else { "Item" },
							outlet.picker_open,
						)
						.on_press_tx(move |s: &mut State, tx: &mut Tx| {
							s.item_query = TextEdit::new("");
							s.editor
								.handle(Event::Command(Command::OpenPortItemPicker { facility, port }));
							tx.focus_when_shown("toolbar-item-search", false);
						}),
					),
			)
		},
	)
}

/// The item a machine starts with, and the button that opens its picker.
fn prime_row(facility: FacilityId, prime: &PrimeCard, catalog: &Catalog) -> El {
	let value = match &prime.item {
		Some(item) => format!("{}x {}", prime.count, recipes::item_name(catalog, item)),
		None => "Off".to_owned(),
	};
	row()
		.key("toolbar-prime")
		.h(ROW)
		.gap(6.0)
		.center_y()
		.child(ui::label("Primed"))
		.child(ui::spacer())
		.child(ui::dim(value))
		.child(
			ui::chip(
				"toolbar-prime-open",
				if prime.item.is_some() { "Change" } else { "Set" },
				false,
			)
			.on_press_tx(move |s: &mut State, tx: &mut Tx| {
				s.item_query = TextEdit::new("");
				s.editor
					.handle(Event::Command(Command::OpenPrimePicker { facility }));
				tx.focus_when_shown("toolbar-item-search", false);
			}),
		)
}

/// The gas environment a facility activates, and the button that opens its picker.
fn environment_row(facility: FacilityId, environment: &EnvironmentCard, catalog: &Catalog) -> El {
	let value = environment.gas.as_ref().map_or_else(
		|| "None".to_owned(),
		|gas| recipes::item_name(catalog, gas).to_owned(),
	);
	row()
		.key("toolbar-environment")
		.h(ROW)
		.gap(6.0)
		.center_y()
		.child(ui::label("Environment"))
		.child(ui::spacer())
		.child(ui::dim(value))
		.child(
			ui::chip(
				"toolbar-environment-open",
				if environment.gas.is_some() {
					"Change"
				} else {
					"Set"
				},
				false,
			)
			.on_press_tx(move |s: &mut State, tx: &mut Tx| {
				s.item_query = TextEdit::new("");
				s.editor
					.handle(Event::Command(Command::OpenEnvironmentPicker { facility }));
				tx.focus_when_shown("toolbar-item-search", false);
			}),
		)
}

/// One array slot of a forge: its side after rotation, its current kind, and the picker button.
fn formation_row(facility: FacilityId, slot: &FormationSlot) -> El {
	let number = slot.slot;
	row()
		.key(format!("toolbar-formation-{number}"))
		.h(ROW)
		.gap(6.0)
		.center_y()
		.child(ui::label(format!("Array {} ({})", number + 1, slot.side)))
		.child(ui::spacer())
		.child(ui::dim(crate::scene::kind_name(slot.kind)))
		.child(
			ui::chip(
				&format!("toolbar-formation-{number}-open"),
				if slot.picker_open { "Close" } else { "Change" },
				slot.picker_open,
			)
			.on_press(move |s: &mut State| {
				s.editor.handle(Event::Command(Command::OpenFormationPicker {
					facility,
					slot: number,
				}));
			}),
		)
}

/// The two settable kinds of one array slot; Equilibrium emerges from a stack and is not offered.
fn formation_picker(facility: FacilityId, slot: &FormationSlot) -> El {
	let number = slot.slot;
	let choice = |kind: FormationKind| {
		let key = format!("toolbar-formation-{number}-{}", kind_slug(kind));
		picker_row(&key, ui::label(crate::scene::kind_name(kind)), slot.kind == kind).on_press(
			move |s: &mut State| {
				s.editor.handle(Event::Command(Command::SetFormationKind {
					facility,
					slot: number,
					kind,
				}));
			},
		)
	};
	ui::matte(ui::radius::SM).child(
		col()
			.key(format!("toolbar-formation-{number}-picker"))
			.children([choice(FormationKind::Luminous), choice(FormationKind::Turbid)]),
	)
}

fn kind_slug(kind: FormationKind) -> &'static str {
	match kind {
		FormationKind::Luminous => "luminous",
		FormationKind::Turbid => "turbid",
		FormationKind::Equilibrium => "equilibrium",
	}
}

/// The rate of a source with buttons that change it by a step, or clear it.
fn rate_row(facility: FacilityId, per_minute: Option<f64>, cap: f64) -> El {
	let set = move |rate: Option<f64>| {
		move |s: &mut State| {
			s.editor
				.handle(Event::Command(Command::SetSourceRate { facility, rate }));
		}
	};
	let now = per_minute.unwrap_or(0.0);
	row()
		.key("toolbar-source-rate")
		.h(ROW)
		.gap(6.0)
		.center_y()
		.child(ui::label("Delivers per minute"))
		.child(ui::spacer())
		.child(ui::number(format!("{now:.1}")))
		.child(ui::chip("toolbar-source-down", "-", false).on_press(set(lowered(now))))
		.child(ui::chip("toolbar-source-up", "+", false).on_press(set(Some((now + RATE_STEP).min(cap)))))
		.child(ui::chip("toolbar-source-clear", "Clear", false).on_press(set(None)))
}

/// A rate one step lower, or `None` (clear) when that reaches zero.
fn lowered(rate: f64) -> Option<f64> {
	Some(rate - RATE_STEP).filter(|lower| *lower > 0.0)
}

/// One chip per legal flow limit, and one for no limit; the chip of the current limit is lit.
fn limits(facility: FacilityId, control: &Control) -> El {
	let chips = std::iter::once(None).chain(control.limits.iter().copied().map(Some));
	chips.fold(
		row()
			.key("toolbar-limits")
			.h(HEIGHT)
			.px(6.0)
			.gap(4.0)
			.center_y()
			.child(ui::dim("Per minute")),
		|chips, limit| {
			let settings = Settings {
				limit,
				..control.settings.clone()
			};
			chips.child(
				ui::chip(
					&format!(
						"toolbar-limit-{}",
						limit.map_or("none".to_owned(), |n| n.to_string())
					),
					&limit.map_or("Any".to_owned(), |n| n.to_string()),
					control.settings.limit == limit,
				)
				// Eleven limits must share the card's width, so these chips are tighter than most.
				.px(6.0)
				.on_press(move |s: &mut State| {
					s.editor.handle(Event::Command(Command::Configure {
						facility,
						settings: settings.clone(),
					}));
				}),
			)
		},
	)
}

/// The recipes of the facility, and a row that clears the recipe.
fn recipe_picker(bar: &Toolbar, catalog: &Catalog, sprites: &Sprites, list_h: f32) -> El {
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
fn picker_row(key: &str, content: El, selected: bool) -> El {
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

fn el_bar(selected: bool) -> El {
	rune::el().w(2.0).h(18.0).fill(if selected {
		colors().accent
	} else {
		rune::Color::TRANSPARENT
	})
}

/// The search field over an item list.
fn item_search(query: &TextEdit, placeholder: &str) -> El {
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
fn item_list(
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

/// What the expanded card adds: size, power, and the flows per minute.
fn details(bar: &Toolbar, sprites: &Sprites) -> El {
	let mut body = col()
		.key("toolbar-details")
		.padding(8.0)
		.gap(4.0)
		.child(ui::dim(format!(
			"{}x{} tiles, power draw {}, supply {}",
			bar.size.w, bar.size.h, bar.draw, bar.supply
		)));
	if bar.inputs.is_empty() && bar.outputs.is_empty() {
		return body.child(ui::dim("No recipe set"));
	}
	for (heading, flows) in [("In per minute", &bar.inputs), ("Out per minute", &bar.outputs)] {
		if !flows.is_empty() {
			body = body.child(flow_list(heading, flows, sprites));
		}
	}
	body
}

fn flow_list(heading: &str, flows: &[Amount], sprites: &Sprites) -> El {
	flows
		.iter()
		.fold(col().gap(4.0).child(ui::heading(heading)), |list, amount| {
			list.child(
				row()
					.gap(8.0)
					.center_y()
					.child(ui::icon(sprites, Icon::Item(&amount.item)))
					.child(ui::label(amount.name.clone()))
					.child(ui::spacer())
					.child(ui::number(format!("{:.1}", amount.per_minute))),
			)
		})
}
