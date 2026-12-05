// SPDX-License-Identifier: MPL-2.0
//! The sheet tabs in the top bar: a tab per sheet, a double-click on a tab to rename it, a mark on
//! each tab to remove it, and a "+" to add a sheet.

use protogrid_core::SheetId;
use rune::{Color, El, TextEdit, Tx, col, el, row, text};

use crate::app::State;
use crate::ui::{self, LABEL, colors, radius};

const TAB_H: f32 = 28.0;
/// The inset of the active tab's underline from its side edges.
const UNDERLINE_INSET: f32 = 8.0;

/// The tabs of the top bar: a tab per sheet of the blueprint, then the add button.
pub fn tabs(s: &State) -> El {
	let current = s.editor.sheet();
	let sheets: Vec<(SheetId, String)> = s
		.editor
		.session()
		.blueprint()
		.sheets()
		.iter()
		.map(|(&id, sheet)| (id, sheet.name.clone()))
		.collect();
	sheets
		.into_iter()
		.fold(
			row().key("sheet-tabs").gap(2.0).h(TAB_H).center_y(),
			|bar, (id, name)| bar.child(tab(s, id, name, id == current)),
		)
		.child(ui::button("sheet-add", "+").on_press(|s: &mut State| s.editor.add_sheet()))
		.child(ui::button("sheet-area", "Area…").on_press(|s: &mut State| s.open_area()))
}

/// A sheet's tab, or its name field while the sheet is being renamed. The current tab is the one
/// joined to the canvas, with an accent edge.
fn tab(s: &State, id: SheetId, name: String, current: bool) -> El {
	let c = colors();
	if s.renaming == Some(id) {
		return ui::framed(
			ui::input(&s.sheet_name, "sheet-name", "Sheet name", "")
				.on_edit(|s: &mut State| &mut s.sheet_name)
				.on_submit(|s: &mut State, _: &mut Tx| s.commit_rename())
				.on_escape(|s: &mut State, _: &mut Tx| s.renaming = None),
		)
		.w(140.0);
	}
	let body = row()
		.h(TAB_H - 2.0)
		.px(12.0)
		.gap(8.0)
		.center_y()
		.child(text(name).font(LABEL).color(if current { c.text } else { c.dim }))
		.child(
			text("×")
				.key(format!("sheet-remove-{}", id.0))
				.font(LABEL)
				.color(c.dim)
				.on_press(move |s: &mut State| s.editor.remove_sheet(id)),
		);
	col()
		.key(format!("sheet-tab-{}", id.0))
		.h(TAB_H)
		.radius(radius::SM)
		.fill(if current { c.bg } else { Color::TRANSPARENT })
		.hover_fill(if current { c.bg } else { c.raised })
		.child(body)
		.child(
			row()
				.w_full()
				.px(UNDERLINE_INSET)
				.child(el().grow(1.0).h(2.0).radius(1.0).fill(if current {
					c.accent
				} else {
					Color::TRANSPARENT
				})),
		)
		.on_press(move |s: &mut State| s.editor.select_sheet(id))
		.on_double_press(move |s: &mut State| s.begin_rename(id))
}

impl State {
	/// Starts renaming `sheet`, with its current name in the field.
	pub(crate) fn begin_rename(&mut self, sheet: SheetId) {
		let name = self
			.editor
			.session()
			.blueprint()
			.sheet(sheet)
			.map(|sheet| sheet.name.clone())
			.unwrap_or_default();
		self.sheet_name = TextEdit::new(name);
		self.renaming = Some(sheet);
	}

	/// Renames the sheet being renamed to what the field holds.
	pub(crate) fn commit_rename(&mut self) {
		if let Some(sheet) = self.renaming.take() {
			self.editor.rename_sheet(sheet, self.sheet_name.text.clone());
		}
	}
}
