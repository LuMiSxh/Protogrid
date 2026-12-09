// SPDX-License-Identifier: MPL-2.0
//! Headless Rune tests: input goes through Rune's real pointer, wheel, key and popup routing, and
//! the assertions read the editor behind the view.

use protogrid_app::app::{State, WINDOW, poll, view};
use protogrid_app::editor::Pointer;
use protogrid_app::input::{Key as EditorKey, Mods as EditorMods};
use protogrid_app::keymap::Chord;
use protogrid_app::ticks::Speed;
use protogrid_core::catalog::{BuildingId, ItemId};
use protogrid_core::{Op, Rect, Rotation, SheetId, StorageMode, Tile};
use rune::{Env, Key, KeyEvent, MagnifyEvent, Mods, PointerButton, PopupEntry, Runtime, WheelEvent};

mod support;

use support::{
	DT, arm_from_palette, at_tile, click_at, cmd, command_key, drag, facilities, has_element, palette_row,
	place, plain_runtime, rect_of, runtime,
};

/// The modifier the keymap's `primary` resolves to on this platform.
fn primary() -> Mods {
	if cfg!(target_os = "macos") {
		cmd()
	} else {
		Mods {
			ctrl: true,
			..Mods::default()
		}
	}
}

fn primary_label() -> &'static str {
	if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" }
}

fn plain_key(rt: &mut Runtime<State>, key: Key) {
	rt.key(KeyEvent {
		key,
		mods: Mods::default(),
	});
	rt.frame(DT);
}

/// The key of the focused element, as of the last frame.
fn focused_key(rt: &Runtime<State>) -> Option<String> {
	rt.elements()
		.into_iter()
		.find(|element| element.focused)
		.and_then(|element| element.key)
}

/// The last op the editor's session journal recorded.
fn last_op(rt: &Runtime<State>) -> Option<Op> {
	rt.state
		.editor()
		.session()
		.journal()
		.last()
		.map(|entry| entry.op.clone())
}

#[test]
fn the_area_button_opens_its_modal_and_escape_closes_it() {
	let mut rt = plain_runtime();
	let [x, y, w, h] = rect_of(&rt, "sheet-area");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "area-dialog"));
	assert!(has_element(&rt, "area-width"));
	assert!(has_element(&rt, "area-outside"));

	plain_key(&mut rt, Key::Escape);
	assert!(!has_element(&rt, "area-dialog"));
}

/// The titles of the open menu's items, in menu order.
fn menu_titles(menu: &rune::PopupMenu) -> Vec<String> {
	menu.entries()
		.iter()
		.filter_map(|entry| match entry {
			PopupEntry::Item(item) => Some(item.title().to_owned()),
			_ => None,
		})
		.collect()
}

/// The shown text of the element with `key`, as of the last frame.
fn text_of(rt: &Runtime<State>, key: &str) -> Option<String> {
	rt.elements()
		.into_iter()
		.find(|element| element.key.as_deref() == Some(key))
		.and_then(|element| element.text)
}

#[test]
fn the_export_button_opens_its_dialog_and_escape_closes_it() {
	let mut rt = plain_runtime();
	let [x, y, w, h] = rect_of(&rt, "export-open");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "export-dialog"));
	assert!(has_element(&rt, "export-stats"));
	assert!(has_element(&rt, "export-save"));

	plain_key(&mut rt, Key::Escape);
	assert!(!has_element(&rt, "export-dialog"));
}

#[test]
fn the_region_select_retargets_the_area_select_and_a_preset_fills_the_size() {
	let mut rt = plain_runtime();
	let [x, y, w, h] = rect_of(&rt, "sheet-area");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let [x, y, w, h] = rect_of(&rt, "area-region");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let titles = menu_titles(rt.popup_menu().expect("the region menu opens"));
	assert_eq!(titles, ["Valley IV", "Wuling"]);
	assert!(rt.resolve_popup(Some("wuling")).is_ok());
	rt.frame(DT);

	let [x, y, w, h] = rect_of(&rt, "area-preset");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let titles = menu_titles(rt.popup_menu().expect("the area menu opens for Wuling"));
	assert_eq!(titles.first().map(String::as_str), Some("Wuling City Lv.3"));
	assert!(rt.resolve_popup(Some("preset-0")).is_ok());
	rt.frame(DT);
	assert_eq!(text_of(&rt, "area-width").as_deref(), Some("80"));
	assert_eq!(text_of(&rt, "area-height").as_deref(), Some("80"));
}

#[test]
fn shift_f_arms_the_focus_tool_and_escape_stops_it() {
	let mut rt = plain_runtime();
	rt.key(KeyEvent {
		key: Key::Text("f".to_owned()),
		mods: Mods {
			shift: true,
			..Mods::default()
		},
	});
	rt.frame(DT);
	assert!(rt.state.editor().focus_armed());
	plain_key(&mut rt, Key::Escape);
	assert!(!rt.state.editor().focus_armed());
}

#[test]
fn dropping_a_palette_row_back_on_the_palette_places_nothing() {
	let mut rt = runtime();
	let from = palette_row(&rt, "refining_unit_solid");
	drag(&mut rt, PointerButton::Primary, from, (100.0, 300.0));
	assert_eq!(facilities(&rt), 0);
}

#[test]
fn place_from_the_palette_then_undo_and_redo() {
	let mut rt = runtime();
	place(&mut rt, "refining_unit_solid", 20, 20);
	assert_eq!(facilities(&rt), 1);
	assert_eq!(rt.state.editor().revision(), 1);

	command_key(&mut rt, 'z', cmd());
	assert_eq!(facilities(&rt), 0);
	command_key(&mut rt, 'z', Mods { shift: true, ..cmd() });
	assert_eq!(facilities(&rt), 1);
}

#[test]
fn dragging_a_row_onto_the_canvas_places_it_and_the_undo_button_takes_it_back() {
	let mut rt = runtime();
	let from = palette_row(&rt, "refining_unit_solid");
	let to = at_tile(&rt, 20, 20);
	drag(&mut rt, PointerButton::Primary, from, to);
	assert_eq!(facilities(&rt), 1);
	assert_eq!(
		last_op(&rt),
		Some(Op::Place {
			sheet: SheetId(1),
			building: BuildingId("refining_unit_solid".to_owned()),
			at: Tile::new(19, 19),
			rotation: Rotation::Deg0,
			recipe: None,
		})
	);

	let [x, y, w, h] = rect_of(&rt, "undo");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(facilities(&rt), 0);
}

#[test]
fn a_plain_palette_click_arms_without_placing_then_one_canvas_click_places_once() {
	let mut rt = runtime();
	let row = palette_row(&rt, "refining_unit_solid");
	click_at(&mut rt, row, PointerButton::Primary);
	assert_eq!(facilities(&rt), 0);
	assert!(rt.state.editor().armed());

	let at = at_tile(&rt, 20, 20);
	click_at(&mut rt, at, PointerButton::Primary);
	assert_eq!(facilities(&rt), 1);
	assert_eq!(rt.state.editor().session().journal().len(), 1);
}

