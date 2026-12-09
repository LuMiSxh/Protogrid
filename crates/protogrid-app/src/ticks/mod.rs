// SPDX-License-Identifier: MPL-2.0
//! Simulate mode: the core's [`TickSim`] with a play/pause state, a speed, the pacing from elapsed
//! time to ticks, and rates measured over a sliding window of ticks. Plain logic, no toolkit and no
//! clock: the shell injects the elapsed seconds.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use protogrid_core::catalog::{Catalog, ItemId};
use protogrid_core::sim::{TICKS_PER_SECOND, TickSim, TickState, per_minute};
use protogrid_core::{Blueprint, ConduitId, FacilityId, Scenario};

/// The most ticks one frame plays; a frame that owes more drops the rest instead of spiralling.
pub const MAX_TICKS_PER_FRAME: u64 = 200;
/// The most ticks one frame plays while skipping time: about 15 ms on a 230-facility blueprint in a
/// release build (measured 7 us a tick), which leaves the frame time for input and redraws.
pub const SKIP_CHUNK_TICKS: u64 = 2_000;
/// How many ticks back the measured rates look: ten seconds of game time.
pub const RATE_WINDOW_TICKS: u64 = 500;
/// How many ticks between rate samples: memory stays bounded without making the rate display coarse.
const SAMPLE_INTERVAL_TICKS: u64 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
	Quarter,
	Half,
	One,
	Two,
	Four,
	Eight,
	Sixteen,
	Sixty,
}

impl Speed {
	pub const ALL: [Speed; 8] = [
		Speed::Quarter,
		Speed::Half,
		Speed::One,
		Speed::Two,
		Speed::Four,
		Speed::Eight,
		Speed::Sixteen,
		Speed::Sixty,
	];

	/// Game seconds per real second.
	pub fn factor(self) -> f64 {
		match self {
			Speed::Quarter => 0.25,
			Speed::Half => 0.5,
			Speed::One => 1.0,
			Speed::Two => 2.0,
			Speed::Four => 4.0,
			Speed::Eight => 8.0,
			Speed::Sixteen => 16.0,
			Speed::Sixty => 60.0,
		}
	}

	pub fn label(self) -> &'static str {
		match self {
			Speed::Quarter => "0.25×",
			Speed::Half => "0.5×",
			Speed::One => "1×",
			Speed::Two => "2×",
			Speed::Four => "4×",
			Speed::Eight => "8×",
			Speed::Sixteen => "16×",
			Speed::Sixty => "60×",
		}
	}

	/// The next speed up, wrapping from the fastest to the slowest.
	pub fn next(self) -> Speed {
		match self {
			Speed::Quarter => Speed::Half,
			Speed::Half => Speed::One,
			Speed::One => Speed::Two,
			Speed::Two => Speed::Four,
			Speed::Four => Speed::Eight,
			Speed::Eight => Speed::Sixteen,
			Speed::Sixteen => Speed::Sixty,
			Speed::Sixty => Speed::Quarter,
		}
	}

	/// The next speed down, wrapping from the slowest to the fastest.
	pub fn previous(self) -> Speed {
		match self {
			Speed::Quarter => Speed::Sixty,
			Speed::Half => Speed::Quarter,
			Speed::One => Speed::Half,
			Speed::Two => Speed::One,
			Speed::Four => Speed::Two,
			Speed::Eight => Speed::Four,
			Speed::Sixteen => Speed::Eight,
			Speed::Sixty => Speed::Sixteen,
		}
	}
}

/// Turns elapsed time into whole ticks, carrying the fraction to the next frame.
#[derive(Debug, Default)]
pub struct Pacer {
	owed: f64,
}

impl Pacer {
	/// The ticks to play for `elapsed` seconds at `speed`: `speed * elapsed * TICKS_PER_SECOND`, with the
	/// remainder kept. Above [`MAX_TICKS_PER_FRAME`] the excess is dropped.
	pub fn ticks(&mut self, elapsed: f64, speed: Speed) -> u64 {
		self.owed += elapsed.max(0.0) * speed.factor() * f64::from(TICKS_PER_SECOND);
		let whole = self.owed.floor() as u64;
		if whole > MAX_TICKS_PER_FRAME {
			self.owed = 0.0;
			return MAX_TICKS_PER_FRAME;
		}
		self.owed -= whole as f64;
		whole
	}
}

