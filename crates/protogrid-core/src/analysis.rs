// SPDX-License-Identifier: MPL-2.0
//! Review of one sheet: what is wired wrong, what it makes net per minute and how compact it is.
//!
//! Warnings are advice and never block an edit. Item flow on belts is not modelled, so a feed is
//! flagged only when its recipe takes no item of the conduit's kind at all.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::Serialize;

use crate::calc::{Rates, sheet_throughput};
use crate::catalog::{BuildingDef, Catalog, Flow, ItemId, Layer, Logistics, RecipeDef, Side};
use crate::formation::ArrayArea;
use crate::geometry::{Placement, Rect, Tile};
use crate::model::{Conduit, ConduitEnd, ConduitId, Facility, FacilityId, PortRef, Sheet};
use crate::power::{PowerReport, power_report};
use crate::support::heading;
use crate::topology::Topology;

/// A problem or a doubt about a sheet, named by the facilities or conduits it concerns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Warning {
	/// A consumer outside every power coverage area.
	Unpowered { facility: FacilityId },
	/// A facility whose building runs recipes but which has none set.
	NoRecipe { facility: FacilityId },
	/// A facility with a recipe and no conduit on any of its ports for one flow direction.
	MissingFlow { facility: FacilityId, flow: Flow },
	/// A conduit into a facility whose recipe takes no item the conduit carries.
	UnusedFeed {
		conduit: ConduitId,
		facility: FacilityId,
	},
	/// A conduit that starts or ends on `tile` with no port and no conduit of its layer to continue
	/// into or come from.
	DanglingEnd {
		conduit: ConduitId,
		end: ConduitEnd,
		tile: Tile,
	},
	/// A recipe whose environment gate no provider covers.
	OutsideEnvironment { facility: FacilityId, gas: ItemId },
	/// Two environment providers whose areas overlap; the game requires them apart.
	EnvironmentOverlap { first: FacilityId, second: FacilityId },
	/// A Gas Dispersing Unit with no conduit on its gas input.
	EnvironmentUnfed { facility: FacilityId },
	/// A facility whose dedicated activation port has no conduit.
	MissingActivation { facility: FacilityId },
	/// Two production ports that touch without a belt, pipe or support unit between them and leave a
	/// body without a usable port of that flow and layer.
	DirectContact { first: PortRef, second: PortRef },
	/// A belt with a tile outside the AIC area. Pipes may lie outside it.
	ConduitOutsideAic { conduit: ConduitId },
	/// A building with a tile outside the AIC area, other than a pipe unit, an underground end or a
	/// sim-only Spawner.
	FacilityOutsideAic { facility: FacilityId },
	/// A Depot Bus Section with no chain of touching sections back to a Depot Bus Port, left behind
	/// when the port or a section between them was deleted or moved.
	DepotSectionOrphan { facility: FacilityId },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Analysis {
	pub warnings: Vec<Warning>,
	/// Items per minute the sheet makes beyond what it uses; negative where it draws one from outside.
	pub net: Rates,
	pub layout: Layout,
	/// Every array area the forges of luminance project, in tile order.
	pub arrays: Vec<ArrayArea>,
}

/// How compact a sheet is. Counts are tiles, except `facilities` and `bridges`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Layout {
	pub facilities: usize,
	pub bridges: usize,
	/// Tiles of every belt run.
	pub belt_tiles: usize,
	/// Tiles of every pipe run.
	pub pipe_tiles: usize,
	/// The smallest box holding every facility and conduit; `None` for an empty sheet.
	pub bounds: Option<Bounds>,
	/// Tiles inside `bounds`.
	pub area: usize,
	pub occupied_tiles: usize,
	pub empty_tiles: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Bounds {
	pub min: Tile,
	pub width: usize,
	pub height: usize,
}

