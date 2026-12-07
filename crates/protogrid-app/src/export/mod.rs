// SPDX-License-Identifier: MPL-2.0
//! Exporting the sheet as a PNG: a framed capture of the canvas with an optional statistics panel
//! that names what the sheet needs and makes per minute, and over an hour.

use std::time::Duration;

use protogrid_core::PowerReport;
use protogrid_core::analysis::Layout;
use protogrid_core::calc::Rates;
use protogrid_core::catalog::{Catalog, ItemId};
#[cfg(not(target_arch = "wasm32"))]
use rune::FileDialogOptions;
use rune::{CaptureError, El, FramePixels, Tx, col, el, row, text};

use crate::app::{State, notice_error};
use crate::camera::{Camera, rect_world};
use crate::recipes::item_name;
use crate::sprites::Sprites;
use crate::ui::{self, Icon, NUMBER, colors, radius};

/// The height of the band naming the sheet, in screen points.
const HEADER_H: f32 = 56.0;
/// The width of the statistics column, in screen points.
const STATS_W: f32 = 340.0;
/// The space kept around the sheet in the export framing, in screen points.
const MARGIN: f32 = 24.0;
/// How far the export framing may zoom in when the sheet is small.
const MAX_SCALE: f32 = 3.0;
/// A row's height in the flow tables, in screen points.
const ROW_H: f32 = 18.0;
/// How long the editor's chrome takes to leave before the export frame is captured, in seconds.
const SETTLE: f64 = 0.45;
/// How long a capture waits for the sprites to decode after the chrome has settled, in seconds.
const SPRITE_WAIT: f64 = 3.0;
/// How often the export checks the sprites still decoding, in milliseconds.
const SPRITE_POLL: u64 = 50;

/// What the export dialog holds between frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
	/// Whether the statistics column is part of the image.
	pub stats: bool,
}

impl Default for Options {
	fn default() -> Options {
		Options { stats: true }
	}
}

/// A capture in flight: the export layout is on screen and its pixels are being read back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Run {
	options: Options,
	previous: Camera,
	/// The app clock at which the settled export frame is captured.
	capture_at: f64,
	/// Whether the capture has been queued; it answers once, on a later frame.
	requested: bool,
}

/// One item's row in the statistics column: its name and both time bases.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FlowRow {
	pub item: ItemId,
	pub name: String,
	/// Items per minute.
	pub rate: f64,
	/// Items over the exported hour.
	pub hour: f64,
}

/// The rows of one flow table, the largest rate first; items without a catalog entry are named by id.
pub(super) fn flow_rows(catalog: &Catalog, rates: &Rates) -> Vec<FlowRow> {
	let mut rows: Vec<FlowRow> = rates
		.iter()
		.filter(|(_, rate)| **rate > 0.0)
		.map(|(item, rate)| FlowRow {
			item: item.clone(),
			name: item_name(catalog, item).to_owned(),
			rate: *rate,
			hour: *rate * 60.0,
		})
		.collect();
	rows.sort_by(|a, b| b.rate.total_cmp(&a.rate).then_with(|| a.name.cmp(&b.name)));
	rows
}

impl State {
	/// Opens the export dialog with the statistics column on.
	pub(crate) fn open_export(&mut self) {
		self.export = Some(Options::default());
	}

	/// The sheet's camera fitted into the room the export chrome leaves, ready for the capture.
	fn frame_export(&mut self) {
		let Some(run) = self.exporting else {
			return;
		};
		let pane = self.editor.viewport();
		let viewport = [
			pane[0] - if run.options.stats { STATS_W } else { 0.0 },
			pane[1] - HEADER_H,
		];
		let target = self
			.editor
			.content_bounds()
			.map_or_else(|| self.editor.sheet_world(), rect_world);
		let camera = Camera::framing(target, viewport, MARGIN, MAX_SCALE).panned([0.0, HEADER_H]);
		self.editor.set_camera(camera);
		self.show_camera();
	}

	/// Closes the dialog and captures the framed sheet for the save dialog.
	pub(crate) fn export_image(&mut self, tx: &mut Tx) {
		let Some(options) = self.export.take() else {
			return;
		};
		if self.editor.content_bounds().is_none() {
			self.notice = Some(
				notice_error("There is nothing to export yet")
					.with_hint("Place a facility or draw a belt before exporting the sheet."),
			);
			return;
		}
		self.review.refresh(&self.editor);
		let run = Run {
			options,
			previous: self.editor.camera(),
			capture_at: tx.clock() + SETTLE,
			requested: false,
		};
		self.exporting = Some(run);
		self.frame_export();
		tx.wake_after(Duration::from_secs_f64(SETTLE));
	}

