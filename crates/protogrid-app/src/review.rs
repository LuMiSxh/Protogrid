// SPDX-License-Identifier: MPL-2.0
//! The Sheet window: the sheet's power budget, what it makes and uses per minute, its layout, and the
//! warnings, each of which selects and shows the facilities it names when pressed.

use protogrid_core::analysis::{Layout, Warning, analyze};
use protogrid_core::calc::{Rates, SheetThroughput, sheet_throughput};
use protogrid_core::catalog::{Catalog, Flow};
use protogrid_core::sim::{Status, TickState};
use protogrid_core::{ConduitEnd, FacilityId, Sheet, SheetId, Tile, power_report};
use rune::{Color, El, ScrollSpec, TextStyle, col, el, icon, row};

use crate::app::State;
use crate::editor::Editor;
use crate::recipes::item_name;
use crate::scene::facilities_named;
use crate::sprites::Sprites;
use crate::ui::icons;
use crate::ui::{self, Icon, NUMBER, colors, radius};

/// The power and layout counts, larger than body text so the sections scan at a glance.
const STAT: TextStyle = TextStyle::new(22.0, 600.0);

/// One warning in words, the facilities it names, and the tile to centre on when it names none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
	pub text: String,
	pub facilities: Vec<FacilityId>,
	pub tile: Option<Tile>,
}

/// What the Sheet tab draws, computed once per edit instead of on every frame.
#[derive(Debug, Clone)]
pub struct Report {
	pub power: protogrid_core::PowerReport,
	pub flow: SheetThroughput,
	pub layout: Layout,
	pub lines: Vec<Line>,
}

/// The report of the sheet the editor shows, rebuilt when that sheet or its revision changes.
#[derive(Debug, Default)]
pub struct Cache {
	key: Option<(u64, SheetId)>,
	report: Option<Report>,
}

impl Cache {
	/// Rebuilds the report when the editor moved to another sheet or revision; true when it did.
	pub fn refresh(&mut self, editor: &Editor) -> bool {
		let key = (editor.revision(), editor.sheet_id());
		if self.key == Some(key) {
			return false;
		}
		self.key = Some(key);
		self.report = build(editor);
		true
	}

	pub fn report(&self) -> Option<&Report> {
		self.report.as_ref()
	}
}

fn build(editor: &Editor) -> Option<Report> {
	let session = editor.session();
	let sheet = session.blueprint().sheet(editor.sheet_id())?;
	let catalog = session.catalog();
	let analysis = analyze(sheet, catalog);
	Some(Report {
		power: power_report(sheet, catalog),
		flow: sheet_throughput(sheet, catalog),
		layout: analysis.layout,
		lines: warning_lines_of(&analysis.warnings, sheet, catalog),
	})
}

/// The warnings of `sheet` as lines.
pub fn warning_lines(sheet: &Sheet, catalog: &Catalog) -> Vec<Line> {
	let analysis = analyze(sheet, catalog);
	warning_lines_of(&analysis.warnings, sheet, catalog)
}

fn warning_lines_of(warnings: &[Warning], sheet: &Sheet, catalog: &Catalog) -> Vec<Line> {
	warnings
		.iter()
		.map(|warning| Line {
			text: describe(warning, sheet, catalog),
			facilities: facilities_named(warning),
			tile: match warning {
				Warning::DanglingEnd { tile, .. } => Some(*tile),
				_ => None,
			},
		})
		.collect()
}

