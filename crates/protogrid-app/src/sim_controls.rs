// SPDX-License-Identifier: MPL-2.0
//! The simulation's floating chrome: the bottom transport bar while Simulate is on. The top bar
//! carries the toggle that turns it on. The overlay legend floats under the top bar's right end
//! while the Power or Warnings overlay is on.

use protogrid_core::sim::{Status, TICKS_PER_SECOND};
use std::hash::{BuildHasher, RandomState};

use rune::{Color, El, TextEdit, Tx, row, text};

use crate::app::State;
use crate::input::{Command, Event, Overlay, Panel};
use crate::shell;
use crate::ticks::{Skip, TickRun};
use crate::topbar;
use crate::ui::{self, LABEL, colors, radius};

/// The transport capsule's width in screen points, which keeps it centred whatever its counts show.
const WIDTH: f32 = 1000.0;
/// The readout's width in screen points: mono characters such as `1440:00.0`.
const CLOCK_W: f32 = 84.0;
/// The time skips the bar offers: the chip's key and title, and the seconds of game time.
const SKIPS: [(&str, &str, u64); 4] = [
	("sim-skip-1m", "1m", 60),
	("sim-skip-10m", "10m", 600),
	("sim-skip-1h", "1h", 3_600),
	("sim-skip-1d", "1d", 86_400),
];
/// The seed field's width in screen points: a 17 digit seed fits.
const SEED_W: f32 = 150.0;
/// Seeds the shell draws fit 53 bits, so an agent reads one back exactly from JSON.
const DRAWN_SEED_MASK: u64 = (1 << 53) - 1;
/// The gap above the status bar in screen points.
const LIFT: f32 = 44.0;
/// The gap kept between the legend and the window or the right dock.
const MARGIN: f32 = 8.0;

/// The transport bar while Simulate runs, and the overlay legend when one is on.
pub fn view(s: &State) -> Vec<El> {
	let mut floating: Vec<El> = s
		.editor
		.ticks()
		.map(|run| transport(s, run))
		.into_iter()
		.collect();
	floating.extend(legend(s));
	floating
}

fn bottom() -> f32 {
	shell::STATUS_H + LIFT
}

/// The press handler that runs `command` on the editor.
fn press(command: Command) -> impl Fn(&mut State) {
	move |s| {
		s.editor.handle(Event::Command(command.clone()));
	}
}

fn transport(s: &State, run: &TickRun) -> El {
	let command = press;
	let speed = row()
		.key("sim-speed")
		.gap(2.0)
		.center_y()
		.child(ui::chip("sim-slower", "−", false).on_press(command(Command::TickSlower)))
		.child(
			row()
				.key("sim-speed-value")
				.w(46.0)
				.h(22.0)
				.center()
				.child(ui::number(run.speed().label())),
		)
		.child(ui::chip("sim-faster", "+", false).on_press(command(Command::TickFaster)));
	let (starved, unpowered) = counts(run);
	let [pane_w, _] = s.editor.viewport();
	let left = ((pane_w - WIDTH) / 2.0).max(0.0);
	let second = u64::from(TICKS_PER_SECOND);
	ui::glass_row(radius::LG)
		.key("sim-transport")
		.role("group")
		.label("Simulation transport")
		.pin(Some(left), None, None, Some(bottom()))
		.w(WIDTH)
		.padding(6.0)
		.gap(4.0)
		.center_y()
		.transition(ui::presence())
		.child(ui::chip("sim-reset", "⏮", false).on_press(command(Command::TickReset)))
		.child(
			ui::chip("sim-play", if run.playing() { "⏸" } else { "▶" }, run.playing())
				.on_press(command(Command::TickPlay)),
		)
		.child(ui::chip("sim-step", "⏭", false).on_press(command(Command::TickStep(1))))
		.child(ui::chip("sim-1s", "+1s", false).on_press(command(Command::TickStep(second))))
		.child(ui::chip("sim-10s", "+10s", false).on_press(command(Command::TickStep(10 * second))))
		.child(ui::chip("sim-1m", "+1m", false).on_press(command(Command::TickStep(60 * second))))
		.child(clock(run.state().tick))
		.child(speed)
		.children(skips(run.skip(), run.state().tick))
		.children(seed(s))
		.child(ui::spacer())
		.children(count("sim-starved", "▲", starved, ui::warning()))
		.children(count("sim-unpowered", "■", unpowered, colors().danger))
}

/// The skip presets, or while one runs its progress and the chip that stops it.
fn skips(skip: Option<Skip>, tick: u64) -> Vec<El> {
	let Some(skip) = skip else {
		let second = u64::from(TICKS_PER_SECOND);
		let presets = SKIPS.map(|(key, title, seconds)| {
			ui::chip(key, title, false).on_press(press(Command::TickSkip(seconds * second)))
		});
		return std::iter::once(ui::dim("Skip")).chain(presets).collect();
	};
	vec![
		row()
			.key("sim-skip-progress")
			.w(64.0)
			.center()
			.child(ui::number(format!("{}%", skip.percent(tick)))),
		ui::chip("sim-skip-stop", "■", false).on_press(press(Command::TickSkipCancel)),
	]
}

