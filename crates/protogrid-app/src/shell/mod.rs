// SPDX-License-Identifier: MPL-2.0
//! The docked shell: the tool rail and the palette on the left, the tabbed panel on the right, and
//! the status bar along the bottom. Docks are pinned to their edges; the canvas keeps filling the
//! window beneath them.

mod layers_tab;
mod status;

use protogrid_core::catalog::Layer;
use rune::{Color, El, Icon, Tx, col, el, icon, row, text};

use crate::app::State;
use crate::input::{Command, Event, Panel};
use crate::ui::icons;
use crate::ui::{self, LABEL, colors, radius};
use crate::{palette, planner, recipes, review, stats, supply, topbar};

/// The width of the tool rail.
pub const RAIL_W: f32 = 48.0;
/// The width of the palette column.
pub const PALETTE_W: f32 = 264.0;
/// The width of the right-hand panel.
pub const RIGHT_W: f32 = 480.0;
/// The height of the status bar.
pub const STATUS_H: f32 = 28.0;
/// The gap kept between a dock and the window's edges.
const MARGIN: f32 = 8.0;
/// The tools of the rail, in order: their key, label, icon, tooltip description and the command
/// they arm.
type ToolSpec = (
	&'static str,
	&'static str,
	&'static Icon,
	&'static str,
	fn() -> Command,
);

const TOOLS: [ToolSpec; 3] = [
	(
		"tool-comment",
		"Note",
		&icons::MESSAGE_SQUARE_TEXT,
		"Comment on the sheet",
		|| Command::ArmComment,
	),
	(
		"tool-pair",
		"Link",
		&icons::LINK_2,
		"Link an underground inlet and outlet",
		|| Command::ArmPair,
	),
	(
		"tool-focus",
		"Focus",
		&icons::FOCUS,
		"Mark a temporary focus area for agents",
		|| Command::ArmFocus,
	),
];
/// The tabs of the right-hand panel, in strip order.
const RIGHT_TABS: [Panel; 6] = [
	Panel::Plan,
	Panel::Recipes,
	Panel::Supply,
	Panel::Stats,
	Panel::Sheet,
	Panel::Layers,
];

/// Which docks are expanded, the active right tab, and the forms the docked views keep between frames.
pub struct Shell {
	pub(crate) plan: planner::Form,
	pub(crate) recipes: recipes::Browser,
	pub(crate) supply: supply::Form,
	pub(crate) stats: stats::Page,
	palette: bool,
	panel: bool,
	status: bool,
	tab: Panel,
	hover: Hover,
}

/// Whether the pointer is over a docked surface, so the canvas stands aside.
#[derive(Default)]
struct Hover {
	rail: bool,
	palette: bool,
	panel: bool,
	status: bool,
}

impl Hover {
	fn any(&self) -> bool {
		self.rail || self.palette || self.panel || self.status
	}
}

impl Default for Shell {
	fn default() -> Shell {
		Shell {
			plan: planner::Form::default(),
			recipes: recipes::Browser::default(),
			supply: supply::Form::default(),
			stats: stats::Page::default(),
			palette: true,
			panel: true,
			status: true,
			tab: Panel::Plan,
			hover: Hover::default(),
		}
	}
}

impl Shell {
	/// Whether `panel` shows: the palette and the right panel are expanded, a right tab is the
	/// active one of an expanded panel, and the status bar is expanded.
	pub fn is_open(&self, panel: Panel) -> bool {
		match panel {
			Panel::Palette => self.palette,
			Panel::Controls => self.status,
			right => self.panel && self.tab == right,
		}
	}

	/// The tab the right-hand panel shows.
	pub fn tab(&self) -> Panel {
		self.tab
	}

	/// Collapses `panel` when it is expanded, or expands it: a right tab that is already active
	/// collapses the panel, while another one switches the tab in place.
	pub fn toggle(&mut self, panel: Panel) {
		match panel {
			Panel::Palette => {
				self.palette = !self.palette;
				self.hover.palette &= self.palette;
			}
			Panel::Controls => self.status = !self.status,
			right => {
				if self.panel && self.tab == right {
					self.panel = false;
					self.hover.panel = false;
				} else {
					self.tab = right;
					self.panel = true;
				}
			}
		}
	}

	/// Collapses the right-hand panel or expands it on its active tab, leaving the tab alone.
	pub fn toggle_panel(&mut self) {
		self.panel = !self.panel;
		self.hover.panel &= self.panel;
	}

