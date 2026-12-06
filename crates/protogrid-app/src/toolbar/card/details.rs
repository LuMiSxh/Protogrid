// SPDX-License-Identifier: MPL-2.0
//! The details section and its flow list.

use super::*;

/// What the expanded card adds: size, power, and the flows per minute.
pub(super) fn details(bar: &Toolbar, sprites: &Sprites) -> El {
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