/// The run seed: its field, which resets the run on Enter, and the chip that draws a new one.
fn seed(s: &State) -> [El; 3] {
	[
		ui::dim("Seed"),
		ui::framed(
			ui::input(&s.seed_edit, "sim-seed", "Run seed", "Seed")
				.on_edit(|s: &mut State| &mut s.seed_edit)
				.on_submit(|s: &mut State, tx: &mut Tx| {
					s.submit_seed();
					tx.focus(crate::app::PANE, false);
				})
				.on_escape(|s: &mut State, tx: &mut Tx| {
					s.show_seed();
					tx.focus(crate::app::PANE, false);
				}),
		)
		.w(SEED_W),
		ui::chip("sim-seed-random", "⟳", false).on_press(|s: &mut State| s.new_seed()),
	]
}

impl State {
	/// Starts the run over from the seed typed in the field; text that is no seed is dropped.
	pub(crate) fn submit_seed(&mut self) {
		if let Ok(seed) = self.seed_edit.text.trim().parse::<u64>() {
			self.editor.handle(Event::Command(Command::TickSetSeed(seed)));
		}
		self.show_seed();
	}

	/// Starts the run over from a freshly drawn seed.
	pub(crate) fn new_seed(&mut self) {
		let seed = (self.seed_source)();
		self.editor.handle(Event::Command(Command::TickSetSeed(seed)));
		self.show_seed();
	}

	/// Puts the editor's seed in the field.
	fn show_seed(&mut self) {
		self.seed_edit = TextEdit::new(self.editor.tick_seed().to_string());
	}

	/// This state with `source` drawing the new-seed chip's seeds instead of the OS.
	pub fn with_seed_source(mut self, source: fn() -> u64) -> Self {
		self.seed_source = source;
		self
	}
}

/// A seed from the OS: the std hasher keys are drawn from it, one fresh pair per call.
pub(crate) fn os_seed() -> u64 {
	RandomState::new().hash_one(0u8) & DRAWN_SEED_MASK
}

/// The tick time as `mm:ss.d`, tabular and zero padded so the readout never changes width.
fn clock(tick: u64) -> El {
	let tenths = tick * 10 / u64::from(TICKS_PER_SECOND);
	let minutes = tenths / 600;
	let seconds = (tenths / 10) % 60;
	let tenth = tenths % 10;
	row()
		.key("sim-clock")
		.w(CLOCK_W)
		.center()
		.child(ui::number(format!("{minutes:02}:{seconds:02}.{tenth}")))
}

/// How many facilities the tick state reads as starved and as unpowered.
fn counts(run: &TickRun) -> (usize, usize) {
	run.state()
		.facilities
		.values()
		.fold((0, 0), |(starved, unpowered), facility| match facility.status {
			Status::Starved { .. } | Status::Environment { .. } | Status::Activation { .. } => {
				(starved + 1, unpowered)
			}
			Status::Unpowered => (starved, unpowered + 1),
			_ => (starved, unpowered),
		})
}

/// One aggregate count, hidden at zero; a press opens the Sheet tab where every warning jumps.
fn count(key: &str, glyph: &str, count: usize, color: Color) -> Option<El> {
	(count > 0).then(|| {
		row()
			.key(key)
			.h(20.0)
			.px(6.0)
			.center_y()
			.radius(radius::SM)
			.fill(color.alpha(0.12))
			.border(1.0, color.alpha(0.55))
			.hover_fill(color.alpha(0.2))
			.child(text(format!("{glyph} {count}")).font(LABEL).color(color))
			.on_press(|s: &mut State| s.shell.open(Panel::Sheet))
	})
}

/// The legend while the Power or Warnings overlay is on, just left of the right dock.
fn legend(s: &State) -> Option<El> {
	let power = s.editor.shows(Overlay::Power);
	let warnings = s.editor.shows(Overlay::Warnings);
	if !power && !warnings {
		return None;
	}
	let mut lines = Vec::new();
	if power {
		lines.push(legend_line(
			"Power",
			&[(ui::power_cover(), "coverage"), (colors().danger, "unpowered")],
		));
	}
	if warnings {
		lines.push(legend_line("Warnings", &[(ui::warning(), "warned")]));
	}
	let right = if s.shell.is_open(s.shell.tab()) {
		shell::RIGHT_W + 2.0 * MARGIN
	} else {
		MARGIN
	};
	Some(
		ui::glass(radius::MD)
			.key("sim-legend")
			.role("group")
			.label("Overlay legend")
			.pin(None, Some(topbar::HEIGHT + MARGIN), Some(right), None)
			.padding(4.0)
			.child(ui::matte(radius::SM).padding(7.0).gap(4.0).children(lines)),
	)
}

fn legend_line(title: &str, entries: &[(Color, &str)]) -> El {
	let mut line = row().gap(6.0).center_y().child(ui::dim(title));
	for &(color, name) in entries {
		line = line
			.child(rune::el().w(8.0).h(8.0).radius(2.0).fill(color))
			.child(ui::dim(name));
	}
	line
}