	/// Queues the capture once the editor's chrome has faded out; true while the export runs.
	pub(crate) fn advance_export(&mut self, seconds: f64, tx: &mut Tx) -> bool {
		let Some(run) = &mut self.exporting else {
			return false;
		};
		if run.requested {
			return false;
		}
		if seconds < run.capture_at {
			return false;
		}
		if !self.sprites.ready() && seconds < run.capture_at + SPRITE_WAIT {
			tx.wake_after(Duration::from_millis(SPRITE_POLL));
			return false;
		}
		run.requested = true;
		tx.capture_frame(|s: &mut State, result, tx| s.finish_export(result, tx));
		true
	}

	/// Hands the captured pixels to the platform's save path and restores the editor.
	fn finish_export(&mut self, result: Result<FramePixels, CaptureError>, tx: &mut Tx) {
		#[cfg(target_arch = "wasm32")]
		let _ = tx;
		if self.exporting.is_none() {
			return;
		}
		let png = match result {
			Ok(pixels) => match pixels.to_png() {
				Some(png) => png,
				None => {
					self.notice = Some(notice_error("The exported frame is empty"));
					self.end_export();
					return;
				}
			},
			Err(error) => {
				self.notice = Some(notice_error(format!("Cannot capture the sheet: {error}")));
				self.end_export();
				return;
			}
		};
		let name = self.export_file_name();
		#[cfg(target_arch = "wasm32")]
		{
			crate::web::download(&name, "image/png", &png);
			self.end_export();
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			let options = FileDialogOptions {
				title: "Export sheet as PNG".into(),
				file_name: Some(name),
				..FileDialogOptions::default()
			}
			.filter("PNG image", &["png"]);
			tx.save_file(options, move |s: &mut State, result, _: &mut Tx| {
				match result {
					Ok(Some(path)) => match std::fs::write(&path, &png) {
						Ok(()) => s.notice = None,
						Err(error) => {
							s.notice = Some(notice_error(format!("cannot write {}: {error}", path.display())))
						}
					},
					Ok(None) => {}
					Err(error) => s.notice = Some(notice_error(error.to_string())),
				}
				s.end_export();
			});
		}
	}

	/// Restores the camera and the normal chrome after a capture, however it ended.
	pub(crate) fn end_export(&mut self) {
		let Some(run) = self.exporting.take() else {
			return;
		};
		self.editor.set_camera(run.previous);
		self.show_camera();
	}

	/// The PNG's suggested name: the sheet's, with the characters a file name cannot keep removed.
	fn export_file_name(&self) -> String {
		let sheet = self
			.editor
			.session()
			.blueprint()
			.sheet(self.editor.sheet_id())
			.map(|sheet| sheet.name.clone());
		let name = sheet.as_deref().unwrap_or("sheet");
		let slug: String = name
			.chars()
			.map(|c| {
				if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') {
					c
				} else {
					'-'
				}
			})
			.collect();
		let slug = slug.trim().replace(' ', "-");
		let slug = if slug.is_empty() { "sheet".to_owned() } else { slug };
		format!("{slug}-blueprint.png")
	}
}

/// The export dialog: the statistics switch and the save button.
pub fn dialog(s: &State) -> El {
	let Some(options) = s.export else {
		return el();
	};
	let c = colors();
	ui::glass(radius::LG)
		.key("export-dialog")
		.role("dialog")
		.label("Export sheet")
		.absolute(300.0, 64.0)
		.w(440.0)
		.padding(12.0)
		.gap(8.0)
		.modal(true, |s: &mut State| s.export = None)
		.child(ui::heading("Export sheet as PNG"))
		.child(
			ui::label(
				"The image frames everything on this sheet. Statistics add a column with what it needs and makes per minute, and over an hour.",
			)
			.w_full()
			.wrap_anywhere(),
		)
		.child(
			ui::toggle("export-stats", "Include statistics", options.stats).on_press(|s: &mut State| {
				if let Some(options) = &mut s.export {
					options.stats = !options.stats;
				}
			}),
		)
		.child(
			row()
				.gap(8.0)
				.center_y()
				.child(ui::spacer())
				.child(ui::button("export-close", "Cancel").on_press(|s: &mut State| s.export = None))
				.child(
					ui::button("export-save", "Save PNG")
						.on_press_tx(|s: &mut State, tx: &mut Tx| s.export_image(tx)),
				),
		)
		.child(
			text("Export keeps the sheet's notes, belts, pipes and grid, not the editor's chrome.")
				.font(ui::LABEL)
				.color(c.dim)
				.wrap_anywhere(),
		)
}

