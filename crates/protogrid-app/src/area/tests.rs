// SPDX-License-Identifier: MPL-2.0
use crate::app::State;
use crate::editor::{Editor, bundled_session};
use protogrid_core::catalog::BuildingId;
use protogrid_core::{Op, Origin, Rect, Rotation, SheetId, Tile};
use protogrid_mcp::SharedSession;
use rune::TextEdit;

use super::*;

fn state() -> State {
	let (session, sheet) = bundled_session().expect("bundled catalog starts a session");
	let (shared, changes) = SharedSession::new(session, || {});
	State::with_editor(Editor::new(shared, sheet, [1280.0, 1280.0]), changes)
}

#[test]
fn the_presets_are_the_gameheads_areas() {
	let names = |region| {
		presets(region)
			.iter()
			.map(|preset| (preset.name, preset.size))
			.collect::<Vec<_>>()
	};
	assert_eq!(
		names(Region::ValleyIv),
		[
			("The Hub Lv.1", 38),
			("The Hub Lv.2", 52),
			("The Hub Lv.3", 70),
			("Valley Pass Lv.3", 40),
			("Originium Science Park Lv.3", 40),
			("Power Plateau Lv.3", 40),
		]
	);
	assert_eq!(
		names(Region::Wuling),
		[
			("Wuling City Lv.3", 80),
			("Jingyu Valley Lv.3", 50),
			("Marker Stone Lv.3", 50),
			("Yinglung Pass Lv.1", 30),
			("Yinglung Pass Lv.2", 40),
			("Yinglung Pass Lv.3", 50),
			("Old Dam Lv.1", 45),
			("Old Dam Lv.2", 55),
			("Old Dam Lv.3", 65),
			("Yuanyuan Manor Farmland", 38),
		]
	);
}

#[test]
fn a_matching_square_selects_its_region_and_preset_and_anything_else_is_custom() {
	assert_eq!(
		infer(70, 70),
		(
			Region::ValleyIv,
			Some(Preset {
				name: "The Hub Lv.3",
				size: 70
			})
		)
	);
	assert_eq!(
		infer(80, 80),
		(
			Region::Wuling,
			Some(Preset {
				name: "Wuling City Lv.3",
				size: 80
			})
		)
	);
	assert_eq!(infer(99, 99), (Region::ValleyIv, None));
	assert_eq!(infer(70, 52), (Region::ValleyIv, None));
}

#[test]
fn fitting_grows_the_content_by_one_on_every_side_and_clamps() {
	let content = Rect {
		min: Tile::new(2, 3),
		w: 4,
		h: 5,
	};
	assert_eq!(fit_size(Some(content)), (6, 7));
	assert_eq!(fit_size(None), (2, 2));
	let huge = Rect {
		min: Tile::new(0, 0),
		w: 300,
		h: 300,
	};
	assert_eq!(fit_size(Some(huge)), (200, 200));
}

#[test]
fn saving_with_build_outside_adds_sixteen_tiles_on_every_side() {
	assert_eq!(resize(48, 52, false), (48, 52, 0));
	assert_eq!(resize(48, 52, true), (80, 84, 16));
}

#[test]
fn a_refused_resize_keeps_the_dialog_open_with_the_core_message() {
	let mut state = state();
	state.editor.resize_sheet(80, 80, 16).expect("the margin fits");
	state
		.editor
		.session()
		.call(
			Origin::User,
			Op::Place {
				sheet: SheetId(1),
				building: BuildingId("fluid_pump".to_owned()),
				at: Tile::new(2, 2),
				rotation: Rotation::Deg0,
				recipe: None,
			},
		)
		.expect("the pump lies in the margin");
	state.open_area();
	state.area.as_mut().expect("open").outside = false;
	state.area_width = TextEdit::new("48");
	state.area_height = TextEdit::new("48");

	state.save_area();

	let draft = state.area.as_ref().expect("the dialog stays open");
	assert_eq!(
		draft.error.as_deref(),
		Some("tile Tile { x: -14, y: -14 } is outside sheet SheetId(1)"),
		"the core message is shown"
	);
}
