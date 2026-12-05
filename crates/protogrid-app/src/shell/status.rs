// SPDX-License-Identifier: MPL-2.0
//! The status bar along the bottom of the window: the armed tool and its medium, the cursor tile,
//! zoom and selection, then the readout or the current gesture's cues.

use protogrid_core::catalog::Layer;
use rune::{El, TextStyle, el, row, text};

use crate::app::{NoticeLevel, State};
use crate::editor::Cue;
use crate::shell::STATUS_H;
use crate::ui::{self, colors, radius};

const SMALL: TextStyle = TextStyle::new(11.0, 400.0);

/// The strip across the bottom of the window, pinned to both sides.
pub fn bar(s: &State) -> El {
	let tool = s.editor.active_tool();
	let mut bar = ui::glass_row(0.0)
		.key("status-bar")
		.role("group")
		.label("Status")
		.pin(Some(0.0), None, Some(0.0), Some(0.0))
		.w_full()
		.h(STATUS_H)
		.px(10.0)
		.gap(10.0)
		.center_y()
		.on_hover_change(|s: &mut State, hovered, _: &mut rune::Tx| s.shell.hover.status = hovered)
		.child(text(tool.name).font(SMALL).color(colors().text));
	if let Some((label, layer)) = &tool.medium {
		bar = bar.child(medium(label, *layer));
	}
	bar = bar
		.child(rule())
		.child(
			row()
				.key("status-tile")
				.h(16.0)
				.w(80.0)
				.gap(5.0)
				.center_y()
				.child(ui::dim("tile"))
				.child(ui::number(tile(s)).w(52.0)),
		)
		.child(
			row()
				.key("status-zoom")
				.h(16.0)
				.w(56.0)
				.center_y()
				.child(ui::number(zoom(s)).w(40.0).live_text(&s.zoom_live)),
		)
		.child(
			row()
				.key("status-sel")
				.h(16.0)
				.gap(5.0)
				.center_y()
				.child(ui::number(selected(s)))
				.child(ui::dim("sel")),
		);
	bar = bar.child(ui::spacer());
	if let Some(readout) = readout(s) {
		bar = bar.child(readout);
	}
	bar.child(cues(s))
}

/// The medium the armed tool draws or places, in its layer colour.
fn medium(label: &str, layer: Option<Layer>) -> El {
	let c = colors();
	let color = layer.map_or(c.dim, crate::layers::layer_color);
	row()
		.key("status-medium")
		.h(20.0)
		.px(6.0)
		.gap(5.0)
		.center_y()
		.radius(radius::SM)
		.fill(color.alpha(0.12))
		.border(1.0, color.alpha(0.55))
		.child(el().w(6.0).h(6.0).fill(color))
		.child(text(label).font(SMALL).color(c.text))
}

fn rule() -> El {
	el().w(1.0).h(14.0).fill(colors().line)
}

fn tile(s: &State) -> String {
	s.editor
		.hover()
		.map_or_else(|| "–".to_owned(), |tile| format!("{}, {}", tile.x, tile.y))
}

fn zoom(s: &State) -> String {
	crate::app::zoom_text(s.editor.camera().scale)
}

fn selected(s: &State) -> String {
	s.editor.selection().len().to_string()
}

/// The last problem or the pointer readout, in one clipped line.
fn readout(s: &State) -> Option<El> {
	let c = colors();
	match (s.problem(), s.editor.readout()) {
		(Some(problem), _) => {
			let color = match problem.level() {
				NoticeLevel::Error => c.danger,
				NoticeLevel::Warning => ui::warning(),
			};
			Some(
				text(problem.line())
					.key("status-readout")
					.font(SMALL)
					.color(color)
					.max_lines(1)
					.shrink_by(1.0)
					.truncate_fade(),
			)
		}
		(None, Some(readout)) => Some(
			text(readout)
				.key("status-readout")
				.font(SMALL)
				.color(c.dim)
				.max_lines(1)
				.shrink_by(1.0)
				.truncate_fade(),
		),
		(None, None) => None,
	}
}

/// The current gesture's key chips and verbs, right-aligned.
fn cues(s: &State) -> El {
	row()
		.key("status-cues")
		.gap(10.0)
		.center_y()
		.children(s.editor.cues().iter().map(cue))
}

fn cue(cue: &Cue) -> El {
	let c = colors();
	row()
		.h(16.0)
		.gap(4.0)
		.center_y()
		.children(cue.keys.iter().map(|key| {
			row()
				.h(16.0)
				.px(5.0)
				.center_y()
				.radius(radius::SM)
				.fill(c.field)
				.border(1.0, c.line)
				.child(text(*key).font(SMALL).color(c.text))
		}))
		.child(text(cue.does.as_str()).font(SMALL).color(c.dim))
}