/// What a facility made, took and passed on, cumulative.
#[derive(Debug, Clone, Default)]
struct Counters {
	produced: BTreeMap<ItemId, u64>,
	consumed: BTreeMap<ItemId, u64>,
	passed: u64,
}

/// The counters of every facility and conduit at one tick.
#[derive(Debug)]
struct Sample {
	tick: u64,
	facilities: BTreeMap<FacilityId, Counters>,
	/// Items put onto each conduit so far.
	conduits: BTreeMap<ConduitId, Arc<BTreeMap<ItemId, u64>>>,
}

impl Sample {
	fn of(state: &TickState) -> Sample {
		Sample {
			tick: state.tick,
			facilities: state
				.facilities
				.iter()
				.map(|(&id, facility)| {
					let counters = Counters {
						produced: facility.produced.clone(),
						consumed: facility.consumed.clone(),
						passed: facility.passed,
					};
					(id, counters)
				})
				.collect(),
			conduits: state
				.conduits
				.iter()
				.map(|(&id, conduit)| (id, Arc::clone(&conduit.entered)))
				.collect(),
		}
	}
}

/// Items per minute a facility made, took and passed on over the rate window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Measured {
	pub produced: Vec<(ItemId, f64)>,
	pub consumed: Vec<(ItemId, f64)>,
	pub passed: f64,
}

impl Measured {
	pub fn is_empty(&self) -> bool {
		self.produced.is_empty() && self.consumed.is_empty() && self.passed == 0.0
	}
}

/// A time skip under way: ticks played headless, in chunks, up to an absolute tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skip {
	pub from: u64,
	pub to: u64,
}

impl Skip {
	/// How far the skip has got at `tick`, in percent.
	pub fn percent(self, tick: u64) -> u64 {
		(tick.saturating_sub(self.from) * 100 / (self.to - self.from).max(1)).min(100)
	}
}

#[derive(Debug)]
pub struct TickRun {
	sim: TickSim,
	state: TickState,
	playing: bool,
	speed: Speed,
	pacer: Pacer,
	skip: Option<Skip>,
	samples: VecDeque<Sample>,
}

impl TickRun {
	/// A paused run at tick 0.
	pub fn new(sim: TickSim) -> TickRun {
		let state = sim.state();
		TickRun {
			samples: VecDeque::from([Sample::of(&state)]),
			sim,
			state,
			playing: false,
			speed: Speed::One,
			pacer: Pacer::default(),
			skip: None,
		}
	}

	/// Starts over at tick 0 on a freshly built `sim`, keeping play/pause and the speed.
	pub fn reset(&mut self, sim: TickSim) {
		let (playing, speed) = (self.playing, self.speed);
		*self = TickRun::new(sim);
		(self.playing, self.speed) = (playing, speed);
	}

	/// Takes over a simulation rebuilt from an edited blueprint: it plays on from the same tick, with the
	/// same play state and speed, and the samples keep measuring across the edit.
	pub fn update(&mut self, blueprint: &Blueprint, catalog: &Catalog, scenario: &Scenario) {
		self.sim.update(blueprint, catalog, scenario);
		self.state = self.sim.state();
		self.sample(true);
	}

	pub fn state(&self) -> &TickState {
		&self.state
	}

	pub fn playing(&self) -> bool {
		self.playing || self.skip.is_some()
	}

	pub fn speed(&self) -> Speed {
		self.speed
	}

	/// The time skip under way, if any.
	pub fn skip(&self) -> Option<Skip> {
		self.skip
	}

	/// Starts skipping `ticks` ticks ahead, played by [`TickRun::advance`] a chunk per frame. A skip
	/// already under way is kept.
	pub fn start_skip(&mut self, ticks: u64) {
		if self.skip.is_none() && ticks > 0 {
			let from = self.state.tick;
			self.skip = Some(Skip {
				from,
				to: from + ticks,
			});
		}
	}

	/// Stops the skip where it is; the ticks already played stay played.
	pub fn cancel_skip(&mut self) {
		self.skip = None;
	}

	/// True while [`TickRun::advance`] has ticks to play: the run is playing or skipping.
	pub fn moving(&self) -> bool {
		self.playing || self.skip.is_some()
	}

