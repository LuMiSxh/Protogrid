// SPDX-License-Identifier: MPL-2.0

use std::collections::VecDeque;

use super::window::{recent, sustained};
use super::{STORAGE_SLOTS, Slot, slot_for};
use crate::catalog::ItemId;

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

fn held(id: &str, count: u32) -> Option<Slot> {
	Some(Slot {
		item: item(id),
		count,
	})
}

#[test]
fn an_empty_slot_comes_before_topping_up_a_partial_stack() {
	let mut slots: [Option<Slot>; STORAGE_SLOTS] = std::array::from_fn(|_| None);
	slots[0] = held("a", 1);
	assert_eq!(
		slot_for(&slots, &item("a")),
		Some(1),
		"the first free slot, not the partial stack in slot 0"
	);
}

#[test]
fn a_partial_stack_takes_the_item_only_when_no_slot_is_empty() {
	let slots: [Option<Slot>; STORAGE_SLOTS] = [
		held("a", 50),
		held("b", 50),
		held("c", 50),
		held("a", 10),
		held("b", 10),
		held("c", 10),
	];
	assert_eq!(
		slot_for(&slots, &item("a")),
		Some(3),
		"slot 0 is full, so the next stack of a takes it"
	);
	assert_eq!(slot_for(&slots, &item("d")), None, "no room for a new item");
}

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