fn describe(warning: &Warning, sheet: &Sheet, catalog: &Catalog) -> String {
	let name = |facility: &FacilityId| facility_name(sheet, catalog, facility);
	match warning {
		Warning::Unpowered { facility } => format!("{} is outside power coverage", name(facility)),
		Warning::NoRecipe { facility } => format!("{} has no recipe", name(facility)),
		Warning::MissingFlow { facility, flow } => {
			let which = match flow {
				Flow::Input => "input",
				Flow::Output => "output",
			};
			format!("{} has no {which} connected", name(facility))
		}
		Warning::UnusedFeed { facility, .. } => {
			format!("{} is fed an item it does not use", name(facility))
		}
		Warning::DanglingEnd { end, tile, .. } => {
			let which = match end {
				ConduitEnd::From => "starts",
				ConduitEnd::To => "ends",
			};
			format!("A conduit {which} in nothing at ({}, {})", tile.x, tile.y)
		}
		Warning::OutsideEnvironment { facility, gas } => format!(
			"{} needs a {} environment",
			name(facility),
			item_name(catalog, gas)
		),
		Warning::EnvironmentOverlap { first, second } => format!(
			"{} and {} have overlapping environments",
			name(first),
			name(second)
		),
		Warning::EnvironmentUnfed { facility } => {
			format!("{} has no gas connected", name(facility))
		}
		Warning::MissingActivation { facility } => {
			format!("{} has no activation input connected", name(facility))
		}
		Warning::DirectContact { first, second } => format!(
			"{} port {} touches {} port {} without a belt or pipe",
			name(&first.facility),
			first.port,
			name(&second.facility),
			second.port
		),
		Warning::ConduitOutsideAic { .. } => "A belt runs outside the AIC area".to_owned(),
		Warning::FacilityOutsideAic { facility } => format!("{} is outside the AIC area", name(facility)),
		Warning::DepotSectionOrphan { facility } => {
			format!("{} has no chain back to a Depot Bus Port", name(facility))
		}
	}
}

fn facility_name(sheet: &Sheet, catalog: &Catalog, facility: &FacilityId) -> String {
	let building = sheet
		.facilities
		.get(facility)
		.and_then(|placed| catalog.building(&placed.building))
		.map_or("Facility", |def| def.name.as_str());
	format!("{building} #{}", facility.0)
}

/// The warnings that only exist while the tick simulation runs: a facility starved, clogged, overfed,
/// or waiting for its gas or activation input. Static analysis warnings stay in [`Report::lines`].
pub fn sim_warnings(state: &TickState, sheet: &Sheet, catalog: &Catalog) -> Vec<Line> {
	let mut lines = Vec::new();
	for (&facility, tick) in &state.facilities {
		let name = || facility_name(sheet, catalog, &facility);
		let text = match &tick.status {
			Status::Starved { missing } if missing.is_empty() => format!("{} is starved", name()),
			Status::Starved { missing } => {
				let items: Vec<&str> = missing.iter().map(|item| item_name(catalog, item)).collect();
				format!("{} is starved, short of {}", name(), items.join(", "))
			}
			Status::Clogged => format!("{} is clogged", name()),
			Status::Overfed => format!("{} is overfed", name()),
			Status::Environment { gas } => {
				format!(
					"{} needs an active {} environment",
					name(),
					item_name(catalog, gas)
				)
			}
			Status::Activation { item } => format!(
				"{} needs {} on its activation port",
				name(),
				item_name(catalog, item)
			),
			_ => continue,
		};
		lines.push(Line {
			text,
			facilities: vec![facility],
			tile: None,
		});
	}
	lines
}

/// The report for the sheet on the canvas: power, flow, layout and warnings, in that order.
pub fn view(s: &State) -> El {
	let Some(report) = s.review.report() else {
		return col().key("sheet-tab").grow(1.0);
	};
	let catalog = s.editor.catalog();
	let mut lines = report.lines.clone();
	if let Some(run) = s.editor.ticks() {
		let session = s.editor.session();
		if let Some(sheet) = session.blueprint().sheet(s.editor.sheet_id()) {
			lines.extend(sim_warnings(run.state(), sheet, catalog));
		}
	}
	let power = &report.power;
	col()
		.key("sheet-report")
		.gap(16.0)
		.child(section(
			"Power",
			ui::matte(radius::MD).padding(12.0).child(
				row()
					.gap(8.0)
					.child(stat("Draw", power.draw.to_string(), None))
					.child(stat("Powered", power.powered.len().to_string(), None))
					.child(stat(
						"Unpowered",
						power.unpowered.len().to_string(),
						(!power.unpowered.is_empty()).then(|| colors().danger),
					)),
			),
		))
		.child(section(
			"Flow",
			ui::matte(radius::MD).padding(12.0).child(
				row()
					.gap(14.0)
					.child(rates(
						"Made per minute",
						catalog,
						&s.sprites,
						&report.flow.produced,
					))
					.child(rule())
					.child(rates(
						"Used per minute",
						catalog,
						&s.sprites,
						&report.flow.consumed,
					)),
			),
		))
		.child(section("Layout", layout_body(&report.layout)))
		.child(warnings(&lines))
		.scroll(ScrollSpec::default())
}

