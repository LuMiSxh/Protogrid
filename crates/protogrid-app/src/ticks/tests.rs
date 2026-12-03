// SPDX-License-Identifier: MPL-2.0
use super::*;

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
