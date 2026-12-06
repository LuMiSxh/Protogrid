// SPDX-License-Identifier: MPL-2.0
//! The depot outlet rows.

use super::*;

/// One row per output belt port of a PAC: its item, and the button that opens that port's picker.
pub(super) fn outlet_rows(facility: FacilityId, outlets: &OutletCard, sprites: &Sprites) -> El {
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
