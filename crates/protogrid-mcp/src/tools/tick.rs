// SPDX-License-Identifier: MPL-2.0
//! The tick simulation tools: `tick_reset`, `tick_run` and `tick_state`.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use protogrid_core::catalog::Catalog;
use protogrid_core::sim::{self, TickSim, TickState};
use protogrid_core::{Blueprint, FacilityId};
use serde::Deserialize;
use serde_json::{Value, json};

use super::error::ToolError;
use super::{AgentTools, Detail};
use crate::shared::lock_unpoisoned;

/// The simulation the `tick_*` tools play, with the session revision it last matched.
pub(super) struct TickRun {
	revision: u64,
	sim: TickSim,
}

/// The blueprint and catalog of the session at `revision`, copied out so the session lock can be released.
struct Snapshot {
	revision: u64,
	blueprint: Blueprint,
	catalog: Arc<Catalog>,
}

/// The tick simulation, empty until `tick_reset`.
pub(super) type TickSlot = Arc<Mutex<Option<TickRun>>>;

/// Most ticks one `tick_run` call plays: one hour of game time at 50 ticks a second.
pub(super) const MAX_RUN_TICKS: u64 = 180_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TickRunArgs {
	#[serde(default)]
	ticks: Option<u64>,
	#[serde(default)]
	seconds: Option<f64>,
	/// Limits the facility map to these ids.
	#[serde(default)]
	facilities: Option<Vec<FacilityId>>,
	/// Drops the conduit list and a facility's buffers, keeping its status and counters.
	#[serde(default)]
	summary_only: bool,
}

impl TickRunArgs {
	/// The ticks to play: `ticks`, or `seconds` converted at [`sim::TICKS_PER_SECOND`].
	fn ticks(&self) -> Result<u64, ToolError> {
		let ticks = match (self.ticks, self.seconds) {
			(Some(_), Some(_)) => {
				return Err(ToolError::new(
					"InvalidArguments",
					"give ticks or seconds, not both",
				));
			}
			(Some(ticks), None) => ticks,
			(None, Some(seconds)) => (seconds * f64::from(sim::TICKS_PER_SECOND)).round() as u64,
			(None, None) => {
				return Err(ToolError::new("InvalidArguments", "give ticks or seconds"));
			}
		};
		if !(1..=MAX_RUN_TICKS).contains(&ticks) {
			return Err(ToolError::new(
				"InvalidArguments",
				format!("ticks must be 1 to {MAX_RUN_TICKS}"),
			));
		}
		Ok(ticks)
	}

	fn facility_filter(&self) -> Option<BTreeSet<FacilityId>> {
		self.facilities.as_ref().map(|ids| ids.iter().copied().collect())
	}
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct TickStateArgs {
	#[serde(default)]
	facilities: Option<Vec<FacilityId>>,
	#[serde(default)]
	summary_only: bool,
}

impl TickStateArgs {
	fn facility_filter(&self) -> Option<BTreeSet<FacilityId>> {
		self.facilities.as_ref().map(|ids| ids.iter().copied().collect())
	}
}

impl AgentTools {
	pub(super) fn tick_reset(&self) -> Result<Value, ToolError> {
		let (sim, revision) = {
			let session = self.shared.lock();
			let blueprint = session.blueprint();
			let sim = TickSim::new(blueprint, session.catalog(), blueprint.scenario());
			(sim, session.revision())
		};
		let state = sim.state();
		*lock_unpoisoned(&self.ticks) = Some(TickRun { revision, sim });
		Ok(tick_json(&state, None, Detail::Full))
	}

	pub(super) fn tick_run(&self, args: TickRunArgs) -> Result<Value, ToolError> {
		let ticks = args.ticks()?;
		let filter = args.facility_filter();
		self.with_ticks(filter.as_ref(), Detail::of(args.summary_only), |sim| {
			sim.run(ticks);
			sim.state()
		})
	}

