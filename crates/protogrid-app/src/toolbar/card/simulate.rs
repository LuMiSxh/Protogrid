// SPDX-License-Identifier: MPL-2.0
//! The Simulate-mode section: status, environment and priming rows.

use super::*;

use super::rates::rate_row;

/// The Simulate section: a dot in the status colour and its line, then for a source its rate: raised, lowered
/// or cleared by buttons, or read-only when its game data gives it.
pub(super) fn sim_section(facility: FacilityId, card: &SimCard, catalog: &Catalog) -> El {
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

/// The gas environment a facility activates, and the button that opens its picker.
pub(super) fn environment_row(facility: FacilityId, environment: &EnvironmentCard, catalog: &Catalog) -> El {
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
