// SPDX-License-Identifier: MPL-2.0
//! Simulate mode's plain logic: what a facility's status looks like and what a hovered facility or
//! conduit says. The state itself comes from `protogrid_core::sim`; the editor holds it and the canvas
//! tints by [`Tone`].

use std::collections::BTreeMap;

use protogrid_core::FacilityId;
use protogrid_core::catalog::{Catalog, ItemId, Layer};
use protogrid_core::sim::{ConduitTick, FacilityTick, Status};

use crate::camera::TILE;
use crate::recipes::item_name;
use crate::ticks::Measured;

/// One item's marker on a conduit: where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
	pub at: [f32; 2],
	pub item: usize,
}

/// A polyline read from its start by ever longer distances.
struct Path<'a> {
	points: &'a [[f32; 2]],
	length: f64,
	segment: usize,
	/// The distance at which the current segment starts.
	start: f64,
}

/// How many segments approximate one rounded corner.
const CORNER_SAMPLES: usize = 8;

impl<'a> Path<'a> {
	fn new(points: &'a [[f32; 2]]) -> Path<'a> {
		let length = points.windows(2).map(|pair| span(pair[0], pair[1])).sum();
		Path {
			points,
			length,
			segment: 0,
			start: 0.0,
		}
	}

	/// The point `along` the path, which must not be less than the last call's.
	fn at(&mut self, along: f64) -> [f32; 2] {
		while self.segment + 2 < self.points.len() {
			let end = self.start + span(self.points[self.segment], self.points[self.segment + 1]);
			if along <= end {
				break;
			}
			(self.segment, self.start) = (self.segment + 1, end);
		}
		let (from, to) = (self.points[self.segment], self.points[self.segment + 1]);
		let long = span(from, to);
		let share = if long > 0.0 {
			((along - self.start) / long).min(1.0) as f32
		} else {
			0.0
		};
		[
			from[0] + (to[0] - from[0]) * share,
			from[1] + (to[1] - from[1]) * share,
		]
	}
}

/// The lane the tile centres in `points` draw: straight stretches, with each quarter turn replaced by
/// the same half-tile-radius arc the corner sprite uses, so an item follows the belt rather than
/// cutting across the corner tile.
fn curved(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
	let mut path = Vec::with_capacity(points.len() + CORNER_SAMPLES);
	let Some((&first, _)) = points.split_first() else {
		return path;
	};
	path.push(first);
	for index in 1..points.len().saturating_sub(1) {
		let (previous, corner, next) = (points[index - 1], points[index], points[index + 1]);
		let (Some(before), Some(after)) = (axis(previous, corner), axis(corner, next)) else {
			path.push(corner);
			continue;
		};
		if before[0] * after[0] + before[1] * after[1] != 0.0 {
			path.push(corner);
			continue;
		}
		let half = TILE / 2.0;
		let entry = [corner[0] - before[0] * half, corner[1] - before[1] * half];
		let centre = [entry[0] + after[0] * half, entry[1] + after[1] * half];
		let start = (entry[1] - centre[1]).atan2(entry[0] - centre[0]);
		let cross = before[0] * after[1] - before[1] * after[0];
		let sweep = if cross > 0.0 {
			std::f32::consts::FRAC_PI_2
		} else {
			-std::f32::consts::FRAC_PI_2
		};
		for step in 0..=CORNER_SAMPLES {
			let angle = start + sweep * step as f32 / CORNER_SAMPLES as f32;
			path.push([centre[0] + half * angle.cos(), centre[1] + half * angle.sin()]);
		}
	}
	if let Some(&last) = points.last() {
		path.push(last);
	}
	path
}

/// The unit direction of an axis-aligned segment, or `None` when it is not one.
fn axis(from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]> {
	let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
	if dx != 0.0 && dy == 0.0 {
		Some([dx.signum(), 0.0])
	} else if dy != 0.0 && dx == 0.0 {
		Some([0.0, dy.signum()])
	} else {
		None
	}
}

fn span(from: [f32; 2], to: [f32; 2]) -> f64 {
	f64::from((to[0] - from[0]).hypot(to[1] - from[1]))
}

/// How a facility is tinted in Simulate mode: one tone per [`Status`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
	Running,
	Starved,
	/// An output stack is full: the machine cannot finish a craft, or a source cannot deliver.
	Clogged,
	/// An input stack is full while the machine still crafts and hands out.
	Overfed,
	/// A source or machine held up by a unit after it, a warning.
	BackedUp,
	/// The unit that refuses what is offered to it, the cause of a backup.
	Refusing,
	Unpowered,
	Idle,
}

pub fn tone(status: &Status) -> Tone {
	match status {
		Status::Running => Tone::Running,
		Status::Starved { .. } | Status::Environment { .. } | Status::Activation { .. } => Tone::Starved,
		Status::Clogged => Tone::Clogged,
		Status::Overfed => Tone::Overfed,
		Status::Unpowered => Tone::Unpowered,
		Status::Idle | Status::Unconnected => Tone::Idle,
	}
}

/// A status as words; `percent` is how fast the facility runs, which the tick simulation has no number for.
fn status_line(
	catalog: &Catalog,
	status: &Status,
	percent: Option<u32>,
	_name: &dyn Fn(FacilityId) -> String,
) -> String {
	let at = percent.map_or_else(String::new, |percent| format!(" at {percent}%"));
	match status {
		Status::Running => format!("Running{at}"),
		Status::Starved { missing } if missing.is_empty() => format!("Starved{at}"),
		Status::Starved { missing } => {
			let names: Vec<&str> = missing.iter().map(|item| item_name(catalog, item)).collect();
			format!("Starved{at}, short of {}", names.join(", "))
		}
		Status::Environment { gas } => {
			format!("Needs an active {} environment", item_name(catalog, gas))
		}
		Status::Activation { item } => {
			format!("Needs {} on its activation port", item_name(catalog, item))
		}
		Status::Clogged => format!("Clogged{at}"),
		Status::Overfed => format!("Overfed{at}"),
		Status::Unconnected => "Not connected".to_owned(),
		Status::Unpowered => "Unpowered".to_owned(),
		Status::Idle => "Idle".to_owned(),
	}
}

