// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;
use std::time::Instant;

use protogrid_core::catalog::Catalog;
use protogrid_core::sim::{Status, TickSim};
use protogrid_core::{Document, Session};
use serde_json::Value;

fn main() {
	let path = std::env::args().nth(1).expect("a fixture path");
	let ticks: u64 = std::env::args()
		.nth(2)
		.map_or(1_000_000, |arg| arg.parse().expect("a tick count"));
	let step: u64 = std::env::args()
		.nth(3)
		.map_or(100_000, |arg| arg.parse().expect("a report step"));
	let json = std::fs::read_to_string(path).expect("read the fixture");
	let mut value: Value = serde_json::from_str(&json).expect("parse the fixture");
	value["blueprint"]["sheets"]
		.as_object_mut()
		.expect("sheets")
		.retain(|key, _| key == "2102");
	let document = Document::from_json(&value.to_string()).expect("parse the document");
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let session = Session::open(catalog, document).expect("open the document");
	let blueprint = session.blueprint();
	let scenario = blueprint.scenario().clone();
	let mut sim = TickSim::new(blueprint, session.catalog(), &scenario);
	let start = Instant::now();
	let mut played = 0;
	while played < ticks {
		let chunk = step.min(ticks - played);
		sim.run(chunk);
		played += chunk;
		let state = sim.state();
		let produced: u64 = state
			.facilities
			.values()
			.flat_map(|facility| facility.produced.values())
			.sum();
		let consumed: u64 = state
			.facilities
			.values()
			.flat_map(|facility| facility.consumed.values())
			.sum();
		println!(
			"tick {played}: produced {produced}, consumed {consumed}, elapsed {:?}",
			start.elapsed()
		);
		if played == ticks {
			let mut statuses = std::collections::BTreeMap::new();
			for facility in state.facilities.values() {
				let name = match &facility.status {
					Status::Running => "running",
					Status::Starved { .. } => "starved",
					Status::Environment { .. } => "environment",
					Status::Activation { .. } => "activation",
					Status::Clogged => "clogged",
					Status::Overfed => "overfed",
					Status::Unpowered => "unpowered",
					Status::Unconnected => "unconnected",
					Status::Idle => "idle",
				};
				*statuses.entry(name).or_insert(0usize) += 1;
			}
			println!("statuses: {statuses:?}");
		}
	}
	let elapsed = start.elapsed();
	println!(
		"{ticks} ticks in {elapsed:?} => {:.0} ticks/s",
		ticks as f64 / elapsed.as_secs_f64()
	);
}