#[test]
fn r_mid_drag_commits_the_armed_rotation() {
	let mut rt = runtime();
	let from = palette_row(&rt, "refining_unit_solid");
	let to = at_tile(&rt, 20, 20);
	rt.pointer_move(from.0, from.1);
	rt.frame(DT);
	rt.button_down(from.0, from.1, PointerButton::Primary);
	rt.frame(DT);
	rt.pointer_move(to.0, to.1);
	rt.frame(DT);
	assert_eq!(
		rt.state.editor().ghost().map(|ghost| ghost.shown[0].rect),
		Some(Rect {
			min: Tile::new(19, 19),
			w: 3,
			h: 3,
		}),
		"the ghost followed the drag onto the canvas"
	);
	plain_key(&mut rt, Key::Text("r".to_owned()));
	rt.button_up(to.0, to.1, PointerButton::Primary);
	rt.frame(DT);

	assert_eq!(facilities(&rt), 1);
	assert!(
		matches!(
			last_op(&rt),
			Some(Op::Place {
				rotation: Rotation::Deg90,
				..
			})
		),
		"the run rotated the armed tool"
	);
}

#[test]
fn escape_mid_drag_cancels_the_armed_tool_and_places_nothing() {
	let mut rt = runtime();
	let from = palette_row(&rt, "refining_unit_solid");
	let to = at_tile(&rt, 20, 20);
	rt.pointer_move(from.0, from.1);
	rt.frame(DT);
	rt.button_down(from.0, from.1, PointerButton::Primary);
	rt.frame(DT);
	rt.pointer_move(to.0, to.1);
	rt.frame(DT);
	assert!(rt.state.editor().armed());
	plain_key(&mut rt, Key::Escape);
	assert!(!rt.state.editor().armed());
	assert_eq!(rt.state.editor().ghost(), None);

	rt.button_up(to.0, to.1, PointerButton::Primary);
	rt.frame(DT);
	assert_eq!(facilities(&rt), 0);
}

#[test]
fn releasing_a_palette_drag_over_the_dock_disarms_without_placing() {
	let mut rt = runtime();
	let from = palette_row(&rt, "refining_unit_solid");
	let to = (from.0, from.1 + 80.0);
	drag(&mut rt, PointerButton::Primary, from, to);
	assert_eq!(facilities(&rt), 0);
	assert!(!rt.state.editor().armed());
}

#[test]
fn the_undo_button_is_inert_until_a_placement_and_then_undoes_and_redoes_it() {
	let mut rt = runtime();
	let [x, y, w, h] = rect_of(&rt, "undo");
	let undo = (x + w / 2.0, y + h / 2.0);
	click_at(&mut rt, undo, PointerButton::Primary);
	assert_eq!(facilities(&rt), 0);
	assert_eq!(rt.state.editor().error(), None);

	place(&mut rt, "refining_unit_solid", 20, 20);
	assert_eq!(facilities(&rt), 1);
	click_at(&mut rt, undo, PointerButton::Primary);
	assert_eq!(facilities(&rt), 0);

	let [x, y, w, h] = rect_of(&rt, "redo");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(facilities(&rt), 1);
}

#[test]
fn opening_the_item_picker_focuses_its_search() {
	let mut rt = plain_runtime();
	command_key(&mut rt, 'k', cmd());
	rt.paste("item_control_port");
	rt.frame(DT);
	rt.pointer_leave();
	rt.frame(DT);
	rt.pointer_move(700.0, 400.0);
	rt.frame(DT);
	place(&mut rt, "item_control_port", 10, 10);
	let [x, y, w, h] = rect_of(&rt, "toolbar-item");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "toolbar-item-search"));
	assert_eq!(focused_key(&rt).as_deref(), Some("toolbar-item-search"));
}

#[test]
fn a_pipe_ports_rate_buttons_stay_inside_their_card() {
	let mut rt = plain_runtime();
	command_key(&mut rt, 'k', cmd());
	rt.paste("pipe_control_port");
	rt.frame(DT);
	rt.pointer_leave();
	rt.frame(DT);
	rt.pointer_move(700.0, 400.0);
	rt.frame(DT);
	place(&mut rt, "pipe_control_port", 10, 10);

	let card = rect_of(&rt, "toolbar");
	for key in ["toolbar-limit-none", "toolbar-limit-60"] {
		let [x, _, w, _] = rect_of(&rt, key);
		assert!(
			x >= card[0] && x + w <= card[0] + card[2],
			"{key} overflows the card at {x}..{}, card {card:?}",
			x + w
		);
	}
}

#[test]
fn the_help_button_opens_the_grouped_shortcut_menu() {
	let mut rt = plain_runtime();
	let [x, y, w, h] = rect_of(&rt, "tool-help");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	{
		let menu = rt.popup_menu().expect("the help menu is open");
		let titles: Vec<String> = menu
			.entries()
			.iter()
			.filter_map(|entry| match entry {
				PopupEntry::Submenu { title, .. } => Some(title.clone()),
				_ => None,
			})
			.collect();
		assert_eq!(
			titles,
			["File", "Edit", "Draw", "View", "Simulation", "Palette slots"]
		);
		for id in ["help-undo", "help-rotate", "help-comment", "help-settings"] {
			assert!(menu.find(id).is_some(), "the help menu lists {id}");
		}
	}
	assert!(rt.resolve_popup(Some("help-settings")).is_ok());
	rt.frame(DT);
	assert!(has_element(&rt, "settings-window"));
}

#[test]
fn the_rail_tooltips_name_their_chord() {
	let rt = plain_runtime();
	let help = |key: &str| {
		rt.elements()
			.into_iter()
			.find(|element| element.key.as_deref() == Some(key))
			.and_then(|element| element.help)
	};
	assert_eq!(help("tool-comment").as_deref(), Some("Comment on the sheet (N)"));
	assert_eq!(
		help("tool-pair").as_deref(),
		Some("Link an underground inlet and outlet (U)")
	);
	assert_eq!(
		help("tool-route").as_deref(),
		Some("Draw a belt or pipe route (Belt F, Pipe H)")
	);
	assert_eq!(help("medium-belt").as_deref(), Some("Draw a belt line (F)"));
	assert_eq!(help("medium-pipe").as_deref(), Some("Draw a pipe line (H)"));
	assert_eq!(help("tool-help").as_deref(), Some("Show every shortcut"));
	let settings_help = format!("Open settings ({}+,)", primary_label());
	assert_eq!(help("tool-settings").as_deref(), Some(settings_help.as_str()));
}

#[test]
fn cmd_comma_and_the_rail_gear_open_the_settings_window() {
	let mut rt = plain_runtime();
	key_with_mods(&mut rt, Key::Command(','), primary());
	assert!(has_element(&rt, "settings-window"));

	plain_key(&mut rt, Key::Escape);
	assert!(!has_element(&rt, "settings-window"));

	let [x, y, w, h] = rect_of(&rt, "tool-settings");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "settings-window"));
	let [x, y, w, h] = rect_of(&rt, "settings-tab-keybindings");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "settings-action-rotate"));
}