	/// Opens `panel`: the palette and the status bar turn on, and a right-hand tab opens the right
	/// panel on it, so a chip that names a problem can show the list that jumps to it.
	pub fn open(&mut self, panel: Panel) {
		match panel {
			Panel::Palette => self.palette = true,
			Panel::Controls => self.status = true,
			right => {
				self.panel = true;
				self.tab = right;
			}
		}
	}

	/// Whether the pointer is over any docked surface.
	pub fn over_shell(&self) -> bool {
		self.hover.any()
	}

	/// Whether `at` (window points) lies on a docked surface. A palette drag captures the pointer,
	/// so Rune keeps the row hovered and the hover flags above still name the palette; this answers
	/// from the dock geometry instead, for the release that decides where the building lands.
	pub fn covers(&self, at: [f32; 2], viewport: [f32; 2]) -> bool {
		let [x, y] = at;
		if y < topbar::HEIGHT || (self.status && y > viewport[1] - STATUS_H) {
			return true;
		}
		let (top, bottom) = (self::top(), viewport[1] - self::bottom());
		if !(top..=bottom).contains(&y) {
			return false;
		}
		if (MARGIN..MARGIN + RAIL_W).contains(&x) {
			return true;
		}
		let palette_left = MARGIN + RAIL_W + MARGIN;
		if self.palette && (palette_left..palette_left + PALETTE_W).contains(&x) {
			return true;
		}
		let panel_left = viewport[0] - MARGIN - RIGHT_W;
		self.panel && (panel_left..=viewport[0] - MARGIN).contains(&x)
	}
}

/// The docked chrome, drawn over the canvas: the rail, the docks that are expanded, and the status
/// bar.
pub fn view(s: &State) -> Vec<El> {
	let expander = |key: &str, mark: &'static Icon, panel: Panel| {
		el().pin(
			Some(if panel == Panel::Palette {
				MARGIN + RAIL_W + MARGIN
			} else {
				s.editor.viewport()[0] - MARGIN - 24.0
			}),
			Some(top()),
			None,
			None,
		)
		.child(collapse(key, mark, panel).w(24.0).h(24.0))
	};
	let mut chrome = vec![rail(s)];
	chrome.push(match s.shell.is_open(Panel::Palette) {
		true => palette_dock(s),
		false => expander("collapse-palette", &icons::CHEVRON_RIGHT, Panel::Palette),
	});
	chrome.push(match s.shell.is_open(s.shell.tab()) {
		true => panel_dock(s),
		false => expander("collapse-panel", &icons::CHEVRON_LEFT, Panel::Plan),
	});
	if s.shell.is_open(Panel::Controls) {
		chrome.push(status::bar(s));
	}
	chrome
}

fn top() -> f32 {
	topbar::HEIGHT + MARGIN
}

fn bottom() -> f32 {
	STATUS_H + MARGIN
}

/// The vertical rail of tools, pinned under the top bar against the left edge.
fn rail(s: &State) -> El {
	let tools = TOOLS.into_iter().fold(
		col().gap(4.0),
		|rail, (key, title, mark, description, command)| {
			let armed = match command() {
				Command::ArmComment => s.editor.comment_armed(),
				Command::ArmPair => s.editor.pair_armed(),
				Command::ArmFocus => s.editor.focus_armed(),
				_ => false,
			};
			let action = match command() {
				Command::ArmComment => "comment",
				Command::ArmPair => "pair_underground",
				Command::ArmFocus => "focus_area",
				_ => "",
			};
			let help = with_chord(s.editor.keymap(), action, description);
			rail.child(
				tool_button(key, title, mark, armed, help).on_press(move |s: &mut State| {
					let command = if armed { Command::Cancel } else { command() };
					s.editor.handle(Event::Command(command));
				}),
			)
		},
	);
	ui::glass(radius::MD)
		.key("tool-rail")
		.role("toolbar")
		.label("Tools")
		.pin(Some(MARGIN), Some(top()), None, Some(bottom()))
		.w(RAIL_W)
		.padding(4.0)
		.gap(4.0)
		.on_hover_change(|s: &mut State, hovered, _: &mut Tx| s.shell.hover.rail = hovered)
		.child(draw_tools(s))
		.child(ui::separator())
		.child(tools)
		.child(ui::spacer())
		.child(ui::separator())
		.child(
			tool_button(
				"tool-settings",
				"Settings",
				&icons::SETTINGS,
				false,
				with_chord(s.editor.keymap(), "settings", "Open settings"),
			)
			.on_press(|s: &mut State| s.open_settings()),
		)
		.child(
			tool_button(
				"tool-help",
				"Help",
				&icons::CIRCLE_HELP,
				false,
				"Show every shortcut".to_owned(),
			)
			.on_press_tx(|s: &mut State, tx: &mut Tx| s.open_help(tx)),
		)
}

