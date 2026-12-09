// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeMap;

use protogrid_core::sim::{DepotTick, FacilityTick, Status, TICKS_PER_SECOND, TickState};
use protogrid_core::{FacilityId, SheetId};

use super::*;

use super::graph::{exponential_average, nearest_index, windowed_rate};
use super::history::{Cache, ItemPoint};

const A: FacilityId = FacilityId(2);
const B: FacilityId = FacilityId(3);

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

fn counts(entries: &[(&str, u64)]) -> BTreeMap<ItemId, u64> {
	entries.iter().map(|(id, count)| (item(id), *count)).collect()
}

fn facility(status: Status, produced: &[(&str, u64)], consumed: &[(&str, u64)]) -> FacilityTick {
	FacilityTick {
		status,
		progress: 0.0,
		inputs: BTreeMap::new(),
		outputs: BTreeMap::new(),
		produced: counts(produced),
		consumed: counts(consumed),
		stored: BTreeMap::new(),
		released: BTreeMap::new(),
		passed: 0,
		storage: Vec::new(),
	}
}

fn stock_map(entries: &[(&str, f64)]) -> BTreeMap<ItemId, f64> {
	entries.iter().map(|(id, value)| (item(id), *value)).collect()
}

fn tick(tick: u64, facilities: Vec<(FacilityId, FacilityTick)>, stock: &[(&str, f64)]) -> TickState {
	TickState {
		tick,
		conduits: BTreeMap::new(),
		facilities: facilities.into_iter().collect(),
		environments: BTreeMap::new(),
		depots: BTreeMap::from([(
			SheetId(1),
			DepotTick {
				stock: stock_map(stock),
				..DepotTick::default()
			},
		)]),
		rebuilding: BTreeMap::new(),
		pulses: Vec::new(),
		seed: 0,
	}
}

#[test]
fn two_samples_give_exact_peaks_averages_and_surplus() {
	let mut cache = Cache::default();
	cache.observe(&tick(
		0,
		vec![(
			A,
			facility(Status::Running, &[("iron", 0), ("carbon", 0)], &[("water", 0)]),
		)],
		&[],
	));
	cache.observe(&tick(
		50,
		vec![
			(
				A,
				facility(Status::Running, &[("iron", 20), ("carbon", 10)], &[("water", 15)]),
			),
			(B, facility(Status::Idle, &[("iron", 10)], &[])),
		],
		&[("iron", 7.5), ("water", 2.25)],
	));

	assert_eq!(cache.sample_count(), 2);
	assert_eq!(cache.latest_tick(), 50);

	let a = cache
		.facilities()
		.find(|(id, _)| **id == A)
		.expect("facility A")
		.1;
	assert_eq!((a.produced, a.consumed), (30, 15));
	assert_eq!((a.peak_produced, a.peak_consumed), (1800.0, 900.0));
	assert_eq!(
		protogrid_core::sim::per_minute(a.produced, cache.latest_tick()),
		1800.0
	);
	assert_eq!(
		protogrid_core::sim::per_minute(a.consumed, cache.latest_tick()),
		900.0
	);

	let iron = cache.item(&item("iron")).expect("iron");
	assert_eq!((iron.produced, iron.consumed), (30, 0));
	assert_eq!(iron.produced_rate, 1800.0);
	assert_eq!(iron.consumed_rate, 0.0);
	assert_eq!(iron.surplus, 1800.0);
	assert_eq!(iron.stock, 7.5);
	assert_eq!(iron.history.len(), 2);
	assert_eq!(
		iron.history[1],
		ItemPoint {
			tick: 50,
			produced: 1800.0,
			consumed: 0.0,
			surplus: 1800.0,
			stock: 7.5,
		}
	);

	let water = cache.item(&item("water")).expect("water");
	assert_eq!((water.produced, water.consumed), (0, 15));
	assert_eq!(water.surplus, -900.0);
	assert_eq!(water.stock, 2.25);
}

#[test]
fn storage_moves_show_on_the_facility_but_not_as_item_production() {
	let mut cache = Cache::default();
	cache.observe(&tick(0, vec![(A, facility(Status::Running, &[], &[]))], &[]));
	let mut loader = facility(Status::Running, &[], &[]);
	loader.stored = counts(&[("iron", 20)]);
	let mut stash = facility(Status::Running, &[], &[]);
	stash.released = counts(&[("iron", 10)]);
	cache.observe(&tick(50, vec![(A, loader), (B, stash)], &[("iron", 30.0)]));

	let loader = cache.facilities().find(|(id, _)| **id == A).expect("loader").1;
	assert_eq!((loader.produced, loader.consumed), (0, 20));
	assert_eq!((loader.peak_produced, loader.peak_consumed), (0.0, 1200.0));

	let stash = cache.facilities().find(|(id, _)| **id == B).expect("stash").1;
	assert_eq!((stash.produced, stash.consumed), (10, 0));
	assert_eq!((stash.peak_produced, stash.peak_consumed), (600.0, 0.0));

	let iron = cache.item(&item("iron")).expect("iron");
	assert_eq!(
		(iron.produced, iron.consumed),
		(0, 0),
		"storage is neither production nor consumption"
	);
	assert_eq!(iron.stock, 30.0);
}