#[test]
fn rebinding_rotate_to_j_updates_the_keymap_without_closing_the_window() {
	let mut rt = plain_runtime();
	key_with_mods(&mut rt, Key::Command(','), primary());
	let [x, y, w, h] = rect_of(&rt, "settings-tab-keybindings");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let [x, y, w, h] = rect_of(&rt, "settings-rebind-rotate");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "settings-capture"));

	plain_key(&mut rt, Key::Text("j".to_owned()));
	assert_eq!(
		rt.state.editor().keymap().chord_of("rotate"),
		Some(Chord::new(EditorKey::Char('j'), EditorMods::default()))
	);
	assert!(has_element(&rt, "settings-window"));
	assert!(!has_element(&rt, "settings-capture"));
}

#[test]
fn a_displaced_binding_shows_a_notice_line() {
	let mut rt = plain_runtime();
	key_with_mods(&mut rt, Key::Command(','), primary());
	let [x, y, w, h] = rect_of(&rt, "settings-tab-keybindings");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let [x, y, w, h] = rect_of(&rt, "settings-rebind-rotate");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);

	command_key(&mut rt, 'd', primary());
	let notice = rt
		.elements()
		.into_iter()
		.find(|element| element.key.as_deref() == Some("settings-notice"))
		.and_then(|element| element.text);
	assert_eq!(
		notice.as_deref(),
		Some(format!("{}+D was moved from Duplicate to Rotate", primary_label()).as_str())
	);
}

#[test]
fn escape_cancels_capture_before_closing_the_settings_window() {
	let mut rt = plain_runtime();
	key_with_mods(&mut rt, Key::Command(','), primary());
	let [x, y, w, h] = rect_of(&rt, "settings-tab-keybindings");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let [x, y, w, h] = rect_of(&rt, "settings-rebind-rotate");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);

	plain_key(&mut rt, Key::Escape);
	assert!(has_element(&rt, "settings-window"));
	assert!(!has_element(&rt, "settings-capture"));

	plain_key(&mut rt, Key::Escape);
	assert!(!has_element(&rt, "settings-window"));
}

#[test]
fn the_keybinding_search_filters_action_rows() {
	let mut rt = plain_runtime();
	key_with_mods(&mut rt, Key::Command(','), primary());
	let [x, y, w, h] = rect_of(&rt, "settings-tab-keybindings");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "settings-action-undo"));

	let [x, y, w, h] = rect_of(&rt, "settings-search");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	rt.paste("rotate");
	rt.frame(DT);
	assert!(has_element(&rt, "settings-action-rotate"));
	assert!(!has_element(&rt, "settings-action-undo"));
}

#[test]
fn the_search_button_reopens_a_collapsed_palette_with_its_field_focused() {
	let mut rt = runtime();
	let [x, y, w, h] = rect_of(&rt, "collapse-palette");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(!has_element(&rt, "palette-dock"));

	let [x, y, w, h] = rect_of(&rt, "search-open");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "palette-dock"));
	assert_eq!(focused_key(&rt).as_deref(), Some("search"));
}

#[test]
fn each_dock_chevron_collapses_it_and_brings_it_back() {
	let mut rt = runtime();
	for dock in ["palette-dock", "panel-dock"] {
		let chevron = if dock == "palette-dock" {
			"collapse-palette"
		} else {
			"collapse-panel"
		};
		assert!(has_element(&rt, dock));
		let [x, y, w, h] = rect_of(&rt, chevron);
		click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
		assert!(!has_element(&rt, dock), "{chevron} hid {dock}");

		let [x, y, w, h] = rect_of(&rt, chevron);
		click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
		assert!(has_element(&rt, dock), "{chevron} brought {dock} back");
	}
}

#[test]
fn the_right_panel_tabs_switch_its_body() {
	let mut rt = runtime();
	assert!(has_element(&rt, "plan-target-search"));

	for (tab, shown, hidden) in [
		("tab-recipes", "recipes-search", "plan-target-search"),
		("tab-sheet", "sheet-report", "recipes-search"),
		("tab-plan", "plan-target-search", "sheet-report"),
	] {
		let [x, y, w, h] = rect_of(&rt, tab);
		click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
		assert!(has_element(&rt, shown), "{tab} shows {shown}");
		assert!(!has_element(&rt, hidden), "{tab} hides {hidden}");
	}
}

#[test]
fn the_layers_tab_lists_every_layer_in_paint_order_with_their_eyes() {
	let mut rt = runtime();
	assert!(!has_element(&rt, "layers-tab"));
	for topbar in [
		"Underground",
		"Gas",
		"Belts",
		"Pipes",
		"Facilities",
		"Power",
		"Warnings",
	] {
		assert!(
			!has_element(&rt, &format!("layer-{topbar}")),
			"the top bar no longer toggles {topbar}"
		);
	}

	let [x, y, w, h] = rect_of(&rt, "tab-layers");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "layers-tab"));
	let rows = [
		"underground",
		"gas",
		"belts",
		"pipes",
		"facilities",
		"power",
		"warnings",
	];
	for (above, below) in rows.iter().zip(&rows[1..]) {
		let above = rect_of(&rt, &format!("layer-row-{above}"));
		let below = rect_of(&rt, &format!("layer-row-{below}"));
		assert!(above[1] < below[1], "{above:?} paints above {below:?}");
	}
	for row in rows {
		assert!(
			has_element(&rt, &format!("layer-row-{row}")),
			"the {row} row shows"
		);
		assert!(
			has_element(&rt, &format!("layer-{row}-eye")),
			"the {row} eye shows"
		);
	}
}

#[test]
fn a_layers_tab_eye_hides_and_shows_its_layer() {
	use protogrid_app::input::Overlay;
	let mut rt = runtime();
	let [x, y, w, h] = rect_of(&rt, "tab-layers");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(rt.state.editor().shows(Overlay::Pipes));

	for _ in 0..2 {
		let [x, y, w, h] = rect_of(&rt, "layer-pipes-eye");
		click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
		assert!(!rt.state.editor().shows(Overlay::Pipes));
		let [x, y, w, h] = rect_of(&rt, "layer-pipes-eye");
		click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
		assert!(rt.state.editor().shows(Overlay::Pipes));
	}
}

#[test]
fn an_active_tab_press_collapses_the_panel_and_the_chevron_restores_that_tab() {
	let mut rt = runtime();
	assert!(has_element(&rt, "panel-dock"));

	let recipes = rect_of(&rt, "tab-recipes");
	let recipes = (recipes[0] + recipes[2] / 2.0, recipes[1] + recipes[3] / 2.0);
	click_at(&mut rt, recipes, PointerButton::Primary);
	assert!(has_element(&rt, "recipes-search"));

	click_at(&mut rt, recipes, PointerButton::Primary);
	assert!(!has_element(&rt, "panel-dock"));

	let [x, y, w, h] = rect_of(&rt, "collapse-panel");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "panel-dock"));
	assert!(has_element(&rt, "recipes-search"));
}

#[test]
fn the_right_panel_title_follows_its_active_tab() {
	let mut rt = runtime();
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "panel-title")).first(),
		Some(&"Plan".to_owned())
	);

	let sheet = rect_of(&rt, "tab-sheet");
	click_at(
		&mut rt,
		(sheet[0] + sheet[2] / 2.0, sheet[1] + sheet[3] / 2.0),
		PointerButton::Primary,
	);
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "panel-title")).first(),
		Some(&"Sheet".to_owned())
	);
}