/// A status in the tick simulation, which has no utilisation to give.
pub fn tick_status_line(catalog: &Catalog, status: &Status, name: &dyn Fn(FacilityId) -> String) -> String {
	status_line(catalog, status, None, name)
}

/// A facility's status in the tick simulation with what it measurably made, took and passed on per minute.
pub fn tick_facility_line(
	catalog: &Catalog,
	facility: &FacilityTick,
	measured: &Measured,
	name: &dyn Fn(FacilityId) -> String,
) -> String {
	let status = tick_status_line(catalog, &facility.status, name);
	let list = |rates: &[(ItemId, f64)]| {
		rates
			.iter()
			.map(|(item, rate)| format!("{} {rate:.1}", item_name(catalog, item)))
			.collect::<Vec<_>>()
			.join(", ")
	};
	let mut parts = Vec::new();
	if !measured.produced.is_empty() {
		parts.push(format!("makes {}", list(&measured.produced)));
	}
	if !measured.consumed.is_empty() {
		parts.push(format!("takes {}", list(&measured.consumed)));
	}
	if measured.passed > 0.0 {
		parts.push(format!("passes {:.1}", measured.passed));
	}
	if parts.is_empty() {
		status
	} else {
		format!("{status}; {} per minute", parts.join(", "))
	}
}

/// The card's lines for a facility in the tick simulation: the craft's progress and the buffers.
pub fn tick_card_lines(catalog: &Catalog, facility: &FacilityTick) -> Vec<String> {
	let buffer = |label: &str, held: &BTreeMap<ItemId, u32>| {
		(!held.is_empty()).then(|| {
			let items: Vec<String> = held
				.iter()
				.map(|(item, count)| format!("{} {count}", item_name(catalog, item)))
				.collect();
			format!("{label}: {}", items.join(", "))
		})
	};
	let craft = (!facility.inputs.is_empty() || !facility.outputs.is_empty())
		.then(|| format!("Craft {}%", (facility.progress * 100.0).round() as u32));
	[
		craft,
		buffer("In", &facility.inputs),
		buffer("Out", &facility.outputs),
	]
	.into_iter()
	.flatten()
	.chain(
		facility
			.storage
			.iter()
			.enumerate()
			.map(|(index, slot)| match slot {
				Some(slot) => format!(
					"Slot {}: {} \u{d7}{}",
					index + 1,
					item_name(catalog, &slot.item),
					slot.count
				),
				None => format!("Slot {}: empty", index + 1),
			}),
	)
	.collect()
}

/// What a belt or pipe carries: its measured rates and lane share while items move, else what it holds
/// while it is stalled or full.
pub fn tick_conduit_line(
	catalog: &Catalog,
	layer: Layer,
	conduit: &ConduitTick,
	rates: &[(ItemId, f64)],
) -> String {
	let name = match layer {
		Layer::Belt => "Belt",
		Layer::Pipe => "Pipe",
	};
	if !rates.is_empty() {
		let total: f64 = rates.iter().map(|(_, rate)| rate).sum();
		let share = (total / f64::from(layer.lane_cap())).min(1.0);
		let items: Vec<String> = rates
			.iter()
			.map(|(item, rate)| format!("{} {rate:.1}", item_name(catalog, item)))
			.collect();
		return format!(
			"{name} at {}% of its lane: {} per minute",
			(share * 100.0).round(),
			items.join(", ")
		);
	}
	let mut held: BTreeMap<&ItemId, u32> = BTreeMap::new();
	for carried in &conduit.items {
		*held.entry(&carried.item).or_default() += 1;
	}
	if held.is_empty() {
		return format!("{name} carries nothing");
	}
	let items: Vec<String> = held
		.iter()
		.map(|(item, count)| format!("{} {count}", item_name(catalog, item)))
		.collect();
	format!("{name} holds {}", items.join(", "))
}

/// The items of a tick-simulation conduit that sit on a run through `points`: where each is drawn and its
/// item. An item's `position` is in tiles along the conduit path; the drawn polyline also reaches
/// into the port at either end, so the simulation span is spread across that full drawn length. An
/// item in an underground gap, past the run's drawn end, is hidden.
pub fn tick_markers<'a>(
	points: &[[f32; 2]],
	track_tiles: usize,
	conduit: &'a ConduitTick,
) -> Vec<(Marker, &'a ItemId)> {
	if points.len() < 2 || track_tiles == 0 || conduit.items.is_empty() {
		return Vec::new();
	}
	let drawn = curved(points);
	let mut path = Path::new(&drawn);
	let length = path.length;
	let track = track_tiles as f64 * f64::from(TILE);
	let scale = length / track;
	// Items come head first, the farthest along first; a path reads from the start.
	conduit
		.items
		.iter()
		.rev()
		.filter(|carried| carried.position * f64::from(TILE) <= track)
		.map(|carried| {
			let along = (carried.position * f64::from(TILE) * scale).clamp(0.0, length);
			let marker = Marker {
				at: path.at(along),
				item: 0,
			};
			(marker, &carried.item)
		})
		.collect()
}

#[cfg(test)]
mod tests;
