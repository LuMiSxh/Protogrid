// SPDX-License-Identifier: MPL-2.0
use super::*;

use protogrid_core::sim::TickSim;

#[test]
fn rate_samples_are_spaced_by_ten_ticks() {
	let (session, _) = crate::editor::bundled_session().expect("bundled catalog");
	let blueprint = session.blueprint();
	let sim = TickSim::new(blueprint, session.catalog(), blueprint.scenario());
	let mut run = TickRun::new(sim);
	for _ in 0..500 {
		run.run(1);
	}
	assert_eq!(run.sample_count(), 51, "one sample per ten ticks, not per frame");
}

#[test]
fn a_frame_owes_speed_times_elapsed_times_the_tick_rate_and_keeps_the_fraction() {
	let mut pacer = Pacer::default();
	// 0.125 s at a quarter speed owes 1.5625 ticks.
	let frames: Vec<u64> = (0..4).map(|_| pacer.ticks(0.125, Speed::Quarter)).collect();
	assert_eq!(frames, [1, 2, 1, 2]);
	// The quarter tick left over joins the next frames: 6.5, 6.75, 7.
	assert_eq!(pacer.ticks(0.125, Speed::One), 6);
	assert_eq!(pacer.ticks(0.125, Speed::One), 6);
	assert_eq!(pacer.ticks(0.125, Speed::One), 7);
	assert_eq!(pacer.ticks(0.125, Speed::Eight), 50);
}

#[test]
fn a_long_frame_plays_at_most_the_cap_and_drops_the_rest() {
	let mut pacer = Pacer::default();
	assert_eq!(pacer.ticks(1.0, Speed::Eight), MAX_TICKS_PER_FRAME);
	assert_eq!(pacer.ticks(0.0, Speed::Eight), 0);
}

#[test]
fn time_going_backwards_owes_nothing() {
	let mut pacer = Pacer::default();
	assert_eq!(pacer.ticks(-1.0, Speed::Two), 0);
}

#[test]
fn the_speed_ladder_reaches_sixty_and_wraps_at_the_ends() {
	assert_eq!(Speed::ALL.len(), 8);
	assert_eq!(Speed::Sixty.factor(), 60.0);
	assert_eq!(Speed::Eight.next(), Speed::Sixteen);
	assert_eq!(Speed::Sixty.next(), Speed::Quarter);
	assert_eq!(Speed::Quarter.previous(), Speed::Sixty);
}
