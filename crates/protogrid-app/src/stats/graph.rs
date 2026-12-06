// SPDX-License-Identifier: MPL-2.0
//! The trend graph, its hover and settled readouts, and the exponential average behind them.

use protogrid_core::sim::TICKS_PER_SECOND;
use rune::{Color, El, LineCap, Shape, canvas_with, col, el, row};

use crate::app::State;
use crate::recipes::item_name;
use crate::ui::{self, colors};

use super::history::ItemPoint;
use super::{clock, green, signed, stock_text};

/// The line chart's height in screen points.
const CHART_H: f32 = 180.0;

/// The chart's horizontal and vertical padding, in screen points.
const CHART_PAD_X: f32 = 4.0;

const CHART_PAD_Y: f32 = 6.0;

/// The time constant of the graph's exponential average, in seconds. A batch machine's one-second
/// samples alternate between zero and a burst, so the trend needs a smoother longer than the sample
/// spacing while staying responsive to a real rate change.
const TREND_SECONDS: f64 = 20.0;

/// How many seconds of history the settled line averages, when the run is that long.
const SETTLE_SECONDS: u64 = 60;

pub(super) fn graph(s: &State) -> El {
	let Some(item) = s.shell.stats.selected.as_ref() else {
		return col()
			.key("stats-chart-panel")
			.gap(4.0)
			.child(ui::heading("Item over time"))
			.child(ui::dim(
				"Select an item to chart its produced, consumed and surplus rates.",
			));
	};
	let catalog = s.editor.catalog();
	let name = item_name(catalog, item);
	let Some(stat) = s.stats.item(item) else {
		return col()
			.key("stats-chart-panel")
			.gap(4.0)
			.child(ui::heading(name))
			.child(ui::dim("This item has no samples yet."));
	};
	let mut section = col().key("stats-chart-panel").gap(4.0).child(
		row()
			.gap(8.0)
			.center_y()
			.child(ui::heading(name))
			.child(ui::spacer())
			.child(ui::dim(format!("{} samples", stat.history.len()))),
	);
	if stat.history.len() < 2 {
		return section.child(
			ui::dim("Need at least two samples to draw a line; let the simulation run on.")
				.key("stats-chart-empty")
				.wrap_anywhere(),
		);
	}
	let history = stat.history.clone();
	let produced_color = colors().accent;
	let consumed_color = ui::warning();
	let surplus_color = green();
	let produced_values = exponential_average(&history, |point| point.produced, TREND_SECONDS);
	let consumed_values = exponential_average(&history, |point| point.consumed, TREND_SECONDS);
	let surplus_values = exponential_average(&history, |point| point.surplus, TREND_SECONDS);
	let settled_produced = windowed_rate(&history, |point| point.produced, SETTLE_SECONDS);
	let settled_consumed = windowed_rate(&history, |point| point.consumed, SETTLE_SECONDS);
	let settled_surplus = settled_produced - settled_consumed;
	let first = history.first().map_or(0, |point| point.tick);
	let last = history.last().map_or(first, |point| point.tick);
	let span = last.saturating_sub(first).max(1);
	let settled_window = if last / u64::from(TICKS_PER_SECOND) >= SETTLE_SECONDS {
		format!("last {SETTLE_SECONDS} s")
	} else {
		"since Reset".to_owned()
	};
	let hovered = s
		.shell
		.stats
		.hover
		.and_then(|fraction| nearest_index(&history, first, span, fraction));
	let mut low = 0.0_f64;
	let mut high = 0.0_f64;
	for value in produced_values
		.iter()
		.chain(&consumed_values)
		.chain(&surplus_values)
	{
		low = low.min(*value);
		high = high.max(*value);
	}
	low = low.min(settled_surplus);
	high = high.max(settled_surplus);
	if (high - low).abs() < f64::EPSILON {
		high = low + 1.0;
	}
	let zero = colors().line;
	let crosshair = colors().dim.alpha(0.6);
	let readout = match hovered {
		Some(index) => hover_row(
			&history[index],
			&produced_values,
			&consumed_values,
			&surplus_values,
			index,
		),
		None => range_row(low, high),
	};
	section = section
		.child(legend(produced_color, consumed_color, surplus_color))
		.child(settled_row(
			settled_produced,
			settled_consumed,
			settled_surplus,
			&settled_window,
		))
		.child(readout)
		.child(
			canvas_with(move |[w, h], _| {
				let (w, h) = (w.max(1.0), h.max(1.0));
				let width = (w - 2.0 * CHART_PAD_X).max(1.0);
				let height = (h - 2.0 * CHART_PAD_Y).max(1.0);
				let x = |tick: u64| CHART_PAD_X + (tick.saturating_sub(first) as f32 / span as f32) * width;
				let y = |value: f64| CHART_PAD_Y + (1.0 - ((value - low) / (high - low)) as f32) * height;
				let line = |values: &[f64]| -> Vec<[f32; 2]> {
					history
						.iter()
						.zip(values)
						.map(|(point, value)| [x(point.tick), y(*value)])
						.collect()
				};
				let produced = line(&produced_values);
				let consumed = line(&consumed_values);
				let surplus = line(&surplus_values);
				let mut shape = Shape::new();
				let settled_y = y(settled_surplus);
				let settled_color = surplus_color.alpha(0.55);
				let mut dash = CHART_PAD_X;
				while dash < w - CHART_PAD_X {
					let end = (dash + 4.0).min(w - CHART_PAD_X);
					shape = shape.line(
						[dash, settled_y],
						[end, settled_y],
						1.0,
						LineCap::Round,
						settled_color,
					);
					dash += 8.0;
				}
				if low < 0.0 && high > 0.0 {
					shape = shape.line(
						[CHART_PAD_X, y(0.0)],
						[w - CHART_PAD_X, y(0.0)],
						1.0,
						LineCap::Round,
						zero,
					);
				}
				shape = shape
					.stroke(produced, 1.3, produced_color)
					.stroke(consumed, 1.3, consumed_color)
					.stroke(surplus, 1.3, surplus_color);
				if let Some(index) = hovered {
					let hx = x(history[index].tick);
					shape = shape.line(
						[hx, CHART_PAD_Y],
						[hx, h - CHART_PAD_Y],
						1.0,
						LineCap::Round,
						crosshair,
					);
					for (values, color) in [
						(&produced_values, produced_color),
						(&consumed_values, consumed_color),
						(&surplus_values, surplus_color),
					] {
						let hy = y(values[index]);
						shape = shape.rounded_rect([hx - 2.0, hy - 2.0, 4.0, 4.0], 2.0, color);
					}
				}
				shape
			})
			.key("stats-chart")
			.w_full()
			.h(CHART_H)
			.on_pointer_move_local(|s: &mut State, p, _| {
				let width = (p.w - 2.0 * CHART_PAD_X).max(1.0);
				s.shell.stats.hover = Some(((p.x - CHART_PAD_X) / width).clamp(0.0, 1.0));
			})
			.on_hover_change(|s: &mut State, inside, _| {
				if !inside {
					s.shell.stats.hover = None;
				}
			}),
		);
	section
}