#[test]
fn an_armed_tool_stands_the_hover_card_aside() {
	let mut rt = runtime();
	place(&mut rt, "refining_unit_solid", 20, 20);
	arm_from_palette(&mut rt, "refining_unit_solid");
	let at = at_tile(&rt, 20, 20);
	rt.pointer_move(at.0, at.1);
	rt.frame(DT);
	assert!(!has_element(&rt, "hover-card"));
}

#[test]
fn box_select_then_delete_removes_every_facility_in_the_box() {
	let mut rt = runtime();
	place(&mut rt, "refining_unit_solid", 10, 10);
	place(&mut rt, "refining_unit_solid", 30, 10);
	plain_key(&mut rt, Key::Escape);
	assert!(rt.state.editor().selection().is_empty());

	let (from, to) = (at_tile(&rt, 5, 5), at_tile(&rt, 40, 16));
	drag(&mut rt, PointerButton::Primary, from, to);
	assert_eq!(rt.state.editor().selection().len(), 2);

	plain_key(&mut rt, Key::Delete);
	assert_eq!(facilities(&rt), 0);
}

#[test]
fn copy_and_paste_places_a_second_facility_where_the_ghost_was() {
	let mut rt = runtime();
	place(&mut rt, "refining_unit_solid", 10, 10);
	command_key(&mut rt, 'c', cmd());
	command_key(&mut rt, 'v', cmd());
	// The ghost already follows the cursor, still over the original, so it is invalid.
	assert_eq!(rt.state.editor().ghost().map(|ghost| ghost.valid), Some(false));
	assert_eq!(facilities(&rt), 1);

	let target = at_tile(&rt, 30, 30);
	rt.pointer_move(target.0, target.1);
	rt.frame(DT);
	assert!(rt.state.editor().ghost().is_some_and(|ghost| ghost.valid));
	click_at(&mut rt, target, PointerButton::Primary);

	assert_eq!(facilities(&rt), 2);
	assert_eq!(rt.state.editor().scene().facilities()[1].rect.min.x, 29);
}

#[test]
fn a_right_click_opens_the_context_menu_and_its_delete_removes_the_facility() {
	let mut rt = runtime();
	place(&mut rt, "refining_unit_solid", 10, 10);
	plain_key(&mut rt, Key::Escape);

	let at = at_tile(&rt, 10, 10);
	click_at(&mut rt, at, PointerButton::Secondary);
	let titles: Vec<String> = rt
		.popup_menu()
		.map(|menu| {
			menu.entries()
				.iter()
				.filter_map(|entry| match entry {
					PopupEntry::Item(item) => Some(item.title().to_owned()),
					_ => None,
				})
				.collect()
		})
		.unwrap_or_default();
	assert_eq!(titles, ["Rotate", "Delete", "Copy", "Duplicate", "Recipe…"]);
	assert_eq!(rt.state.editor().selection().len(), 1);

	assert!(rt.resolve_popup(Some("delete")).is_ok());
	rt.frame(DT);
	assert_eq!(facilities(&rt), 0);
}

#[test]
fn a_right_click_on_bare_ground_still_opens_the_menu_and_a_right_drag_pans_instead() {
	let mut rt = runtime();
	let start = rt.state.editor().camera().pan;
	drag(&mut rt, PointerButton::Secondary, (700.0, 400.0), (640.0, 450.0));
	assert_eq!(rt.state.editor().camera().pan, [start[0] - 60.0, start[1] + 50.0]);
	assert!(rt.popup_menu().is_none());

	click_at(&mut rt, (700.0, 400.0), PointerButton::Secondary);
	assert!(rt.popup_menu().is_some());
}

#[test]
fn space_left_drag_pans_and_the_hand_cursor_follows_the_key() {
	let mut rt = runtime();
	let start = rt.state.editor().camera().pan;
	rt.pointer_move(700.0, 400.0);
	rt.frame(DT);
	let space = KeyEvent {
		key: Key::Text(" ".into()),
		mods: Mods::default(),
	};
	rt.key(space.clone());
	rt.frame(DT);
	assert_eq!(rt.state.editor().pointer(), Pointer::Grab);

	drag(&mut rt, PointerButton::Primary, (700.0, 400.0), (660.0, 380.0));
	assert_eq!(rt.state.editor().camera().pan, [start[0] - 40.0, start[1] - 20.0]);
	rt.key_up(space);
	rt.frame(DT);
	assert_eq!(rt.state.editor().pointer(), Pointer::Default);
}

/// Runs frames until the easing zoom has landed.
fn settle(rt: &mut Runtime<State>) {
	for _ in 0..600 {
		rt.frame(DT);
		if !rt.state.editor().zooming() {
			return;
		}
	}
	panic!("zoom never landed");
}

#[test]
fn wheel_and_pinch_zoom_about_the_cursor_and_a_precise_wheel_pans() {
	let mut rt = runtime();
	let before = rt.state.editor().camera();
	let pane_point = (400.0, 300.0);
	let world = before.to_world([pane_point.0, pane_point.1]);
	rt.wheel_event(
		WheelEvent::new(0.0, -100.0)
			.at(pane_point.0, pane_point.1)
			.mods(cmd())
			.precise(true),
	);
	settle(&mut rt);
	let zoomed = rt.state.editor().camera();
	assert!(zoomed.scale > before.scale);
	let again = zoomed.to_world([pane_point.0, pane_point.1]);
	assert!((again[0] - world[0]).abs() < 0.01 && (again[1] - world[1]).abs() < 0.01);

	rt.magnify_event(MagnifyEvent::new(-0.5).at(pane_point.0, pane_point.1));
	settle(&mut rt);
	assert!(rt.state.editor().camera().scale < zoomed.scale);

	let pan = rt.state.editor().camera().pan;
	rt.wheel_event(
		WheelEvent::new(10.0, 20.0)
			.at(pane_point.0, pane_point.1)
			.precise(true),
	);
	rt.frame(DT);
	assert_eq!(rt.state.editor().camera().pan, [pan[0] + 10.0, pan[1] + 20.0]);
}

#[test]
fn the_status_zoom_follows_the_easing_zoom() {
	let mut rt = runtime();
	let start = rt.state.editor().camera().scale;
	rt.wheel_event(
		WheelEvent::new(0.0, -100.0)
			.at(400.0, 300.0)
			.mods(cmd())
			.precise(true),
	);
	let mut scale = start;
	for _ in 0..20 {
		rt.frame(DT);
		scale = rt.state.editor().camera().scale;
		if scale > start {
			break;
		}
	}
	assert!(scale > start, "the zoom started easing");
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "status-zoom")),
		vec![format!("{:.0}%", scale * 100.0)],
		"the status text follows the easing camera"
	);
}

fn ghost_size(rt: &Runtime<State>) -> Option<(i32, i32)> {
	let ghost = rt.state.editor().ghost()?;
	let rect = ghost.shown.first()?.rect;
	Some((rect.w, rect.h))
}