	pub fn toggle_playing(&mut self) {
		self.playing = !self.playing;
	}

	pub fn set_speed(&mut self, speed: Speed) {
		self.speed = speed;
	}

	/// Plays `ticks` ticks now.
	pub fn run(&mut self, ticks: u64) {
		if ticks == 0 {
			return;
		}
		self.sim.run(ticks);
		self.state = self.sim.state();
		self.sample(false);
	}

	/// Records the state as a sample when enough ticks passed, replacing the newest one at the same
	/// tick, and drops the samples older than the rate window. `force` records an edit's state even
	/// when the tick did not move, so rates measure across the edit.
	fn sample(&mut self, force: bool) {
		let due = force
			|| self
				.samples
				.back()
				.is_none_or(|last| self.state.tick.saturating_sub(last.tick) >= SAMPLE_INTERVAL_TICKS);
		if !due {
			return;
		}
		let sample = Sample::of(&self.state);
		match self.samples.back_mut() {
			Some(last) if last.tick == sample.tick => *last = sample,
			_ => self.samples.push_back(sample),
		}
		let newest = self.state.tick;
		while self
			.samples
			.get(1)
			.is_some_and(|second| second.tick + RATE_WINDOW_TICKS <= newest)
		{
			self.samples.pop_front();
		}
	}

	#[cfg(test)]
	pub fn sample_count(&self) -> usize {
		self.samples.len()
	}

	/// Plays the next chunk of a skip, or what `elapsed` seconds owe while playing; true when ticks
	/// were played. A skip ignores the speed and the clock.
	pub fn advance(&mut self, elapsed: f64) -> bool {
		if let Some(skip) = self.skip {
			let chunk = (skip.to - self.state.tick).min(SKIP_CHUNK_TICKS);
			self.run(chunk);
			if self.state.tick >= skip.to {
				self.skip = None;
			}
			return true;
		}
		if !self.playing {
			return false;
		}
		let ticks = self.pacer.ticks(elapsed, self.speed);
		self.run(ticks);
		ticks > 0
	}

	/// The facility's rates per minute over the last [`RATE_WINDOW_TICKS`] ticks, or what has passed since
	/// the start while that is less; empty before one tick has passed.
	pub fn measured(&self, facility: FacilityId) -> Measured {
		let (Some(oldest), Some(newest)) = (self.samples.front(), self.samples.back()) else {
			return Measured::default();
		};
		let span = newest.tick - oldest.tick;
		let (Some(then), Some(now)) = (oldest.facilities.get(&facility), newest.facilities.get(&facility))
		else {
			return Measured::default();
		};
		if span == 0 {
			return Measured::default();
		}
		let rate_of = |delta: u64| per_minute(delta, span);
		let rates = |now: &BTreeMap<ItemId, u64>, then: &BTreeMap<ItemId, u64>| {
			now.iter()
				.map(|(item, &count)| {
					(
						item.clone(),
						rate_of(count.saturating_sub(then.get(item).copied().unwrap_or(0))),
					)
				})
				.filter(|&(_, rate)| rate > 0.0)
				.collect()
		};
		Measured {
			produced: rates(&now.produced, &then.produced),
			consumed: rates(&now.consumed, &then.consumed),
			passed: rate_of(now.passed.saturating_sub(then.passed)),
		}
	}

	/// The items per minute that entered `conduit` over the last [`RATE_WINDOW_TICKS`] ticks, by item.
	pub fn measured_conduit(&self, conduit: ConduitId) -> Vec<(ItemId, f64)> {
		let (Some(oldest), Some(newest)) = (self.samples.front(), self.samples.back()) else {
			return Vec::new();
		};
		let span = newest.tick - oldest.tick;
		let (Some(then), Some(now)) = (oldest.conduits.get(&conduit), newest.conduits.get(&conduit)) else {
			return Vec::new();
		};
		if span == 0 {
			return Vec::new();
		}
		let rate_of = |delta: u64| per_minute(delta, span);
		now.iter()
			.map(|(item, &count)| {
				(
					item.clone(),
					rate_of(count.saturating_sub(then.get(item).copied().unwrap_or(0))),
				)
			})
			.filter(|&(_, rate)| rate > 0.0)
			.collect()
	}
}

#[cfg(test)]
mod tests;