/// The scene the capture sees: the sheet canvas under a title band, with the statistics column when
/// the export asks for it.
pub fn frame(s: &State, canvas: El) -> El {
	let Some(run) = &s.exporting else {
		return canvas;
	};
	let pane = s.editor.viewport();
	let mut root = el()
		.key("export-frame")
		.w_full()
		.h_full()
		.fill(colors().bg)
		.child(canvas);
	root = root.child(header(s, pane[0]));
	if run.options.stats {
		root = root.child(statistics(s, pane));
	}
	root
}

fn header(s: &State, width: f32) -> El {
	let c = colors();
	el().key("export-header")
		.absolute(0.0, 0.0)
		.size(width, HEADER_H)
		.px(20.0)
		.gap(12.0)
		.center_y()
		.fill(c.panel)
		.border_sides([0.0, 0.0, 1.0, 0.0], c.line)
		.child(
			row()
				.gap(8.0)
				.center_y()
				.child(ui::title("Protogrid"))
				.child(el().w(1.0).h(16.0).fill(c.line))
				.child(ui::heading(&sheet_name(s)))
				.child(ui::dim("Arknights: Endfield blueprint")),
		)
}

/// The name of the sheet the editor shows, or an empty line when it has none.
fn sheet_name(s: &State) -> String {
	s.editor
		.session()
		.blueprint()
		.sheet(s.editor.sheet_id())
		.map(|sheet| sheet.name.clone())
		.unwrap_or_default()
}

fn statistics(s: &State, pane: [f32; 2]) -> El {
	let Some(report) = s.review.report() else {
		return el();
	};
	let catalog = s.editor.catalog();
	let c = colors();
	let body = col()
		.key("export-stats-panel")
		.w_full()
		.gap(12.0)
		.child(ui::heading("Statistics"))
		.child(ui::dim("Steady-state rates at full supply.").wrap_anywhere())
		.child(flow_section(
			"Needed",
			&s.sprites,
			catalog,
			&report.flow.consumed,
			"export-needed",
		))
		.child(flow_section(
			"Made",
			&s.sprites,
			catalog,
			&report.flow.produced,
			"export-made",
		))
		.child(facts(&report.power, &report.layout))
		.child(
			text("Per hour is the per-minute rate times 60; belt fill and machine warm-up are not included.")
				.font(ui::LABEL)
				.color(c.dim)
				.wrap_anywhere(),
		);
	el().key("export-stats")
		.absolute((pane[0] - STATS_W).max(0.0), HEADER_H)
		.size(STATS_W.min(pane[0]), (pane[1] - HEADER_H).max(0.0))
		.padding(16.0)
		.gap(12.0)
		.fill(c.panel)
		.border_sides([1.0, 0.0, 0.0, 0.0], c.line)
		.child(body)
}

/// One flow table: the items and their rate per minute and over an hour.
fn flow_section(heading: &str, sprites: &Sprites, catalog: &Catalog, rates: &Rates, key: &str) -> El {
	let rows = flow_rows(catalog, rates);
	let mut table = col().key(key).gap(1.0).child(ui::heading(heading)).child(
		row()
			.h(16.0)
			.center_y()
			.child(ui::dim("Item").grow(1.0))
			.child(ui::dim("per min").w(60.0))
			.child(ui::dim("per hour").w(70.0)),
	);
	for FlowRow {
		item,
		name,
		rate,
		hour,
	} in rows
	{
		table = table.child(
			row()
				.h(ROW_H)
				.gap(6.0)
				.center_y()
				.child(ui::icon_sized(sprites, Icon::Item(&item), 14.0))
				.child(ui::label(name).grow(1.0))
				.child(ui::number(format!("{rate:.1}")).w(60.0))
				.child(ui::number(format!("{hour:.0}")).w(70.0)),
		);
	}
	if rates.values().all(|rate| *rate <= 0.0) {
		table = table.child(ui::dim("Nothing"));
	}
	table
}

/// The power and size counts under the flow tables.
fn facts(power: &PowerReport, layout: &Layout) -> El {
	let mut facts = row().w_full().gap(8.0);
	for (label, value) in [
		("Facilities", layout.facilities.to_string()),
		("Power draw", power.draw.to_string()),
		("Area", format!("{} tiles", layout.area)),
	] {
		facts = facts.child(
			col()
				.grow(1.0)
				.gap(2.0)
				.child(ui::dim(label))
				.child(text(value).font(NUMBER).color(colors().text)),
		);
	}
	facts
}

#[cfg(test)]
mod tests;