	pub(super) fn tick_state(&self, args: TickStateArgs) -> Result<Value, ToolError> {
		let filter = args.facility_filter();
		self.with_ticks(filter.as_ref(), Detail::of(args.summary_only), |sim| sim.state())
	}

	/// Runs `play` on the tick simulation, applying a blueprint that changed since the last call first.
	///
	/// The session lock is released before the tick lock is taken, so the two are never nested. The
	/// session's revision says whether anything changed, so the blueprint is only copied when it did.
	fn with_ticks(
		&self,
		facilities: Option<&BTreeSet<FacilityId>>,
		detail: Detail,
		play: impl FnOnce(&mut TickSim) -> TickState,
	) -> Result<Value, ToolError> {
		let seen = lock_unpoisoned(&self.ticks)
			.as_ref()
			.map(|run| run.revision)
			.ok_or_else(no_simulation)?;
		let snapshot = {
			let session = self.shared.lock();
			(session.revision() != seen).then(|| Snapshot {
				revision: session.revision(),
				blueprint: session.blueprint().clone(),
				catalog: session.shared_catalog(),
			})
		};
		let mut held = lock_unpoisoned(&self.ticks);
		let run = held.as_mut().ok_or_else(no_simulation)?;
		// A reset in between may already hold a newer revision than the snapshot.
		if let Some(Snapshot {
			revision,
			blueprint,
			catalog,
		}) = snapshot.filter(|snapshot| snapshot.revision > run.revision)
		{
			run.sim.update(&blueprint, &catalog, blueprint.scenario());
			run.revision = revision;
		}
		Ok(tick_json(&play(&mut run.sim), facilities, detail))
	}
}

fn no_simulation() -> ToolError {
	ToolError::new("NoTickSimulation", "call tick_reset first")
}

/// The tick state without what is empty or zero, which is most of it on a large blueprint.
/// `facilities` limits the facility map to those ids, and `detail` says whether the conduit list and
/// each facility's buffers are kept.
fn tick_json(state: &TickState, facilities: Option<&BTreeSet<FacilityId>>, detail: Detail) -> Value {
	let summary = detail == Detail::Summary;
	let kept: serde_json::Map<String, Value> = state
		.facilities
		.iter()
		.filter(|(id, _)| facilities.is_none_or(|ids| ids.contains(id)))
		.map(|(id, facility)| {
			let mut entry = json!({ "status": facility.status });
			let fields = if summary {
				vec![
					("produced", json!(facility.produced)),
					("consumed", json!(facility.consumed)),
					("stored", json!(facility.stored)),
					("released", json!(facility.released)),
				]
			} else {
				vec![
					("inputs", json!(facility.inputs)),
					("outputs", json!(facility.outputs)),
					("produced", json!(facility.produced)),
					("consumed", json!(facility.consumed)),
					("stored", json!(facility.stored)),
					("released", json!(facility.released)),
					("storage", json!(facility.storage)),
				]
			};
			for (name, counts) in fields {
				if counts.as_object().is_some_and(|counts| !counts.is_empty()) {
					entry[name] = counts;
				}
			}
			if !summary && facility.progress > 0.0 {
				entry["progress"] = json!(facility.progress);
			}
			if facility.passed > 0 {
				entry["passed"] = json!(facility.passed);
			}
			(id.0.to_string(), entry)
		})
		.collect();
	let mut answer = json!({
		"tick": state.tick,
		"seconds": state.tick as f64 / f64::from(sim::TICKS_PER_SECOND),
		"facilities": kept,
	});
	if !summary {
		let conduits: serde_json::Map<String, Value> = state
			.conduits
			.iter()
			.map(|(id, conduit)| {
				let mut entry = json!({ "items": conduit.items.len() });
				if !conduit.entered.is_empty() {
					entry["entered"] = json!(conduit.entered);
				}
				(id.0.to_string(), entry)
			})
			.collect();
		answer["conduits"] = json!(conduits);
	}
	answer["depots"] = json!(state.depots);
	answer
}