/// Reviews `sheet` against `catalog`.
pub fn analyze(sheet: &Sheet, catalog: &Catalog) -> Analysis {
	let power = power_report(sheet, catalog);
	let touching = touching_ports(sheet, catalog);
	let warnings = [
		power_warnings(&power),
		facility_warnings(sheet, catalog, &touching),
		environment_warnings(sheet, catalog, &touching),
		direct_contact_warnings(sheet, catalog),
		feed_warnings(sheet, catalog),
		dangling_warnings(sheet),
		outside_aic_warnings(sheet, catalog),
		depot_warnings(sheet, catalog),
	]
	.into_iter()
	.flatten()
	.collect();
	Analysis {
		warnings,
		net: sheet_throughput(sheet, catalog).net(),
		layout: layout(sheet, catalog),
		arrays: crate::formation::areas(sheet, catalog),
	}
}

fn power_warnings(power: &PowerReport) -> Vec<Warning> {
	power
		.unpowered
		.iter()
		.map(|&facility| Warning::Unpowered { facility })
		.collect()
}

fn facility_warnings(sheet: &Sheet, catalog: &Catalog, touching: &BTreeSet<PortRef>) -> Vec<Warning> {
	sheet
		.facilities
		.iter()
		.flat_map(|(&facility, placed)| facility_issues(sheet, catalog, facility, placed, touching))
		.collect()
}

fn facility_issues(
	sheet: &Sheet,
	catalog: &Catalog,
	facility: FacilityId,
	placed: &Facility,
	touching: &BTreeSet<PortRef>,
) -> Vec<Warning> {
	let Some(def) = catalog.building(&placed.building) else {
		return Vec::new();
	};
	if placed.recipes().next().is_some() {
		missing_flows(sheet, facility, def, touching)
	} else if def.formation_slots.is_none() && catalog.recipes_for(def).next().is_some() {
		// A forge of luminance runs arrays rather than a recipe: the formation craft in the catalog is
		// for the calculator, not something the player sets on the building.
		vec![Warning::NoRecipe { facility }]
	} else {
		Vec::new()
	}
}

/// One warning per direction a recipe facility has ports for and no conduit on any of them. A unit
/// with several input or output ports needs only one of each wired, so a spare port is no warning.
/// Two ports that face each other count as wired without a conduit, as the simulation reads them.
fn missing_flows(
	sheet: &Sheet,
	facility: FacilityId,
	def: &BuildingDef,
	touching: &BTreeSet<PortRef>,
) -> Vec<Warning> {
	let mut connected: Vec<Flow> = sheet
		.conduits
		.values()
		.flat_map(Conduit::ports)
		.filter(|port| port.facility == facility)
		.filter_map(|port| def.ports.get(port.port).map(|def| def.flow))
		.collect();
	connected.extend(
		def.ports
			.iter()
			.enumerate()
			.filter(|(port, _)| {
				touching.contains(&PortRef {
					facility,
					port: *port,
				})
			})
			.map(|(_, port)| port.flow),
	);
	[Flow::Input, Flow::Output]
		.into_iter()
		.filter(|flow| !connected.contains(flow))
		.filter(|flow| def.ports.iter().any(|port| port.flow == *flow))
		.map(|flow| Warning::MissingFlow { facility, flow })
		.collect()
}