/// The average rate per minute over the last `seconds` of sampled history. The rate at a sample
/// describes the interval that ended there, so the run's first sample, always zero, does not drag
/// the estimate down.
pub(super) fn windowed_rate(history: &[ItemPoint], value: fn(&ItemPoint) -> f64, seconds: u64) -> f64 {
	let Some(last) = history.last() else {
		return 0.0;
	};
	let start = last.tick.saturating_sub(seconds * u64::from(TICKS_PER_SECOND));
	let mut weighted = 0.0;
	let mut elapsed = 0.0;
	for pair in history.windows(2) {
		let (point, next) = (&pair[0], &pair[1]);
		if next.tick <= start {
			continue;
		}
		let from = point.tick.max(start);
		let dt = next.tick.saturating_sub(from) as f64 / f64::from(TICKS_PER_SECOND);
		weighted += value(next) * dt;
		elapsed += dt;
	}
	if elapsed == 0.0 {
		value(last)
	} else {
		weighted / elapsed
	}
}

/// The recent surplus and the two averages it comes from, with a plain reading of it.
fn settled_row(produced: f64, consumed: f64, surplus: f64, window: &str) -> El {
	let color = if surplus > 0.05 {
		green()
	} else if surplus < -0.05 {
		colors().danger
	} else {
		colors().dim
	};
	let reading = if surplus > 0.05 {
		format!("Makes {surplus:.1} more than it uses")
	} else if surplus < -0.05 {
		format!("Uses {:.1} more than it makes", surplus.abs())
	} else {
		"Production matches use".to_owned()
	};
	col()
		.key("stats-chart-settled")
		.gap(1.0)
		.child(
			row()
				.gap(4.0)
				.center_y()
				.child(ui::dim("Settles at"))
				.child(ui::number(signed(surplus)).color(color))
				.child(ui::dim(format!("surplus/min ({window})"))),
		)
		.child(
			ui::dim(format!(
				"{reading} · {produced:.1} made, {consumed:.1} used per minute on average"
			))
			.wrap_anywhere(),
		)
}

