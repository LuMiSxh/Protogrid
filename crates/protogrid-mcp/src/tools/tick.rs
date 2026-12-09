// SPDX-License-Identifier: MPL-2.0
//! The tick simulation tools: `tick_reset`, `tick_run` and `tick_state`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use protogrid_core::catalog::{Catalog, ItemId};
use protogrid_core::sim::{self, Slot, TickSim, TickState};
use protogrid_core::{Blueprint, ConduitId, Error, FacilityId, SheetId};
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

/// Most ticks one `tick_run` call plays: seven days of game time at 50 ticks a second.
pub(super) const MAX_RUN_TICKS: u64 = 30_240_000;

/// Keeps a drawn seed within the integers a JSON number carries exactly.
const RANDOM_SEED_MASK: u64 = (1 << 53) - 1;

/// Ticks played between two looks at the session: about 0.1 s on a 230-facility blueprint in a release
/// build. A blueprint edit made during a long run reaches the simulation at the next chunk, and
/// `tick_state` can answer between chunks.
const RUN_CHUNK_TICKS: u64 = 25_000;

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
	/// Limits the answer to this sheet's facilities, conduits and depot.
	#[serde(default)]
	sheet: Option<SheetId>,
	/// Drops the conduit list and a facility's buffers, keeping its status and counters, and adds
	/// the per-sheet `sheets` summary.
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
	sheet: Option<SheetId>,
	#[serde(default)]
	summary_only: bool,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct TickResetArgs {
	/// The run seed, or `"random"` for a fresh one; the default seed when left out.
	#[serde(default)]
	seed: Option<SeedArg>,
	#[serde(default)]
	sheet: Option<SheetId>,
	#[serde(default)]
	summary_only: bool,
}

/// The `seed` of `tick_reset`: a fixed seed, or the word `random`.
#[derive(Deserialize)]
#[serde(untagged)]
enum SeedArg {
	Fixed(u64),
	Random(RandomWord),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum RandomWord {
	Random,
}

impl SeedArg {
	/// The seed to run with; `random` draws from the OS here, so the simulation itself stays pure.
	/// A drawn seed fits 53 bits, so a JSON client reads it back exactly.
	fn resolve(&self) -> Result<u64, ToolError> {
		match self {
			Self::Fixed(seed) => Ok(*seed),
			Self::Random(RandomWord::Random) => {
				let mut bytes = [0u8; 8];
				getrandom::fill(&mut bytes)
					.map_err(|error| ToolError::new("RandomUnavailable", error.to_string()))?;
				Ok(u64::from_le_bytes(bytes) & RANDOM_SEED_MASK)
			}
		}
	}
}

/// What one sheet holds, copied out of the blueprint so the session lock can be released.
struct SheetScope {
	id: SheetId,
	facilities: BTreeSet<FacilityId>,
	conduits: BTreeSet<ConduitId>,
}

/// How a tick state is reported: which sheets and facilities it keeps, and how much of each.
struct View {
	facilities: Option<BTreeSet<FacilityId>>,
	/// The sheets kept, empty when the answer is neither limited to a sheet nor a summary.
	sheets: Vec<SheetScope>,
	limited: bool,
	detail: Detail,
}

impl TickStateArgs {
	fn facility_filter(&self) -> Option<BTreeSet<FacilityId>> {
		self.facilities.as_ref().map(|ids| ids.iter().copied().collect())
	}
}

impl AgentTools {
	pub(super) fn tick_reset(&self, args: TickResetArgs) -> Result<Value, ToolError> {
		let view = self.view(None, args.sheet, args.summary_only)?;
		let seed = args
			.seed
			.as_ref()
			.map_or(Ok(sim::DEFAULT_SEED), SeedArg::resolve)?;
		let (sim, revision) = {
			let session = self.shared.lock();
			let blueprint = session.blueprint();
			let sim = TickSim::seeded(blueprint, session.catalog(), blueprint.scenario(), seed);
			(sim, session.revision())
		};
		let state = sim.state();
		*lock_unpoisoned(&self.ticks) = Some(TickRun { revision, sim });
		Ok(tick_json(&state, &view))
	}

	pub(super) fn tick_run(&self, args: TickRunArgs) -> Result<Value, ToolError> {
		let ticks = args.ticks()?;
		let view = self.view(args.facility_filter(), args.sheet, args.summary_only)?;
		let mut left = ticks;
		while left > RUN_CHUNK_TICKS {
			self.play(|sim| sim.run(RUN_CHUNK_TICKS))?;
			left -= RUN_CHUNK_TICKS;
		}
		self.with_ticks(&view, |sim| {
			sim.run(left);
			sim.state()
		})
	}

	pub(super) fn tick_state(&self, args: TickStateArgs) -> Result<Value, ToolError> {
		let view = self.view(args.facility_filter(), args.sheet, args.summary_only)?;
		self.with_ticks(&view, |sim| sim.state())
	}

	/// The sheets a report covers: `sheet` alone, or every sheet when only a summary is asked for.
	fn view(
		&self,
		facilities: Option<BTreeSet<FacilityId>>,
		sheet: Option<SheetId>,
		summary_only: bool,
	) -> Result<View, ToolError> {
		let detail = Detail::of(summary_only);
		let mut sheets = Vec::new();
		if sheet.is_some() || summary_only {
			let session = self.shared.lock();
			let blueprint = session.blueprint();
			let scope = |(&id, found): (&SheetId, &protogrid_core::Sheet)| SheetScope {
				id,
				facilities: found.facilities.keys().copied().collect(),
				conduits: found.conduits.keys().copied().collect(),
			};
			match sheet {
				Some(id) => {
					let found = blueprint.sheet(id).ok_or(Error::UnknownSheet(id))?;
					sheets.push(scope((&id, found)));
				}
				None => sheets.extend(blueprint.sheets().iter().map(scope)),
			}
		}
		Ok(View {
			facilities,
			sheets,
			limited: sheet.is_some(),
			detail,
		})
	}