/// The drawing tools as one group: the generic route button and a button per medium, each with its
/// layer tint and a small icon.
fn draw_tools(s: &State) -> El {
	let c = colors();
	let active = s.editor.medium();
	let armed = s.editor.route_armed();
	let route_help = format!(
		"Draw a belt or pipe route (Belt {}, Pipe {})",
		chord_or(s.editor.keymap(), "draw_belt"),
		chord_or(s.editor.keymap(), "draw_pipe")
	);
	col()
		.key("draw-tools")
		.w(40.0)
		.padding(1.0)
		.gap(2.0)
		.radius(radius::SM)
		.fill(c.field)
		.border(1.0, c.line)
		.child(
			draw_button(
				"tool-route",
				"Route",
				&icons::ROUTE,
				armed,
				None,
				false,
				route_help,
			)
			.on_press(|s: &mut State| {
				let command = if s.editor.route_armed() {
					Command::Cancel
				} else {
					Command::ArmDraw(s.editor.medium())
				};
				s.editor.handle(Event::Command(command));
			}),
		)
		.children([Layer::Belt, Layer::Pipe].map(|layer| {
			let key = match layer {
				Layer::Belt => "medium-belt",
				Layer::Pipe => "medium-pipe",
			};
			let mark = match layer {
				Layer::Belt => &icons::MOVE_RIGHT,
				Layer::Pipe => &icons::CYLINDER,
			};
			let help = match layer {
				Layer::Belt => with_chord(s.editor.keymap(), "draw_belt", "Draw a belt line"),
				Layer::Pipe => with_chord(s.editor.keymap(), "draw_pipe", "Draw a pipe line"),
			};
			draw_button(
				key,
				title_of(layer),
				mark,
				armed && active == layer,
				Some(crate::layers::layer_color(layer)),
				true,
				help,
			)
			.on_press(move |s: &mut State| {
				let command = if s.editor.draw_armed(layer) {
					Command::Cancel
				} else {
					Command::ArmDraw(layer)
				};
				s.editor.handle(Event::Command(command));
			})
		}))
}

fn chord_or(keymap: &crate::keymap::Keymap, action: &str) -> String {
	keymap
		.chord_of(action)
		.map_or_else(|| "unbound".to_owned(), |chord| chord.label())
}

/// A description with the action's current chord in brackets, or just the description when the
/// action is unbound.
fn with_chord(keymap: &crate::keymap::Keymap, action: &str, description: &str) -> String {
	match keymap.chord_of(action) {
		Some(chord) => format!("{description} ({})", chord.label()),
		None => description.to_owned(),
	}
}

fn draw_button(
	key: &str,
	title: &str,
	mark: &'static Icon,
	lit: bool,
	accent: Option<rune::Color>,
	caption: bool,
	help: String,
) -> El {
	let c = colors();
	let accent = accent.unwrap_or(c.accent);
	let button = col()
		.key(key)
		.w(38.0)
		.h(38.0)
		.center()
		.gap(1.0)
		.radius(radius::SM)
		.fill(if lit {
			accent.alpha(0.12)
		} else {
			Color::TRANSPARENT
		})
		.border(1.0, if lit { accent } else { Color::TRANSPARENT })
		.hover_fill(if lit { accent.alpha(0.18) } else { c.raised })
		.press_fill(c.raised)
		.label(title)
		.help(help)
		.child(icon(mark, if caption { 13.0 } else { 18.0 }).color(if lit { accent } else { c.dim }));
	if caption {
		button.child(text(title).font(LABEL).color(if lit { c.text } else { c.dim }))
	} else {
		button
	}
}

fn title_of(layer: Layer) -> &'static str {
	match layer {
		Layer::Belt => "Belt",
		Layer::Pipe => "Pipe",
	}
}

/// One square tool button: a Lucide icon in the armed tint, its name the accessible label and its
/// description the visible tooltip.
fn tool_button(key: &str, title: &str, mark: &'static Icon, lit: bool, help: String) -> El {
	let c = colors();
	el().key(key)
		.w(40.0)
		.h(40.0)
		.center()
		.radius(radius::SM)
		.fill(if lit { c.accent.alpha(0.10) } else { c.field })
		.border(1.0, if lit { c.accent } else { c.line })
		.hover_fill(if lit { c.accent.alpha(0.16) } else { c.raised })
		.press_fill(c.raised)
		.label(title)
		.help(help)
		.child(icon(mark, 18.0).color(if lit { c.text } else { c.dim }))
}

