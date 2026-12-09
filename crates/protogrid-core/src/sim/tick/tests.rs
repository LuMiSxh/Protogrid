// SPDX-License-Identifier: MPL-2.0

use super::RebuildingPool;
use crate::catalog::{ItemId, Rebuilding, RebuildingBatch};

fn item(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

fn spec(batch: &[(&str, u32)], cap: u32) -> Rebuilding {
	Rebuilding {
		batch: batch
			.iter()
			.map(|&(id, count)| RebuildingBatch {
				item: item(id),
				count,
			})
			.collect(),
		cap,
		period_seconds: 10,
	}
}

#[test]
fn a_rebuilding_attempt_spends_the_whole_batch_or_nothing() {
	let mut pool = RebuildingPool::new(spec(&[("a", 10), ("b", 5)], 100));
	for _ in 0..10 {
		assert!(pool.deposit(&item("a")));
	}
	for _ in 0..4 {
		assert!(pool.deposit(&item("b")));
	}

	pool.supply(500);
	let short = pool.tick();
	assert_eq!(short.stock[&item("a")], 10, "a failed attempt spends nothing");
	assert_eq!(short.stock[&item("b")], 4);
	assert!(short.spent.is_empty());

	assert!(pool.deposit(&item("b")));
	pool.supply(1000);
	let full = pool.tick();
	assert_eq!(full.stock.get(&item("a")).copied().unwrap_or(0), 0);
	assert_eq!(full.stock.get(&item("b")).copied().unwrap_or(0), 0);
	assert_eq!(full.spent[&item("a")], 10);
	assert_eq!(full.spent[&item("b")], 5);
}

#[test]
fn a_rebuilding_pool_stops_at_its_cap_and_refuses_other_items() {
	let mut pool = RebuildingPool::new(spec(&[("a", 1)], 2));
	assert!(pool.deposit(&item("a")));
	assert!(pool.deposit(&item("a")));
	assert!(!pool.deposit(&item("a")), "the stock is at its cap");
	assert!(!pool.deposit(&item("b")), "only the batch items are accepted");

	let tick = pool.tick();
	assert_eq!(tick.stock[&item("a")], 2);
	assert_eq!(tick.deposited[&item("a")], 2);
	assert!(!tick.deposited.contains_key(&item("b")));
}