	/// [`AgentTools::play`] that reports the tick state `play` returns.
	fn with_ticks(
		&self,
		view: &View,
		play: impl FnOnce(&mut TickSim) -> TickState,
	) -> Result<Value, ToolError> {
		let state = self.play(play)?;
		Ok(tick_json(&state, view))
	}

	/// Runs `play` on the tick simulation, applying a blueprint that changed since the last call first.
	///
	/// The session lock is released before the tick lock is taken, so the two are never nested. The
	/// session's revision says whether anything changed, so the blueprint is only copied when it did.
	fn play<T>(&self, play: impl FnOnce(&mut TickSim) -> T) -> Result<T, ToolError> {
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
		Ok(play(&mut run.sim))
	}
}

fn no_simulation() -> ToolError {
	ToolError::new("NoTickSimulation", "call tick_reset first")
}

/// The tick state without what is empty or zero, which is most of it on a large blueprint.
/// `view` limits the facility map to its facilities and, when `limited`, its sheet, and says whether the
/// conduit list and each facility's buffers are kept; a summary adds [`sheets_json`].
fn tick_json(state: &TickState, view: &View) -> Value {
	let summary = view.detail == Detail::Summary;
	let in_sheet =
		|id: &FacilityId| !view.limited || view.sheets.iter().any(|sheet| sheet.facilities.contains(id));
	let kept: serde_json::Map<String, Value> = state
		.facilities
		.iter()
		.filter(|(id, _)| in_sheet(id) && view.facilities.as_ref().is_none_or(|ids| ids.contains(id)))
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
				]
			};
			for (name, counts) in fields {
				if counts.as_object().is_some_and(|counts| !counts.is_empty()) {
					entry[name] = counts;
				}
			}
			if !facility.storage.is_empty() {
				entry["storage"] = slots_json(&facility.storage);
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
		"seed": state.seed,
		"facilities": kept,
	});
	if !summary {
		let conduits: serde_json::Map<String, Value> = state
			.conduits
			.iter()
			.filter(|(id, _)| !view.limited || view.sheets.iter().any(|sheet| sheet.conduits.contains(id)))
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
	let depots: BTreeMap<_, _> = state
		.depots
		.iter()
		.filter(|(id, _)| !view.limited || view.sheets.iter().any(|sheet| sheet.id == **id))
		.collect();
	answer["depots"] = json!(depots);
	if !state.rebuilding.is_empty() {
		let rebuilding: BTreeMap<_, _> = state
			.rebuilding
			.iter()
			.filter(|(id, _)| !view.limited || view.sheets.iter().any(|sheet| sheet.id == **id))
			.collect();
		answer["rebuilding"] = json!(rebuilding);
	}
	if summary {
		answer["sheets"] = sheets_json(state, &view.sheets);
	}
	answer
}

/// A Protocol Stash's slots in order, numbered from 1: `{slot, item, count}` for a full one and
/// `{slot, empty: true}` for an empty one.
fn slots_json(slots: &[Option<Slot>]) -> Value {
	slots
		.iter()
		.enumerate()
		.map(|(index, slot)| match slot {
			Some(slot) => json!({ "slot": index + 1, "item": slot.item, "count": slot.count }),
			None => json!({ "slot": index + 1, "empty": true }),
		})
		.collect()
}

/// Per sheet: how many facilities are in each status, a Protocol Stash's summed `storage`, and the
/// depot's and Rebuilding Depot's `stock` in whole items. Empty parts are left out.
fn sheets_json(state: &TickState, sheets: &[SheetScope]) -> Value {
	let entries: serde_json::Map<String, Value> = sheets
		.iter()
		.map(|sheet| {
			let mut statuses: BTreeMap<String, u64> = BTreeMap::new();
			let mut storage: BTreeMap<&ItemId, u64> = BTreeMap::new();
			for facility in sheet.facilities.iter().filter_map(|id| state.facilities.get(id)) {
				*statuses.entry(status_name(&facility.status)).or_default() += 1;
				for slot in facility.storage.iter().flatten() {
					*storage.entry(&slot.item).or_default() += u64::from(slot.count);
				}
			}
			let mut entry = json!({ "statuses": statuses });
			if !storage.is_empty() {
				entry["storage"] = json!(storage);
			}
			let mut stock: BTreeMap<ItemId, u64> = BTreeMap::new();
			if let Some(depot) = state.depots.get(&sheet.id) {
				for (item, amount) in &depot.stock {
					// The pool hands out whole items within 1e-9, so a stock a rounding error short counts.
					let whole = (amount + 1e-9).floor() as u64;
					if whole > 0 {
						*stock.entry(item.clone()).or_default() += whole;
					}
				}
			}
			if let Some(depot) = state.rebuilding.get(&sheet.id) {
				for (item, &amount) in &depot.stock {
					if amount > 0 {
						*stock.entry(item.clone()).or_default() += amount;
					}
				}
			}
			if !stock.is_empty() {
				entry["stock"] = json!(stock);
			}
			(sheet.id.0.to_string(), entry)
		})
		.collect();
	Value::Object(entries)
}

/// The status without its detail: `starved`, not `starved` with the missing items.
fn status_name(status: &sim::Status) -> String {
	match json!(status) {
		Value::String(name) => name,
		Value::Object(fields) => fields.keys().next().cloned().unwrap_or_default(),
		_ => String::new(),
	}
}