/// Environment areas, the gases they provide and the facilities whose recipes need them.
fn environment_warnings(sheet: &Sheet, catalog: &Catalog, touching: &BTreeSet<PortRef>) -> Vec<Warning> {
	let topology = Topology::new(sheet, catalog);
	let placed: Vec<(FacilityId, Placement<'_>)> = topology.placements().collect();
	let providers: Vec<(FacilityId, Rect)> = placed
		.iter()
		.filter_map(|(id, placement)| Some((*id, placement.environment_area()?)))
		.collect();
	let cover = topology.environment_cover();
	let mut warnings = Vec::new();
	for (index, (first, area)) in providers.iter().enumerate() {
		for (second, other) in providers.iter().skip(index + 1) {
			if area.overlaps(*other) {
				warnings.push(Warning::EnvironmentOverlap {
					first: *first,
					second: *second,
				});
			}
		}
		let def = placed
			.iter()
			.find(|(id, _)| id == first)
			.map(|(_, placement)| placement.def);
		if def.is_some_and(|def| !has_input_conduit(sheet, *first, def, touching)) {
			warnings.push(Warning::EnvironmentUnfed { facility: *first });
		}
	}
	for (facility, placement) in &placed {
		let Some(def) = catalog.building(&placement.def.id) else {
			continue;
		};
		if let Some(activation) = &def.activation
			&& !has_conduit(sheet, *facility, usize::from(activation.port), touching)
		{
			warnings.push(Warning::MissingActivation { facility: *facility });
		}
		for recipe in sheet
			.facilities
			.get(facility)
			.into_iter()
			.flat_map(|placed| placed.recipes())
			.filter_map(|id| catalog.recipe(id))
		{
			let Some(gas) = &recipe.required_environment else {
				continue;
			};
			let covered = cover
				.get(facility)
				.and_then(|by_gas| by_gas.get(gas))
				.is_some_and(|providers| !providers.is_empty());
			if !covered {
				warnings.push(Warning::OutsideEnvironment {
					facility: *facility,
					gas: gas.clone(),
				});
			}
		}
	}
	warnings
}

/// Whether any conduit ends on a port of `facility`, or a facing port wires it.
fn has_conduit(sheet: &Sheet, facility: FacilityId, port: usize, touching: &BTreeSet<PortRef>) -> bool {
	touching.contains(&PortRef { facility, port })
		|| sheet
			.conduits
			.values()
			.flat_map(Conduit::ports)
			.any(|used| used.facility == facility && used.port == port)
}

/// Whether any conduit ends on an input port of `def`, or a facing port wires one.
fn has_input_conduit(
	sheet: &Sheet,
	facility: FacilityId,
	def: &BuildingDef,
	touching: &BTreeSet<PortRef>,
) -> bool {
	def.ports
		.iter()
		.enumerate()
		.any(|(port, def)| def.flow == Flow::Input && has_conduit(sheet, facility, port, touching))
}

/// Ports that face each other across a tile boundary with the same layer, so the simulation wires
/// them without a conduit: a splitter or control port dropped right in front of a port.
pub fn touching_ports(sheet: &Sheet, catalog: &Catalog) -> BTreeSet<PortRef> {
	Topology::new(sheet, catalog)
		.touching_links()
		.into_iter()
		.flat_map(|(from, to)| [from, to])
		.collect()
}

/// Direct touches between production ports that cost a facility its last usable port on that flow
/// and layer; supports and underground ends may always touch, and a body with a spare port can
/// afford to lose one to the body beside it.
fn direct_contact_warnings(sheet: &Sheet, catalog: &Catalog) -> Vec<Warning> {
	invalid_direct_contacts(sheet, catalog)
		.into_iter()
		.map(|(first, second)| Warning::DirectContact { first, second })
		.collect()
}

/// The direct contacts validation rejects: two production ports meet with no belt or pipe between them,
/// and at least one side has no other port of that flow and layer whose outside tile it could use.
pub fn invalid_direct_contacts(sheet: &Sheet, catalog: &Catalog) -> Vec<(PortRef, PortRef)> {
	let topology = Topology::new(sheet, catalog);
	let occupied: HashSet<Tile> = topology
		.placements()
		.filter(|(_, placement)| !placement.def.joins_directly())
		.flat_map(|(_, placement)| placement.footprint().tiles())
		.collect();
	let production = |port: PortRef| {
		topology
			.placement(port.facility)
			.is_some_and(|placement| !placement.def.joins_directly())
	};
	topology
		.touching_links()
		.into_iter()
		.filter(|(output, input)| {
			production(*output)
				&& production(*input)
				&& (!has_spare_port(sheet, &topology, *output, &occupied)
					|| !has_spare_port(sheet, &topology, *input, &occupied))
		})
		.collect()
}

/// Whether `port` can still hand its item on: another port of the same flow and layer opens onto a
/// sheet tile that no production body covers, so a belt, pipe or support unit can use it.
fn has_spare_port(sheet: &Sheet, topology: &Topology, port: PortRef, occupied: &HashSet<Tile>) -> bool {
	let Some(placement) = topology.placement(port.facility) else {
		return false;
	};
	let Some(contacted) = placement.port(port.port) else {
		return false;
	};
	placement.ports().any(|other| {
		other.flow == contacted.flow
			&& other.layer == contacted.layer
			&& sheet.contains(other.outside())
			&& !occupied.contains(&other.outside())
	})
}

/// A conduit into a facility whose recipe takes nothing the conduit carries. An item the catalog does
/// not know counts as carried, so it is never flagged.
fn feed_warnings(sheet: &Sheet, catalog: &Catalog) -> Vec<Warning> {
	sheet
		.conduits
		.iter()
		.filter_map(|(&conduit, run)| {
			let port = run.to?;
			let facility = port.facility;
			let placed = sheet.facilities.get(&facility)?;
			let def = catalog.building(&placed.building)?;
			// An activation feed is a dedicated catalyst input, not a recipe input.
			if def
				.activation
				.as_ref()
				.is_some_and(|activation| usize::from(activation.port) == port.port)
			{
				return None;
			}
			let recipes: Vec<&RecipeDef> = placed.recipes().filter_map(|id| catalog.recipe(id)).collect();
			let used = recipes
				.iter()
				.any(|recipe| takes_carried(recipe, catalog, run.layer));
			(!used && !recipes.is_empty()).then_some(Warning::UnusedFeed { conduit, facility })
		})
		.collect()
}

/// The ends of conduits that run into nothing: no port, and no tile of another conduit of the same layer
/// where the flow would continue (for a start: where it would come from). A one-tile run is joined by
/// any neighbouring conduit tile.
fn dangling_warnings(sheet: &Sheet) -> Vec<Warning> {
	let owner: HashMap<(Layer, Tile), ConduitId> = sheet
		.conduits
		.iter()
		.flat_map(|(&id, run)| run.path.tiles().iter().map(move |&tile| ((run.layer, tile), id)))
		.collect();
	let joined = |run: &Conduit, id: ConduitId, tiles: &[Tile]| {
		tiles
			.iter()
			.any(|tile| owner.get(&(run.layer, *tile)).is_some_and(|&other| other != id))
	};
	let mut warnings = Vec::new();
	for (&id, run) in &sheet.conduits {
		for end in [ConduitEnd::From, ConduitEnd::To] {
			if run.port(end).is_some() {
				continue;
			}
			let (tile, beyond) = open_end(run, end);
			if !joined(run, id, &beyond) {
				warnings.push(Warning::DanglingEnd {
					conduit: id,
					end,
					tile,
				});
			}
		}
	}
	warnings
}

fn depot_warnings(sheet: &Sheet, catalog: &Catalog) -> Vec<Warning> {
	sheet
		.orphan_sections(catalog)
		.into_iter()
		.map(|facility| Warning::DepotSectionOrphan { facility })
		.collect()
}

/// Belts and buildings with a tile outside the AIC area. Pipes, pipe units, underground ends and
/// sim-only buildings are exempt.
fn outside_aic_warnings(sheet: &Sheet, catalog: &Catalog) -> Vec<Warning> {
	let aic = sheet.aic();
	let facilities = sheet.facilities.iter().filter_map(|(&facility, placed)| {
		let def = catalog.building(&placed.building)?;
		let footprint = Placement {
			def,
			at: placed.at,
			rotation: placed.rotation,
		}
		.footprint();
		let outside = footprint.tiles().any(|tile| !aic.contains(tile));
		(outside && !is_exempt_from_aic(def)).then_some(Warning::FacilityOutsideAic { facility })
	});
	let conduits = sheet.conduits.iter().filter_map(|(&conduit, run)| {
		let outside = run.path.tiles().iter().any(|&tile| !aic.contains(tile));
		(outside && run.layer == Layer::Belt).then_some(Warning::ConduitOutsideAic { conduit })
	});
	facilities.chain(conduits).collect()
}

/// Whether a building may stand outside the AIC area without a warning.
fn is_exempt_from_aic(def: &BuildingDef) -> bool {
	def.sim_only
		|| matches!(
			def.logistics,
			Some(Logistics::UndergroundInlet | Logistics::UndergroundOutlet)
		)
		|| (def.is_conduit_unit() && def.ports.iter().all(|port| port.layer == Layer::Pipe))
}

/// The end tile of a conduit and the tiles another conduit could join it on.
fn open_end(run: &Conduit, end: ConduitEnd) -> (Tile, Vec<Tile>) {
	let tiles = run.path.tiles();
	let (tile, next) = match end {
		ConduitEnd::From => (run.path.first(), tiles.get(1)),
		ConduitEnd::To => (run.path.last(), tiles.len().checked_sub(2).map(|i| &tiles[i])),
	};
	let beyond = match next {
		Some(&inner) => vec![tile.neighbor(heading(inner, tile))],
		None => Side::ALL.iter().map(|&side| tile.neighbor(side)).collect(),
	};
	(tile, beyond)
}

fn takes_carried(recipe: &RecipeDef, catalog: &Catalog, layer: Layer) -> bool {
	recipe.inputs.iter().any(|stack| {
		catalog
			.item(&stack.item)
			.is_none_or(|item| layer.carries(item.kind))
	})
}

fn layout(sheet: &Sheet, catalog: &Catalog) -> Layout {
	let tiles = occupied_tiles(sheet, catalog);
	let bounds = bounds_of(&tiles);
	let area = bounds.map_or(0, |bounds| bounds.width * bounds.height);
	Layout {
		facilities: sheet.facilities.len(),
		bridges: bridge_count(sheet, catalog),
		belt_tiles: run_tiles(sheet, Layer::Belt),
		pipe_tiles: run_tiles(sheet, Layer::Pipe),
		bounds,
		area,
		occupied_tiles: tiles.len(),
		empty_tiles: area - tiles.len(),
	}
}

fn occupied_tiles(sheet: &Sheet, catalog: &Catalog) -> BTreeSet<Tile> {
	let footprints = sheet.facilities.values().filter_map(|placed| {
		let def = catalog.building(&placed.building)?;
		Some(
			Placement {
				def,
				at: placed.at,
				rotation: placed.rotation,
			}
			.footprint(),
		)
	});
	let runs = sheet
		.conduits
		.values()
		.flat_map(|run| run.path.tiles().iter().copied());
	footprints.flat_map(|rect| rect.tiles()).chain(runs).collect()
}

fn bounds_of(tiles: &BTreeSet<Tile>) -> Option<Bounds> {
	let min_x = tiles.iter().map(|tile| tile.x).min()?;
	let min_y = tiles.iter().map(|tile| tile.y).min()?;
	let max_x = tiles.iter().map(|tile| tile.x).max()?;
	let max_y = tiles.iter().map(|tile| tile.y).max()?;
	Some(Bounds {
		min: Tile::new(min_x, min_y),
		width: extent(min_x, max_x),
		height: extent(min_y, max_y),
	})
}

/// The tiles from `min` to `max`, both ends included.
fn extent(min: i32, max: i32) -> usize {
	(max - min).unsigned_abs() as usize + 1
}

fn run_tiles(sheet: &Sheet, layer: Layer) -> usize {
	sheet
		.conduits
		.values()
		.filter(|run| run.layer == layer)
		.map(|run| run.path.tiles().len())
		.sum()
}

fn bridge_count(sheet: &Sheet, catalog: &Catalog) -> usize {
	sheet
		.facilities
		.values()
		.filter(|placed| {
			catalog
				.building(&placed.building)
				.is_some_and(|def| def.logistics == Some(Logistics::Bridge))
		})
		.count()
}