fn section(title: &str, body: El) -> El {
	col().gap(6.0).child(ui::heading(title)).child(body)
}

/// One large number under its label; `tone` colours only a count that needs attention.
fn stat(label: &str, value: String, tone: Option<Color>) -> El {
	col()
		.grow(1.0)
		.gap(2.0)
		.child(ui::dim(label))
		.child(rune::text(value).font(STAT).color(tone.unwrap_or(colors().text)))
}

fn layout_body(layout: &Layout) -> El {
	ui::matte(radius::MD).padding(12.0).child(
		row()
			.gap(8.0)
			.child(stat("Facilities", layout.facilities.to_string(), None))
			.child(stat("Belt tiles", layout.belt_tiles.to_string(), None))
			.child(stat("Pipe tiles", layout.pipe_tiles.to_string(), None)),
	)
}

/// The warnings heading with its count, then one pressable card per line.
fn warnings(lines: &[Line]) -> El {
	let header = row()
		.gap(8.0)
		.center_y()
		.child(ui::heading("Warnings"))
		.children(count_badge(lines.len()));
	let body = if lines.is_empty() {
		ui::dim("Nothing looks broken.").py(2.0)
	} else {
		col()
			.gap(4.0)
			.children(lines.iter().enumerate().map(|(at, line)| warning_row(at, line)))
	};
	col().gap(6.0).child(header).child(body)
}

fn count_badge(count: usize) -> Option<El> {
	(count > 0).then(|| {
		el().h(18.0)
			.px(6.0)
			.center()
			.radius(9.0)
			.fill(ui::warning().alpha(0.16))
			.child(ui::number(count.to_string()).color(ui::warning()))
	})
}

/// One warning as a card: the mark in amber, the sentence, and the press that reveals the unit.
fn warning_row(at: usize, line: &Line) -> El {
	let ids = line.facilities.clone();
	let tile = line.tile;
	let text = line.text.clone();
	ui::matte(radius::SM)
		.key(format!("warning-{at}"))
		.role("button")
		.label(text.clone())
		.padding(8.0)
		.hover_fill(colors().raised)
		.on_press(move |s: &mut State| s.reveal(ids.clone(), tile))
		.child(
			row()
				.gap(8.0)
				.center_y()
				.child(icon(&icons::TRIANGLE_ALERT, 14.0).color(ui::warning()))
				.child(ui::label(text)),
		)
}

/// One side of the flow, item rows at their rate per minute; a side with nothing says so.
fn rates(heading: &str, catalog: &Catalog, sprites: &Sprites, rates: &Rates) -> El {
	let list = rates
		.iter()
		.fold(col().gap(6.0).child(ui::dim(heading)), |list, (item, rate)| {
			list.child(
				row()
					.gap(8.0)
					.center_y()
					.child(ui::icon(sprites, Icon::Item(item)))
					.child(ui::label(item_name(catalog, item).to_owned()))
					.child(ui::spacer())
					.child(rune::text(format!("{rate:.1}")).font(NUMBER).color(colors().text)),
			)
		});
	match rates.is_empty() {
		true => list.child(ui::dim("Nothing")),
		false => list,
	}
	.grow(1.0)
}

/// The hairline between the two flow columns.
fn rule() -> El {
	el().w(1.0).h_full().fill(colors().line)
}
