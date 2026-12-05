// SPDX-License-Identifier: MPL-2.0

use std::collections::VecDeque;

use super::window::{recent, sustained};

#[test]
fn a_feed_at_the_minimum_survives_one_late_arrival() {
	// Six arrivals a minute: ticks 0, 500, ..., 2500. The seventh is 100 ticks late, arriving at
	// 3100. Until then the window holds only five, but the feed is still at its rate.
	let received: VecDeque<u64> = [0, 500, 1000, 1500, 2000, 2500].into();
	assert!(!recent(&received, 6, 3000), "the oldest arrival left the window");
	assert!(
		sustained(&received, 6, Some(2999), 3100),
		"a late arrival within one interval keeps the feed on"
	);
}

#[test]
fn a_feed_that_stays_short_turns_off_after_one_interval() {
	let received: VecDeque<u64> = [0, 500, 1000, 1500, 2000, 2500].into();
	assert!(
		!sustained(&received, 6, Some(2999), 3500),
		"over an interval without the minimum rate the feed is off"
	);
}