#[test]
fn digit_keys_arm_the_palette_slots_but_not_while_the_search_has_focus() {
	let mut rt = runtime();
	plain_key(&mut rt, Key::Text("2".to_owned()));
	assert_eq!(ghost_size(&rt), Some((3, 3)));
	plain_key(&mut rt, Key::Text("7".to_owned()));
	assert_eq!(ghost_size(&rt), Some((1, 1)));

	plain_key(&mut rt, Key::Escape);
	assert_eq!(ghost_size(&rt), None);
	command_key(&mut rt, 'k', cmd());
	plain_key(&mut rt, Key::Text("2".to_owned()));
	assert_eq!(ghost_size(&rt), None);
}

#[test]
fn the_route_tool_and_medium_chips_arm_the_draw_tools() {
	use protogrid_core::catalog::Layer;
	let mut rt = runtime();
	let [x, y, w, h] = rect_of(&rt, "medium-pipe");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(rt.state.editor().draw_armed(Layer::Pipe));
	assert_eq!(rt.state.editor().medium(), Layer::Pipe);

	let [x, y, w, h] = rect_of(&rt, "tool-route");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(!rt.state.editor().route_armed());

	let [x, y, w, h] = rect_of(&rt, "medium-belt");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(rt.state.editor().draw_armed(Layer::Belt));
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(!rt.state.editor().route_armed());
}

#[test]
fn dragging_with_the_belt_tool_through_the_real_input_path_connects_a_furnace_output_to_the_next_input() {
	let mut rt = runtime();
	place(&mut rt, "refining_unit_solid", 10, 10);
	place(&mut rt, "refining_unit_solid", 20, 10);
	let [x, y, w, h] = rect_of(&rt, "tool-route");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let from = at_tile(&rt, 10, 11);
	let to = at_tile(&rt, 20, 9);
	drag(&mut rt, PointerButton::Primary, from, to);
	assert_eq!(rt.state.editor().scene().conduits().len(), 1);
}

/// Selects the furnace placed at tile (20, 20) and opens its recipe picker through the card's button.
fn open_recipe_picker(rt: &mut Runtime<State>) {
	place(rt, "refining_unit_solid", 20, 20);
	plain_key(rt, Key::Escape);
	let at = at_tile(rt, 20, 20);
	click_at(rt, at, PointerButton::Primary);
	let [x, y, w, h] = rect_of(rt, "toolbar-recipe");
	click_at(rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
}

#[test]
fn the_wheel_over_the_toolbar_card_scrolls_its_recipe_list_and_not_the_canvas() {
	let mut rt = runtime();
	open_recipe_picker(&mut rt);
	let camera = rt.state.editor().camera();
	let [x, y, w, h] = rect_of(&rt, "toolbar-recipe-picker");

	rt.pointer_move(x + w / 2.0, y + h / 2.0);
	for _ in 0..30 {
		rt.frame(DT);
	}
	let first = rect_of(&rt, "toolbar-recipe-none")[1];
	rt.wheel_event(WheelEvent::new(0.0, -60.0).at(x + w / 2.0, y + h / 2.0));
	for _ in 0..30 {
		rt.frame(DT);
	}

	assert!(rect_of(&rt, "toolbar-recipe-none")[1] < first);
	assert_eq!(rt.state.editor().camera(), camera);
}

#[test]
fn the_wheel_over_the_palette_list_scrolls_it_and_not_the_canvas() {
	let mut rt = Runtime::new(State::new(None), view, WINDOW, Env::new(true, 1.0));
	rt.poll = Some(poll);
	rt.frame(0.0);
	let [x, y, w, h] = rect_of(&rt, "palette-list");
	let at = (x + w / 2.0, y + h / 2.0);
	rt.pointer_move(at.0, at.1);
	rt.frame(DT);
	let camera = rt.state.editor().camera();
	let first = rect_of(&rt, "building-electric_mining_rig")[1];
	rt.wheel_event(WheelEvent::new(0.0, -60.0).at(at.0, at.1));
	for _ in 0..30 {
		rt.frame(DT);
	}

	assert_eq!(rect_of(&rt, "building-electric_mining_rig")[1], first - 60.0);
	assert_eq!(rt.state.editor().camera(), camera);
}

#[test]
fn hovering_a_placed_facility_shows_its_card_until_the_pointer_leaves_it() {
	let mut rt = runtime();
	place(&mut rt, "refining_unit_solid", 20, 20);
	let at = at_tile(&rt, 20, 20);
	rt.pointer_move(at.0, at.1);
	rt.frame(DT);
	assert!(has_element(&rt, "hover-card"));
	let card = rect_of(&rt, "hover-card");
	let texts = texts_in(&rt, card);
	for expected in ["Refining Unit", "3x3", "5 power"] {
		assert!(texts.contains(&expected.to_owned()), "the card shows {expected}");
	}

	// A gesture hides the card even while the pointer stays over the facility.
	rt.button_down(at.0, at.1, PointerButton::Primary);
	rt.frame(DT);
	rt.pointer_move(at.0 + 8.0, at.1 + 8.0);
	rt.frame(DT);
	assert!(!has_element(&rt, "hover-card"));
	rt.button_up(at.0 + 8.0, at.1 + 8.0, PointerButton::Primary);
	rt.frame(DT);

	let ground = at_tile(&rt, 40, 45);
	rt.pointer_move(ground.0, ground.1);
	rt.frame(DT);
	assert!(!has_element(&rt, "hover-card"));
}

/// The text a user reads inside `rect`, in draw order: every text element lying within it.
fn texts_in(rt: &Runtime<State>, rect: [f32; 4]) -> Vec<String> {
	rt.elements()
		.into_iter()
		.filter(|e| {
			let [x, y, w, h] = e.rect;
			x >= rect[0] && y >= rect[1] && x + w <= rect[0] + rect[2] && y + h <= rect[1] + rect[3]
		})
		.filter_map(|e| e.text)
		.collect()
}

#[test]
fn the_status_line_reads_the_cursor_tile_the_zoom_and_the_selection() {
	let mut rt = runtime();
	place(&mut rt, "refining_unit_solid", 20, 20);
	let at = at_tile(&rt, 20, 20);
	click_at(&mut rt, at, PointerButton::Primary);

	let ground = at_tile(&rt, 40, 45);
	rt.pointer_move(ground.0, ground.1);
	rt.frame(DT);

	// 62% is the camera fitted to the sheet in the test window's default view.
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "status-tile")),
		vec!["tile".to_owned(), "40, 45".to_owned()]
	);
	assert_eq!(texts_in(&rt, rect_of(&rt, "status-zoom")), vec!["62%".to_owned()]);
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "status-sel")),
		vec!["1".to_owned(), "sel".to_owned()]
	);
}

