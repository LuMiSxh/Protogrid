// SPDX-License-Identifier: MPL-2.0
//! The rate window of a gas environment and an activation input.

use std::collections::VecDeque;

use super::super::{ENVIRONMENT_WINDOW_TICKS, STARVE_AFTER_TICKS};

/// Whether `received` holds at least `min_rate` arrivals in the last minute.
pub(super) fn recent(received: &VecDeque<u64>, min_rate: u8, now: u64) -> bool {
	received
		.iter()
		.filter(|at| now.saturating_sub(**at) < ENVIRONMENT_WINDOW_TICKS)
		.count()
		>= usize::from(min_rate)
}

/// Whether a feed meets `min_rate`: enough arrivals in the last minute, or [`min_rate_grace`] since
/// they last did. A feed at exactly the minimum arrives once per grace, so one late arrival does not
/// drop it for a tick.
pub(super) fn sustained(received: &VecDeque<u64>, min_rate: u8, last_ready: Option<u64>, now: u64) -> bool {
	recent(received, min_rate, now)
		|| last_ready.is_some_and(|at| now.saturating_sub(at) < min_rate_grace(min_rate))
}

/// One arrival interval at the minimum rate, never below the machine starvation grace.
fn min_rate_grace(min_rate: u8) -> u64 {
	(ENVIRONMENT_WINDOW_TICKS.div_ceil(u64::from(min_rate.max(1)))).max(u64::from(STARVE_AFTER_TICKS))
}