fn hover_row(point: &ItemPoint, produced: &[f64], consumed: &[f64], surplus: &[f64], index: usize) -> El {
	let color = if surplus[index] > 0.05 {
		green()
	} else if surplus[index] < -0.05 {
		colors().danger
	} else {
		colors().dim
	};
	row()
		.key("stats-chart-readout")
		.h(16.0)
		.gap(4.0)
		.center_y()
		.child(ui::dim(format!(
			"{} · {:.1} produced · {:.1} consumed ·",
			clock(point.tick),
			produced[index],
			consumed[index]
		)))
		.child(ui::number(signed(surplus[index])).color(color))
		.child(ui::dim(format!("surplus · stock {}", stock_text(point.stock))))
}

fn range_row(low: f64, high: f64) -> El {
	row()
		.key("stats-chart-range")
		.h(16.0)
		.gap(8.0)
		.child(ui::dim(format!("min {low:.1}")))
		.child(ui::spacer())
		.child(ui::dim(format!("max {high:.1}")))
}

/// The sample nearest the chart fraction `fraction` of the way from the first tick to the last.
pub(super) fn nearest_index(history: &[ItemPoint], first: u64, span: u64, fraction: f32) -> Option<usize> {
	if history.is_empty() {
		return None;
	}
	if history.len() == 1 {
		return Some(0);
	}
	let tick = first + (f64::from(fraction.clamp(0.0, 1.0)) * span as f64).round() as u64;
	let after = history.partition_point(|point| point.tick < tick);
	Some(if after >= history.len() {
		history.len() - 1
	} else if after == 0 {
		0
	} else if history[after].tick - tick < tick - history[after - 1].tick {
		after
	} else {
		after - 1
	})
}

/// Smooths one history value with an exponential average: recent samples weigh most and older ones
/// progressively less. The time constant in seconds keeps the same smoothing when samples are not
/// evenly spaced.
pub(super) fn exponential_average(
	history: &[ItemPoint],
	value: fn(&ItemPoint) -> f64,
	seconds: f64,
) -> Vec<f64> {
	let mut smoothed = Vec::with_capacity(history.len());
	let mut previous: Option<(u64, f64)> = None;
	for point in history {
		let current = value(point);
		let estimate = match previous {
			Some((tick, previous)) => {
				let elapsed = point.tick.saturating_sub(tick) as f64 / f64::from(TICKS_PER_SECOND);
				let alpha = 1.0 - (-elapsed / seconds).exp();
				previous + alpha * (current - previous)
			}
			None => current,
		};
		smoothed.push(estimate);
		previous = Some((point.tick, estimate));
	}
	smoothed
}

fn legend(produced: Color, consumed: Color, surplus: Color) -> El {
	row()
		.key("stats-chart-legend")
		.gap(12.0)
		.center_y()
		.child(legend_item("stats-legend-produced", "Produced", produced))
		.child(legend_item("stats-legend-consumed", "Consumed", consumed))
		.child(legend_item("stats-legend-surplus", "Surplus", surplus))
		.child(ui::dim(format!("{TREND_SECONDS:.0} s exponential average")))
}

fn legend_item(key: &str, name: &str, color: Color) -> El {
	row()
		.key(key)
		.gap(4.0)
		.center_y()
		.child(el().w(8.0).h(8.0).radius(2.0).fill(color))
		.child(ui::dim(name))
}