#[test]
fn the_status_tile_clears_when_the_pointer_leaves_the_sheet() {
	let mut rt = runtime();
	let ground = at_tile(&rt, 40, 45);
	rt.pointer_move(ground.0, ground.1);
	rt.frame(DT);
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "status-tile")),
		vec!["tile".to_owned(), "40, 45".to_owned()]
	);

	// Leaving the pane drops focus without a redraw, so the tile text must be live-bound to clear
	// on its own.
	for _ in 0..20 {
		rt.frame(DT);
	}
	rt.pointer_leave();
	rt.frame(DT);
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "status-tile")),
		vec!["tile".to_owned(), "–".to_owned()]
	);
	let warnings: Vec<&String> = rt
		.live_only_warnings()
		.iter()
		.filter(|warning| warning.contains("status-tile"))
		.collect();
	assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn the_transport_bar_steps_one_second_and_reads_it() {
	let mut rt = runtime();
	let [x, y, w, h] = rect_of(&rt, "simulate-toggle");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "sim-transport"));

	let [x, y, w, h] = rect_of(&rt, "sim-1s");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "sim-clock")),
		vec!["00:01.0".to_owned()]
	);

	// The jump buttons advance ten seconds and a whole minute at once.
	let [x, y, w, h] = rect_of(&rt, "sim-10s");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "sim-clock")),
		vec!["00:11.0".to_owned()]
	);
	let [x, y, w, h] = rect_of(&rt, "sim-1m");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "sim-clock")),
		vec!["01:11.0".to_owned()]
	);

	// Reset returns the readout to zero.
	let [x, y, w, h] = rect_of(&rt, "sim-reset");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "sim-clock")),
		vec!["00:00.0".to_owned()]
	);
}

#[test]
fn the_transport_speed_stepper_steps_up_and_down() {
	let mut rt = runtime();
	plain_key(&mut rt, Key::Text("v".to_owned()));
	let speed = |rt: &Runtime<State>| rt.state.editor().ticks().expect("Simulate is on").speed();
	assert_eq!(speed(&rt), Speed::One);

	for (key, expected) in [("sim-faster", Speed::Two), ("sim-slower", Speed::One)] {
		let [x, y, w, h] = rect_of(&rt, key);
		click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
		assert_eq!(speed(&rt), expected);
	}
}

#[test]
fn shift_dot_and_comma_step_the_simulation_speed() {
	let mut rt = runtime();
	plain_key(&mut rt, Key::Text("v".to_owned()));
	let speed = |rt: &Runtime<State>| rt.state.editor().ticks().expect("Simulate is on").speed();
	assert_eq!(speed(&rt), Speed::One);

	key_with_mods(
		&mut rt,
		Key::Text(".".to_owned()),
		Mods {
			shift: true,
			..Mods::default()
		},
	);
	assert_eq!(speed(&rt), Speed::Two);
	key_with_mods(
		&mut rt,
		Key::Text(",".to_owned()),
		Mods {
			shift: true,
			..Mods::default()
		},
	);
	assert_eq!(speed(&rt), Speed::One);
}

#[test]
fn a_starved_machine_counts_on_the_transport_chip_and_jumps_to_the_sheet() {
	let mut rt = runtime();
	// A refining unit with a recipe but no input is starved only once a pylon powers it, so the
	// pylon goes down first and the search returns to the refining units.
	command_key(&mut rt, 'k', cmd());
	command_key(&mut rt, 'a', cmd());
	rt.paste("electric_pylon");
	rt.frame(DT);
	arm_from_palette(&mut rt, "electric_pylon");
	let at = at_tile(&rt, 20, 26);
	click_at(&mut rt, at, PointerButton::Primary);

	command_key(&mut rt, 'k', cmd());
	command_key(&mut rt, 'a', cmd());
	rt.paste("refining_unit_solid");
	rt.frame(DT);
	open_recipe_picker(&mut rt);
	let row = rt
		.elements()
		.into_iter()
		.find(|e| {
			e.key
				.as_deref()
				.is_some_and(|key| key.starts_with("toolbar-recipe-") && key != "toolbar-recipe-none")
		})
		.expect("a recipe is offered");
	let [x, y, w, h] = row.rect;
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	plain_key(&mut rt, Key::Text("v".to_owned()));

	let [x, y, w, h] = rect_of(&rt, "sim-1s");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(texts_in(&rt, rect_of(&rt, "sim-starved")), vec!["▲ 1".to_owned()]);
	let tint = rt
		.elements()
		.into_iter()
		.find(|element| {
			element
				.key
				.as_deref()
				.is_some_and(|key| key.starts_with("sim-tint-"))
		})
		.expect("the starved facility has a status tint");
	let scale = rt.state.editor().camera().scale;
	assert_eq!(
		(tint.rect[2].round(), tint.rect[3].round()),
		((3.0 * 16.0 * scale).round(), (3.0 * 16.0 * scale).round()),
		"the tint covers the facility, not the canvas"
	);

	let [x, y, w, h] = rect_of(&rt, "sim-starved");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "sheet-report"));
}

fn key_with_mods(rt: &mut Runtime<State>, key: Key, mods: Mods) {
	rt.key(KeyEvent { key, mods });
	rt.frame(DT);
}

/// The first key on screen that starts with `prefix`.
fn key_starting(rt: &Runtime<State>, prefix: &str) -> String {
	rt.elements()
		.into_iter()
		.filter_map(|element| element.key)
		.find(|key| key.starts_with(prefix))
		.expect("an element with the prefix is on screen")
}

/// Scrolls the right panel until `key` lies inside its visible body.
fn reveal_in_panel(rt: &mut Runtime<State>, key: &str) {
	let [px, py, pw, ph] = rect_of(rt, "panel-dock");
	let top = py + 80.0;
	let bottom = py + ph - 20.0;
	for _ in 0..40 {
		let [_, y, _, h] = rect_of(rt, key);
		if y >= top && y + h <= bottom {
			return;
		}
		let dy = if y < top { 40.0 } else { -40.0 };
		rt.wheel_event(WheelEvent::new(0.0, dy).at(px + pw / 2.0, bottom - 10.0));
		rt.frame(DT);
		rt.frame(DT);
	}
}

/// Searches the palette for `query` and places `building` at a tile, as a user would.
fn place_after_search(rt: &mut Runtime<State>, query: &str, building: &str, x: i32, y: i32) {
	command_key(rt, 'k', cmd());
	command_key(rt, 'a', cmd());
	rt.paste(query);
	rt.frame(DT);
	arm_from_palette(rt, building);
	let at = at_tile(rt, x, y);
	click_at(rt, at, PointerButton::Primary);
}

