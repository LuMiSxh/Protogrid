// SPDX-License-Identifier: MPL-2.0
//! The formation row and its picker.

use super::*;

use super::pickers::picker_row;

/// One array slot of a forge: its side after rotation, its current kind, and the picker button.
pub(super) fn formation_row(facility: FacilityId, slot: &FormationSlot) -> El {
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
pub(super) fn formation_picker(facility: FacilityId, slot: &FormationSlot) -> El {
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
