// SPDX-License-Identifier: MPL-2.0
//! The conversion from an item count over game time to a rate in items per minute.

use protogrid_core::sim::per_minute;

#[test]
fn thirty_items_over_two_seconds_is_fifteen_hundred_a_minute() {
	assert_eq!(per_minute(30, 60), 1500.0);
}

#[test]
fn one_item_over_one_second_is_sixty_a_minute() {
	assert_eq!(per_minute(1, 50), 60.0);
}

#[test]
fn no_time_passed_is_no_rate_whatever_the_count() {
	assert_eq!(per_minute(30, 0), 0.0);
}