#[test]
fn the_supply_tab_edits_depot_rates_and_stashes() {
	let mut rt = plain_runtime();
	place_after_search(&mut rt, "protocol_stash", "protocol_stash", 10, 10);
	place_after_search(&mut rt, "sub_pac", "sub_pac", 20, 20);

	let [x, y, w, h] = rect_of(&rt, "tab-supply");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "supply-tab"));
	assert!(has_element(&rt, "supply-sheet-depot"));

	let [x, y, w, h] = rect_of(&rt, "supply-sheet-depot");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let depot = {
		let session = rt.state.editor().session();
		session
			.blueprint()
			.sheet(SheetId(1))
			.expect("the sheet exists")
			.depot
	};
	assert!(!depot);
	assert_eq!(
		last_op(&rt),
		Some(Op::SetSheetDepot {
			sheet: SheetId(1),
			enabled: false,
		})
	);

	let [x, y, w, h] = rect_of(&rt, "supply-rate-row-ferrium_ore");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let [x, y, w, h] = rect_of(&rt, "supply-rate-input");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert_eq!(focused_key(&rt).as_deref(), Some("supply-rate-input"));
	command_key(&mut rt, 'a', cmd());
	rt.paste("1500");
	rt.frame(DT);
	let [x, y, w, h] = rect_of(&rt, "supply-rate-apply");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let rate = {
		let session = rt.state.editor().session();
		session
			.blueprint()
			.scenario()
			.supplies
			.rates
			.get(&ItemId("ferrium_ore".to_owned()))
			.copied()
	};
	assert_eq!(rate, Some(1500.0));
	assert_eq!(
		last_op(&rt),
		Some(Op::SetSupply {
			item: ItemId("ferrium_ore".to_owned()),
			rate: Some(1500.0),
		})
	);

	assert!(has_element(&rt, "supply-stashes"));
	assert!(has_element(&rt, "supply-outlets"));
	let local = key_starting(&rt, "stash-local-");
	reveal_in_panel(&mut rt, &local);
	let [x, y, w, h] = rect_of(&rt, &local);
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let mode = {
		let session = rt.state.editor().session();
		session
			.blueprint()
			.sheets()
			.values()
			.flat_map(|sheet| sheet.facilities.values())
			.find(|facility| facility.building.0 == "protocol_stash")
			.map(|facility| facility.settings.storage_mode)
	};
	assert_eq!(mode, Some(StorageMode::Local));

	assert!(has_element(&rt, "supply-outlets"));
}

#[test]
fn the_protocol_stash_card_sets_local_without_a_variant_switch() {
	let mut rt = plain_runtime();
	place_after_search(&mut rt, "protocol_stash", "protocol_stash", 10, 10);
	assert!(has_element(&rt, "toolbar-storage"));
	assert!(!has_element(&rt, "toolbar-variant-protocol_stash"));

	let [x, y, w, h] = rect_of(&rt, "toolbar-storage-local");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let mode = {
		let session = rt.state.editor().session();
		session
			.blueprint()
			.sheets()
			.values()
			.flat_map(|sheet| sheet.facilities.values())
			.find(|facility| facility.building.0 == "protocol_stash")
			.map(|facility| facility.settings.storage_mode)
	};
	assert_eq!(mode, Some(StorageMode::Local));

	let [x, y, w, h] = rect_of(&rt, "tab-supply");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "supply-stashes"));
}

/// Runs a Spawner making iron ore for two game seconds, opens Stats and charts its item.
fn stats_chart_with_a_spawner() -> Runtime<State> {
	let mut rt = plain_runtime();
	place_after_search(&mut rt, "spawner", "spawner", 10, 10);
	assert_eq!(facilities(&rt), 1);
	assert!(has_element(&rt, "toolbar"));

	// Give the source an item and a rate directly: this test is about the stats, not the picker.
	{
		let mut session = rt.state.editor().session();
		session
			.call(
				protogrid_core::Origin::User,
				Op::Configure {
					facility: protogrid_core::FacilityId(2),
					settings: protogrid_core::Settings {
						item: Some(ItemId("ferrium_ore".to_owned())),
						..Default::default()
					},
				},
			)
			.expect("the spawner takes an item");
		session
			.call(
				protogrid_core::Origin::User,
				Op::SetSourceRate {
					facility: protogrid_core::FacilityId(2),
					rate: Some(30.0),
				},
			)
			.expect("the spawner takes a rate");
	}
	rt.frame(DT);

	let [x, y, w, h] = rect_of(&rt, "simulate-toggle");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "sim-transport"));

	for _ in 0..2 {
		let [x, y, w, h] = rect_of(&rt, "sim-1s");
		click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	}

	let [x, y, w, h] = rect_of(&rt, "tab-stats");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	assert!(has_element(&rt, "stats-tab"));
	assert!(!has_element(&rt, "stats-empty"));
	let facility = key_starting(&rt, "stats-facility-");
	assert!(has_element(&rt, &facility));
	let item = key_starting(&rt, "stats-item-");
	reveal_in_panel(&mut rt, &item);
	let [x, y, w, h] = rect_of(&rt, &item);
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	rt
}

/// The mounted facility rows of the Stats tab, keys in on-screen order.
fn mounted_facility_rows(rt: &Runtime<State>) -> Vec<String> {
	let mut rows: Vec<([f32; 4], String)> = rt
		.elements()
		.into_iter()
		.filter_map(|e| Some((e.rect, e.key?)))
		.filter(|(_, key)| {
			key.strip_prefix("stats-facility-")
				.is_some_and(|id| id.parse::<u64>().is_ok())
		})
		.collect();
	rows.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
	rows.into_iter().map(|(_, key)| key).collect()
}

#[test]
fn the_stats_facility_list_mounts_only_nearby_rows_and_scrolls_to_the_rest() {
	let mut rt = plain_runtime();
	for n in 0..40 {
		let mut session = rt.state.editor().session();
		session
			.call(
				protogrid_core::Origin::User,
				Op::Place {
					sheet: SheetId(1),
					building: BuildingId("spawner".to_owned()),
					at: Tile::new(5 * (n % 8), 5 * (n / 8)),
					rotation: Rotation::Deg0,
					recipe: None,
				},
			)
			.expect("a spawner fits on the free sheet");
	}
	rt.frame(DT);
	let [x, y, w, h] = rect_of(&rt, "simulate-toggle");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let [x, y, w, h] = rect_of(&rt, "sim-1s");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	let [x, y, w, h] = rect_of(&rt, "tab-stats");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);

	let first = mounted_facility_rows(&rt);
	assert_eq!(
		first,
		[
			"stats-facility-2",
			"stats-facility-3",
			"stats-facility-4",
			"stats-facility-5",
			"stats-facility-6",
			"stats-facility-7",
		]
	);

	let [x, y, w, h] = rect_of(&rt, "stats-facility-list");
	let at = (x + w / 2.0, y + h / 2.0);
	rt.pointer_move(at.0, at.1);
	rt.frame(DT);
	for _ in 0..8 {
		rt.wheel_event(WheelEvent::new(0.0, -300.0).at(at.0, at.1));
		for _ in 0..30 {
			rt.frame(DT);
		}
	}
	assert_eq!(
		mounted_facility_rows(&rt),
		[
			"stats-facility-31",
			"stats-facility-32",
			"stats-facility-33",
			"stats-facility-34",
			"stats-facility-35",
			"stats-facility-36",
			"stats-facility-37",
			"stats-facility-38",
			"stats-facility-39",
			"stats-facility-40",
			"stats-facility-41",
		]
	);
	assert!(!has_element(&rt, &first[0]));
}