#[test]
fn exponential_average_reaches_63_percent_of_a_step_after_its_time_constant() {
	let ticks = |second: u64| second * u64::from(TICKS_PER_SECOND);
	let history: Vec<ItemPoint> = (0..=20)
		.map(|second| ItemPoint {
			tick: ticks(second),
			produced: if second == 0 { 0.0 } else { 100.0 },
			consumed: 0.0,
			surplus: 0.0,
			stock: 0.0,
		})
		.collect();
	let smoothed = exponential_average(&history, |point| point.produced, 20.0);
	assert!((smoothed[20] - 63.212_055_882_855_77).abs() < 1e-9);
}

#[test]
fn the_hovered_chart_point_is_the_nearest_sample_in_time() {
	let history = [0_u64, 50, 200].map(|tick| ItemPoint {
		tick,
		produced: 0.0,
		consumed: 0.0,
		surplus: 0.0,
		stock: 0.0,
	});
	assert_eq!(nearest_index(&history, 0, 200, 0.0), Some(0));
	assert_eq!(nearest_index(&history, 0, 200, 0.25), Some(1));
	assert_eq!(nearest_index(&history, 0, 200, 0.5), Some(1));
	assert_eq!(nearest_index(&history, 0, 200, 0.75), Some(2));
	assert_eq!(nearest_index(&history, 0, 200, 1.0), Some(2));
}

#[test]
fn the_settled_rate_averages_the_last_window_and_skips_the_start() {
	let point = |tick: u64, produced: f64| ItemPoint {
		tick,
		produced,
		consumed: 0.0,
		surplus: 0.0,
		stock: 0.0,
	};
	let history = [point(0, 0.0), point(50, 30.0), point(100, 30.0), point(150, 60.0)];
	assert_eq!(windowed_rate(&history, |point| point.produced, 1), 60.0);
	assert_eq!(windowed_rate(&history, |point| point.produced, 2), 45.0);
	assert_eq!(windowed_rate(&history, |point| point.produced, 10), 40.0);
}

#[test]
fn the_same_tick_is_not_sampled_twice() {
	let mut cache = Cache::default();
	cache.observe(&tick(
		0,
		vec![(A, facility(Status::Running, &[("iron", 0)], &[]))],
		&[],
	));
	cache.observe(&tick(
		0,
		vec![(A, facility(Status::Running, &[("iron", 100)], &[]))],
		&[],
	));

	assert_eq!(cache.sample_count(), 1);
	assert_eq!(cache.item(&item("iron")).expect("iron").produced, 0);
}

#[test]
fn a_reset_clears_the_history_and_the_next_run_starts_fresh() {
	let mut cache = Cache::default();
	cache.observe(&tick(
		0,
		vec![(A, facility(Status::Running, &[("iron", 0)], &[]))],
		&[],
	));
	cache.observe(&tick(
		50,
		vec![(A, facility(Status::Running, &[("iron", 30)], &[]))],
		&[],
	));
	assert_eq!(cache.sample_count(), 2);

	assert!(cache.observe(&tick(0, Vec::new(), &[])));
	assert_eq!(cache.sample_count(), 0);
	assert_eq!(cache.latest_tick(), 0);
	assert_eq!(cache.items().count(), 0);
	assert_eq!(cache.facilities().count(), 0);

	// The reset tick itself is not sampled; the new run begins once its tick moves.
	cache.observe(&tick(0, Vec::new(), &[]));
	assert_eq!(cache.sample_count(), 0);
	cache.observe(&tick(50, Vec::new(), &[]));
	assert_eq!(cache.sample_count(), 1);
}

#[test]
fn stock_is_carried_into_every_point_without_production() {
	let mut cache = Cache::default();
	cache.observe(&tick(0, Vec::new(), &[("iron", 5.0)]));
	cache.observe(&tick(50, Vec::new(), &[("iron", 7.5)]));

	let iron = cache.item(&item("iron")).expect("iron");
	assert_eq!((iron.produced, iron.consumed), (0, 0));
	assert_eq!(iron.stock, 7.5);
	assert_eq!(iron.history.len(), 2);
	assert_eq!(iron.history[0].stock, 5.0);
	assert_eq!(iron.history[1].stock, 7.5);
	assert_eq!(iron.history[1].produced, 0.0);
}
