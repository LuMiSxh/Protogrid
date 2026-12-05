// SPDX-License-Identifier: MPL-2.0
//! The Layers tab: the canvas layers and overlays in paint order, each with a colour swatch and an
//! eye that shows or hides it. The belt and pipe rows also mark the active medium.

use protogrid_core::catalog::Layer;
use rune::{Color, El, col, el, icon, row, text};

use crate::app::State;
use crate::input::{Command, Event, Overlay};
use crate::layers::layer_color;
use crate::ui::icons;
use crate::ui::{self, LABEL, colors, radius};

/// The eight rows, bottom to top: the canvas layers, then the overlays above them.
const ROWS: [(Overlay, &str, Option<Layer>); 8] = [
	(Overlay::Underground, "Underground", None),
	(Overlay::Gas, "Gas", None),
	(Overlay::Arrays, "Arrays", None),
	(Overlay::Belts, "Belts", Some(Layer::Belt)),
	(Overlay::Pipes, "Pipes", Some(Layer::Pipe)),
	(Overlay::Facilities, "Facilities", None),
	(Overlay::Power, "Power", None),
	(Overlay::Warnings, "Warnings", None),
];

pub fn view(s: &State) -> El {
	col()
		.key("layers-tab")
		.gap(4.0)
		.children(ROWS.map(|(overlay, name, layer)| layer_row(s, overlay, name, layer)))
}

fn layer_row(s: &State, overlay: Overlay, name: &str, layer: Option<Layer>) -> El {
	let c = colors();
	let active = layer.is_some_and(|layer| layer == s.editor.medium());
	ui::matte(radius::SM)
		.key(format!("layer-row-{}", slug(name)))
		.h(34.0)
		.child(
			row()
				.grow(1.0)
				.px(8.0)
				.gap(8.0)
				.center_y()
				.child(
					el().w(12.0)
						.h(12.0)
						.radius(2.0)
						.fill(layer.map_or(c.dim, layer_color)),
				)
				.child(
					el().w(10.0).h(12.0).center().child(
						text(if active { "▸" } else { "" })
							.font(LABEL)
							.color(layer.map_or(c.dim, layer_color)),
					),
				)
				.child(text(name).font(LABEL).color(c.text))
				.child(ui::spacer())
				.child(eye(s, overlay, name)),
		)
}

/// A compact eye toggle, lit while the layer or overlay is shown.
fn eye(s: &State, overlay: Overlay, name: &str) -> El {
	let c = colors();
	let on = s.editor.shows(overlay);
	row()
		.key(format!("layer-{}-eye", slug(name)))
		.w(24.0)
		.h(24.0)
		.center()
		.radius(radius::SM)
		.fill(if on { c.field } else { Color::TRANSPARENT })
		.border(1.0, if on { c.line } else { Color::TRANSPARENT })
		.hover_fill(c.raised)
		.press_fill(c.raised)
		.child(
			icon(if on { &icons::EYE } else { &icons::EYE_OFF }, 14.0).color(if on { c.text } else { c.dim }),
		)
		.on_press(move |s: &mut State| {
			s.editor.handle(Event::Command(Command::Toggle(overlay)));
		})
}

fn slug(name: &str) -> String {
	name.to_ascii_lowercase()
}