#[test]
fn the_stats_tab_charts_items_and_clears_on_reset() {
	let mut rt = stats_chart_with_a_spawner();
	assert!(has_element(&rt, "stats-chart"));
	assert!(has_element(&rt, "stats-chart-legend"));

	let [x, y, w, h] = rect_of(&rt, "sim-reset");
	click_at(&mut rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
	rt.frame(DT);
	assert!(has_element(&rt, "stats-empty"));
	assert!(!has_element(&rt, "stats-chart"));
}

#[test]
fn the_stats_chart_reads_a_hovered_moment_and_the_settled_surplus() {
	let mut rt = stats_chart_with_a_spawner();
	assert!(has_element(&rt, "stats-chart-settled"));
	let settled = texts_in(&rt, rect_of(&rt, "stats-chart-settled")).join(" ");
	assert!(settled.contains("Settles at"), "{settled}");
	assert!(settled.contains("surplus/min"), "{settled}");

	reveal_in_panel(&mut rt, "stats-chart");
	let [x, y, w, h] = rect_of(&rt, "stats-chart");
	rt.pointer_move(x + w * 0.5, y + h * 0.5);
	rt.frame(DT);
	assert!(has_element(&rt, "stats-chart-readout"));
	let readout = texts_in(&rt, rect_of(&rt, "stats-chart-readout")).join(" ");
	for expected in ["produced", "consumed", "surplus", "stock"] {
		assert!(readout.contains(expected), "{expected} missing from {readout}");
	}

	rt.pointer_move(700.0, 400.0);
	rt.frame(DT);
	assert!(!has_element(&rt, "stats-chart-readout"));
	assert!(has_element(&rt, "stats-chart-range"));
}

#[test]
fn the_canvas_shows_no_hover_or_ghost_under_the_shell_or_the_toolbar_card() {
	let mut rt = runtime();
	open_recipe_picker(&mut rt);
	arm_from_palette(&mut rt, "refining_unit_solid");
	let ground = at_tile(&rt, 40, 45);
	rt.pointer_move(ground.0, ground.1);
	rt.frame(DT);
	assert!(rt.state.editor().hover().is_some());
	assert!(rt.state.editor().ghost().is_some());

	for key in ["tool-rail", "palette-dock", "panel-dock", "status-bar"] {
		rt.pointer_move(ground.0, ground.1);
		rt.frame(DT);
		let [x, y, w, h] = rect_of(&rt, key);
		rt.pointer_move(x + w / 2.0, y + h / 2.0);
		rt.frame(DT);
		assert_eq!(rt.state.editor().hover(), None, "{key} covers the canvas");
		assert!(rt.state.editor().ghost().is_none(), "{key} covers the canvas");
	}

	rt.pointer_move(ground.0, ground.1);
	rt.frame(DT);
	let [x, y, w, h] = rect_of(&rt, "toolbar");
	rt.pointer_move(x + w / 2.0, y + h / 2.0);
	rt.frame(DT);
	assert_eq!(rt.state.editor().hover(), None);
	assert!(rt.state.editor().ghost().is_none());
}

fn click_key(rt: &mut Runtime<State>, key: &str) {
	let [x, y, w, h] = rect_of(rt, key);
	click_at(rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
}

#[test]
fn a_skip_chip_plays_ahead_in_frames_and_shows_its_progress() {
	let mut rt = runtime();
	click_key(&mut rt, "simulate-toggle");
	click_key(&mut rt, "sim-skip-1m");
	assert!(has_element(&rt, "sim-skip-progress"));
	assert!(has_element(&rt, "sim-skip-stop"));
	assert!(
		!has_element(&rt, "sim-skip-1m"),
		"the presets give way to the progress"
	);
	assert_ne!(
		texts_in(&rt, rect_of(&rt, "sim-clock")),
		vec!["01:00.0".to_owned()],
		"a minute is 3000 ticks, more than a frame plays"
	);

	for _ in 0..4 {
		rt.frame(DT);
	}
	assert_eq!(
		texts_in(&rt, rect_of(&rt, "sim-clock")),
		vec!["01:00.0".to_owned()]
	);
	assert!(!has_element(&rt, "sim-skip-stop"));
	assert!(has_element(&rt, "sim-skip-1d"));
}

#[test]
fn the_stop_chip_cancels_a_skip_where_it_stands() {
	let mut rt = runtime();
	click_key(&mut rt, "simulate-toggle");
	click_key(&mut rt, "sim-skip-1h");
	click_key(&mut rt, "sim-skip-stop");
	assert!(has_element(&rt, "sim-skip-1h"));
	let stopped = texts_in(&rt, rect_of(&rt, "sim-clock"));
	for _ in 0..3 {
		rt.frame(DT);
	}
	assert_eq!(texts_in(&rt, rect_of(&rt, "sim-clock")), stopped);
	assert_ne!(
		stopped,
		vec!["00:00.0".to_owned()],
		"the skip had played before the stop"
	);
}

fn seed_field(rt: &Runtime<State>) -> String {
	texts_in(rt, rect_of(rt, "sim-seed")).concat()
}

#[test]
fn the_seed_field_shows_the_run_seed_and_a_typed_seed_restarts_the_run() {
	let mut rt = runtime();
	click_key(&mut rt, "simulate-toggle");
	assert_eq!(seed_field(&rt), "11400714819323198485");
	click_key(&mut rt, "sim-1m");
	assert_eq!(rt.state.editor().ticks().expect("run").state().tick, 3000);

	click_key(&mut rt, "sim-seed");
	command_key(&mut rt, 'a', primary());
	rt.paste("42");
	plain_key(&mut rt, Key::Enter);

	let run = rt.state.editor().ticks().expect("run");
	assert_eq!((run.state().seed, run.state().tick), (42, 0));
	assert_eq!(seed_field(&rt), "42");
	assert_eq!(focused_key(&rt).as_deref(), Some("sheet"));
}

#[test]
fn text_that_is_no_seed_leaves_the_run_alone_and_the_field_back_on_its_seed() {
	let mut rt = runtime();
	click_key(&mut rt, "simulate-toggle");
	click_key(&mut rt, "sim-1s");
	click_key(&mut rt, "sim-seed");
	command_key(&mut rt, 'a', primary());
	rt.paste("seven");
	plain_key(&mut rt, Key::Enter);

	let run = rt.state.editor().ticks().expect("run");
	assert_eq!((run.state().seed, run.state().tick), (11400714819323198485, 50));
	assert_eq!(seed_field(&rt), "11400714819323198485");
}

#[test]
fn the_new_seed_chip_draws_a_seed_from_the_injected_source_and_restarts_the_run() {
	let mut rt = Runtime::new(
		State::new(None).with_seed_source(|| 7_000_001),
		view,
		WINDOW,
		Env::new(true, 1.0),
	);
	rt.poll = Some(poll);
	rt.frame(0.0);
	click_key(&mut rt, "simulate-toggle");
	click_key(&mut rt, "sim-1s");
	click_key(&mut rt, "sim-seed-random");

	let run = rt.state.editor().ticks().expect("run");
	assert_eq!((run.state().seed, run.state().tick), (7_000_001, 0));
	assert_eq!(seed_field(&rt), "7000001");

	click_key(&mut rt, "sim-reset");
	assert_eq!(
		rt.state.editor().ticks().expect("run").state().seed,
		7_000_001,
		"a plain reset keeps the seed"
	);
}

#[test]
fn the_seed_controls_fit_inside_the_transport_bar() {
	let mut rt = runtime();
	click_key(&mut rt, "simulate-toggle");
	let [bar_x, _, bar_w, _] = rect_of(&rt, "sim-transport");
	for key in ["sim-seed", "sim-seed-random", "sim-skip-1d", "sim-starved"] {
		if has_element(&rt, key) {
			let [x, _, w, _] = rect_of(&rt, key);
			assert!(x >= bar_x && x + w <= bar_x + bar_w, "{key} lies inside the bar");
		}
	}
}