/// The palette as a docked column beside the rail: a glass frame with the list in a matte card.
fn palette_dock(s: &State) -> El {
	ui::glass(radius::LG)
		.key("palette-dock")
		.role("dialog")
		.label("Palette")
		.pin(Some(MARGIN + RAIL_W + MARGIN), Some(top()), None, Some(bottom()))
		.w(PALETTE_W)
		.padding(8.0)
		.gap(4.0)
		.on_hover_change(|s: &mut State, hovered, _: &mut Tx| s.shell.hover.palette = hovered)
		.child(
			row()
				.key("palette-head")
				.h(20.0)
				.px(2.0)
				.center_y()
				.child(ui::spacer())
				.child(collapse("collapse-palette", &icons::CHEVRON_LEFT, Panel::Palette)),
		)
		.child(
			ui::matte(radius::MD)
				.padding(10.0)
				.grow(1.0)
				.min_h(0.0)
				.child(palette::view(s)),
		)
}

/// The right-hand panel docked to the right edge: its title, tab strip and the active tab's body.
fn panel_dock(s: &State) -> El {
	ui::glass(radius::LG)
		.key("panel-dock")
		.role("dialog")
		.label(title(s.shell.tab()))
		.pin(None, Some(top()), Some(MARGIN), Some(bottom()))
		.w(RIGHT_W)
		.padding(8.0)
		.gap(4.0)
		.on_hover_change(|s: &mut State, hovered, _: &mut Tx| s.shell.hover.panel = hovered)
		.child(
			row()
				.h(24.0)
				.px(4.0)
				.center_y()
				.child(ui::title(title(s.shell.tab())).key("panel-title"))
				.child(ui::spacer())
				.child(collapse("collapse-panel", &icons::CHEVRON_RIGHT, Panel::Plan)),
		)
		.child(ui::tabs(
			"right-tabs",
			RIGHT_TABS.map(|panel| {
				ui::tab(
					format!("tab-{}", key(panel)),
					title(panel),
					s.shell.tab() == panel,
				)
				.on_press(move |s: &mut State| s.shell.toggle(panel))
			}),
		))
		.child(
			ui::matte(radius::MD)
				.padding(10.0)
				.grow(1.0)
				.min_h(0.0)
				.child(body(s, s.shell.tab())),
		)
}

fn body(s: &State, panel: Panel) -> El {
	match panel {
		Panel::Plan => planner::view(s),
		Panel::Recipes => recipes::view(s),
		Panel::Supply => supply::view(s),
		Panel::Stats => stats::view(s),
		Panel::Sheet => review::view(s),
		Panel::Layers => layers_tab::view(s),
		Panel::Palette | Panel::Controls => planner::view(s),
	}
}

/// A small chevron that collapses or expands a dock.
fn collapse(key: &str, mark: &'static Icon, panel: Panel) -> El {
	let c = colors();
	row()
		.key(key)
		.w(20.0)
		.h(20.0)
		.center()
		.radius(radius::SM)
		.fill(c.field)
		.border(1.0, c.line)
		.hover_fill(c.raised)
		.press_fill(c.raised)
		.child(icon(mark, 14.0).color(c.dim))
		.on_press(move |s: &mut State| match panel {
			Panel::Palette => s.shell.toggle(Panel::Palette),
			_ => s.shell.toggle_panel(),
		})
}

fn key(panel: Panel) -> &'static str {
	match panel {
		Panel::Palette => "palette",
		Panel::Plan => "plan",
		Panel::Recipes => "recipes",
		Panel::Supply => "supply",
		Panel::Stats => "stats",
		Panel::Sheet => "sheet",
		Panel::Layers => "layers",
		Panel::Controls => "controls",
	}
}

fn title(panel: Panel) -> &'static str {
	match panel {
		Panel::Palette => "Palette",
		Panel::Plan => "Plan",
		Panel::Recipes => "Recipes",
		Panel::Supply => "Supply",
		Panel::Stats => "Stats",
		Panel::Sheet => "Sheet",
		Panel::Layers => "Layers",
		Panel::Controls => "Status",
	}
}

#[cfg(test)]
mod tests;
