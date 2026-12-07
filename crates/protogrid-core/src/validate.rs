// SPDX-License-Identifier: MPL-2.0
//! Whole-blueprint validation. Ops mutate a copy and run this once, so every rule lives here and
//! a batch only has to be valid at its end.

use std::collections::{HashMap, HashSet};

use crate::catalog::{
	BuildingDef, Catalog, Depot, Flow, FormationKind, ItemKind, LIMIT_STEP, Layer, Logistics, RecipeId, Side,
	Storage,
};

use crate::error::{Error, Result};
use crate::geometry::{Placement, PortPlacement, Tile};
use crate::model::{
	Blueprint, ConduitId, Facility, FacilityId, PortRef, Settings, Sheet, SheetId, StorageMode, Underground,
};
use crate::support::{
	Overlap, UNDERGROUND_MAX_LENGTH, overlap, passes, underground_tier, within_underground_reach,
};

impl Blueprint {
	/// Checks every rule, reporting the first violation in id order.
	pub fn validate(&self, catalog: &Catalog) -> Result<()> {
		self.sheets
			.iter()
			.try_for_each(|(&id, sheet)| sheet.validate(id, catalog))?;
		self.validate_scenario(catalog)
	}

	fn validate_scenario(&self, catalog: &Catalog) -> Result<()> {
		for (&facility, prime) in &self.scenario.primes {
			self.facility(facility).ok_or(Error::UnknownFacility(facility))?;
			if prime.count == 0 || prime.count > crate::sim::STACK_SIZE {
				return Err(Error::InvalidPrime {
					facility,
					count: prime.count,
					max: crate::sim::STACK_SIZE,
				});
			}
			if catalog.item(&prime.item).is_none() {
				return Err(Error::UnknownItem(prime.item.clone()));
			}
		}
		for (item, &rate) in &self.scenario.supplies.rates {
			if catalog.item(item).is_none() {
				return Err(Error::UnknownItem(item.clone()));
			}
			if !rate.is_finite() || rate < 0.0 {
				return Err(Error::InvalidSupply {
					item: item.clone(),
					rate,
				});
			}
		}
		for (&facility, &rate) in &self.scenario.sources {
			let (_, placed) = self.facility(facility).ok_or(Error::UnknownFacility(facility))?;
			let def = catalog
				.building(&placed.building)
				.ok_or_else(|| Error::UnknownBuilding(placed.building.clone()))?;
			if !def.can_source(catalog) {
				return Err(Error::NotASource(facility));
			}
			if def
				.extraction
				.as_ref()
				.is_some_and(|found| found.per_minute.is_some())
			{
				return Err(Error::RateFromData(facility));
			}
			if !rate.is_finite() || rate <= 0.0 {
				return Err(Error::InvalidRate { facility, rate });
			}
			let lane = placed
				.settings
				.item
				.as_ref()
				.and_then(|item| def.item_lane_cap(catalog, item));
			if let Some(max) = lane.filter(|max| def.sim_only && rate > f64::from(*max)) {
				return Err(Error::RateAboveLane { facility, rate, max });
			}
		}
		Ok(())
	}
}

impl Blueprint {
	/// Refuses `next` when a Depot Bus Section that is new or moved since `self` has no chain to a
	/// Depot Bus Port. A section that loses its chain by an edit elsewhere is left to the
	/// [`Warning::DepotSectionOrphan`](crate::analysis::Warning) review instead.
	pub(crate) fn check_new_sections(&self, next: &Blueprint, catalog: &Catalog) -> Result<()> {
		for (id, sheet) in &next.sheets {
			let before = self.sheets.get(id);
			let unplaced = sheet.orphan_sections(catalog).into_iter().find(|section| {
				let placed = &sheet.facilities[section];
				!before
					.and_then(|old| old.facilities.get(section))
					.is_some_and(|old| {
						(&old.building, old.at, old.rotation)
							== (&placed.building, placed.at, placed.rotation)
					})
			});
			if let Some(facility) = unplaced {
				return Err(Error::DepotSectionNeedsLink { facility });
			}
		}
		Ok(())
	}
}

impl Sheet {
	/// The Depot Bus Sections with no chain to a Depot Bus Port, in id order. A section chains when
	/// it shares a tile edge with a port or with a section that chains.
	///
	/// Assumption (not in aefo's game-rules.md): "touching" is a shared tile edge on any side of
	/// the footprint; a corner contact does not count.
	pub(crate) fn orphan_sections(&self, catalog: &Catalog) -> Vec<FacilityId> {
		let mut reached: HashSet<Tile> = HashSet::new();
		let mut pending: Vec<(FacilityId, HashSet<Tile>)> = Vec::new();
		for (&id, facility) in &self.facilities {
			let Some(def) = catalog.building(&facility.building) else {
				continue;
			};
			let tiles: HashSet<Tile> = Placement {
				def,
				at: facility.at,
				rotation: facility.rotation,
			}
			.footprint()
			.tiles()
			.collect();
			match def.depot {
				Some(Depot::Port) => reached.extend(tiles),
				Some(Depot::Section) => pending.push((id, tiles)),
				_ => {}
			}
		}
		loop {
			let (chained, rest): (Vec<_>, Vec<_>) = pending.into_iter().partition(|(_, tiles)| {
				tiles.iter().any(|tile| {
					Side::ALL
						.iter()
						.any(|side| reached.contains(&tile.neighbor(*side)))
				})
			});
			pending = rest;
			if chained.is_empty() {
				return pending.into_iter().map(|(id, _)| id).collect();
			}
			reached.extend(chained.into_iter().flat_map(|(_, tiles)| tiles));
		}
	}

	fn validate(&self, id: SheetId, catalog: &Catalog) -> Result<()> {
		let solid = self.validate_facilities(id, catalog)?;
		self.validate_direct_contacts(catalog)?;
		self.validate_conduits(id, catalog, &solid)?;
		self.validate_undergrounds(catalog)?;
		self.validate_arrays(id, catalog)?;
		self.comments
			.values()
			.find(|comment| !self.contains(comment.at))
			.map_or(Ok(()), |comment| {
				Err(Error::OutOfSheet {
					sheet: id,
					tile: comment.at,
				})
			})
	}

	/// The forges' array areas must lie inside the AIC area, cover no facility, and meet other
	/// areas only by sharing every tile: a partial overlap is as wrong in game as a facility on
	/// the area. Areas report in tile order, each bounds before blockers.
	fn validate_arrays(&self, id: SheetId, catalog: &Catalog) -> Result<()> {
		let areas = crate::formation::areas(self, catalog);
		for area in &areas {
			if !self.aic().contains_rect(area.rect) {
				return Err(Error::ArrayOutOfBounds {
					sheet: id,
					facility: area.slots[0].0,
					slot: area.slots[0].1,
				});
			}
			// A slot's own footprint never covers its area, so the blocker is never a projector
			// on it; any overlapping facility is a stranger to blame.
			for (&facility_id, facility) in &self.facilities {
				let Some(def) = catalog.building(&facility.building) else {
					continue;
				};
				let footprint = Placement {
					def,
					at: facility.at,
					rotation: facility.rotation,
				}
				.footprint();
				if footprint.overlaps(area.rect) {
					return Err(Error::ArrayBlocked {
						facility: area.slots[0].0,
						slot: area.slots[0].1,
						blocker: facility_id,
					});
				}
			}
		}
		for (index, first) in areas.iter().enumerate() {
			for second in areas.iter().skip(index + 1) {
				// Areas are grouped by exact rect, so any meeting is a partial one.
				if first.rect.overlaps(second.rect) {
					return Err(Error::ArrayOverlap {
						first: first.slots[0].0,
						second: second.slots[0].0,
					});
				}
			}
		}
		Ok(())
	}

	/// Returns which facility covers each tile.
	fn validate_facilities(&self, id: SheetId, catalog: &Catalog) -> Result<HashMap<Tile, FacilityId>> {
		let mut solid = HashMap::new();
		for (&facility_id, facility) in &self.facilities {
			let def = catalog
				.building(&facility.building)
				.ok_or_else(|| Error::UnknownBuilding(facility.building.clone()))?;
			validate_recipe(catalog, facility_id, facility)?;
			validate_settings(catalog, facility_id, facility, def)?;
			let placement = Placement {
				def,
				at: facility.at,
				rotation: facility.rotation,
			};
			for tile in placement.footprint().tiles() {
				if !self.contains(tile) {
					return Err(Error::OutOfSheet { sheet: id, tile });
				}
				if let Some(first) = solid.insert(tile, facility_id) {
					return Err(Error::Overlap {
						first,
						second: facility_id,
						tile,
					});
				}
			}
		}
		self.validate_depots(catalog)?;
		Ok(solid)
	}

	/// Two production ports may not meet across a shared edge with no conduit between them unless each
	/// facility keeps another usable port of that flow and layer: the game needs at least one belt or
	/// pipe carrier tile, unless a logistics unit owns that tile (a bridge, splitter, converger or
	/// control port) or an underground end passes the lane on.
	fn validate_direct_contacts(&self, catalog: &Catalog) -> Result<()> {
		match crate::analysis::invalid_direct_contacts(self, catalog).first() {
			Some(&(first, second)) => Err(Error::PortsTouch { first, second }),
			None => Ok(()),
		}
	}

	/// A Depot Loader or Unloader only attaches to a bus: one of its edge tiles must touch the bus
	/// footprint, and none of its ports may open into the bus.
	fn validate_depots(&self, catalog: &Catalog) -> Result<()> {
		let mut ports: HashSet<Tile> = HashSet::new();
		let mut sections: Vec<(FacilityId, HashSet<Tile>)> = Vec::new();
		for (&id, facility) in &self.facilities {
			let def = catalog
				.building(&facility.building)
				.ok_or_else(|| Error::UnknownBuilding(facility.building.clone()))?;
			let placement = Placement {
				def,
				at: facility.at,
				rotation: facility.rotation,
			};
			match def.depot {
				Some(Depot::Port) => ports.extend(placement.footprint().tiles()),
				Some(Depot::Section) => sections.push((id, placement.footprint().tiles().collect())),
				_ => {}
			}
		}
		let bus: HashSet<Tile> = ports
			.iter()
			.copied()
			.chain(sections.iter().flat_map(|(_, tiles)| tiles.iter().copied()))
			.collect();
		for (&id, facility) in &self.facilities {
			let def = catalog
				.building(&facility.building)
				.ok_or_else(|| Error::UnknownBuilding(facility.building.clone()))?;
			if !matches!(def.depot, Some(Depot::Loader | Depot::Unloader)) {
				continue;
			}
			let placement = Placement {
				def,
				at: facility.at,
				rotation: facility.rotation,
			};
			let touches = placement
				.footprint()
				.tiles()
				.any(|tile| Side::ALL.iter().any(|side| bus.contains(&tile.neighbor(*side))));
			if !touches {
				return Err(Error::DepotNeedsBus { facility: id });
			}
			if placement.ports().any(|port| bus.contains(&port.outside())) {
				return Err(Error::DepotFacesBus { facility: id });
			}
		}
		Ok(())
	}

	fn validate_conduits(
		&self,
		id: SheetId,
		catalog: &Catalog,
		solid: &HashMap<Tile, FacilityId>,
	) -> Result<()> {
		// Keyed by layer so a pipe may share a tile with a belt; a same-layer crossing only happens
		// inside a bridge facility.
		let mut taken: HashMap<(Layer, Tile), ConduitId> = HashMap::new();
		// A bridge has one channel per axis, so one run may pass through each.
		let mut channels: HashMap<(Tile, bool), ConduitId> = HashMap::new();
		let mut used_ports: HashMap<PortRef, ConduitId> = HashMap::new();
		for (&conduit_id, conduit) in &self.conduits {
			let from = conduit
				.from
				.map(|port| self.resolve_port(catalog, port))
				.transpose()?;
			let to = conduit
				.to
				.map(|port| self.resolve_port(catalog, port))
				.transpose()?;
			let ends = [(conduit.from, from, Flow::Output), (conduit.to, to, Flow::Input)];
			for (port_ref, port, expected) in ends.into_iter().filter_map(|(r, p, f)| Some((r?, p?, f))) {
				if port.flow != expected {
					return Err(Error::WrongFlow {
						conduit: conduit_id,
						port: port_ref,
						expected,
					});
				}
				if port.layer != conduit.layer {
					return Err(Error::WrongLayer {
						conduit: conduit_id,
						port: port_ref,
						layer: conduit.layer,
					});
				}
				if let Some(existing) = used_ports.insert(port_ref, conduit_id) {
					return Err(Error::PortBusy {
						port: port_ref,
						existing,
						conduit: conduit_id,
					});
				}
			}
			let anchors = [
				(from.as_ref().map(PortPlacement::outside), conduit.path.first()),
				(to.as_ref().map(PortPlacement::outside), conduit.path.last()),
			];
			for (expected, found) in anchors.into_iter().filter_map(|(e, f)| Some((e?, f))) {
				if expected != found {
					return Err(Error::EndpointMismatch {
						conduit: conduit_id,
						expected,
						found,
					});
				}
			}
			let passes = passes(
				&conduit.path,
				from.as_ref().map(|port| port.side),
				to.as_ref().map(|port| port.side.opposite()),
			);
			for pass in passes {
				if !self.contains(pass.tile) {
					return Err(Error::OutOfSheet {
						sheet: id,
						tile: pass.tile,
					});
				}
				match solid.get(&pass.tile) {
					None => {
						if let Some(first) = taken.insert((conduit.layer, pass.tile), conduit_id) {
							return Err(Error::TileOccupied {
								first,
								second: conduit_id,
								layer: conduit.layer,
								tile: pass.tile,
							});
						}
					}
					Some(&facility) => {
						let def = self.building(catalog, facility)?;
						match overlap(def, conduit.layer) {
							Overlap::Free => {}
							Overlap::Blocked => {
								return Err(Error::BlockedByFacility {
									conduit: conduit_id,
									facility,
									tile: pass.tile,
								});
							}
							Overlap::Bridge if pass.is_straight() => {
								let axis = (pass.tile, pass.heading_in.is_horizontal());
								if let Some(first) = channels.insert(axis, conduit_id) {
									return Err(Error::BridgeAxisTaken {
										first,
										second: conduit_id,
										tile: pass.tile,
									});
								}
							}
							Overlap::Bridge => {
								return Err(Error::BridgeBend {
									conduit: conduit_id,
									tile: pass.tile,
								});
							}
						}
					}
				}
			}
		}
		Ok(())
	}

	/// Each port joins at most one lane; a lane is checked by validate_underground. Tiles between
	/// the two ports are not looked at, so other facilities and conduits may use them.
	fn validate_undergrounds(&self, catalog: &Catalog) -> Result<()> {
		let mut paired = HashSet::new();
		self.undergrounds.iter().try_for_each(|lane| {
			[lane.inlet, lane.outlet].into_iter().try_for_each(|port| {
				if paired.insert(port) {
					Ok(())
				} else {
					Err(Error::PortPaired { port })
				}
			})?;
			self.validate_underground(catalog, lane)
		})
	}

	/// The units of a link must be an inlet and an outlet of one tier. Their rotations are free.
	pub(crate) fn validate_units(
		&self,
		catalog: &Catalog,
		inlet: FacilityId,
		outlet: FacilityId,
	) -> Result<()> {
		let inlet_unit = self.building(catalog, inlet)?;
		let outlet_unit = self.building(catalog, outlet)?;
		if inlet_unit.logistics != Some(Logistics::UndergroundInlet) {
			return Err(Error::NotUndergroundRole {
				facility: inlet,
				expected: Logistics::UndergroundInlet,
			});
		}
		if outlet_unit.logistics != Some(Logistics::UndergroundOutlet) {
			return Err(Error::NotUndergroundRole {
				facility: outlet,
				expected: Logistics::UndergroundOutlet,
			});
		}
		if underground_tier(&inlet_unit.id) == underground_tier(&outlet_unit.id) {
			Ok(())
		} else {
			Err(Error::UndergroundTier { inlet, outlet })
		}
	}

	/// A lane's units must pass validate_units, and its ports must be no more than
	/// UNDERGROUND_MAX_LENGTH tiles apart in a straight line.
	fn validate_underground(&self, catalog: &Catalog, lane: &Underground) -> Result<()> {
		let (inlet, outlet) = (lane.inlet, lane.outlet);
		self.validate_units(catalog, inlet.facility, outlet.facility)?;
		let inlet_port = self.resolve_port(catalog, inlet)?;
		let outlet_port = self.resolve_port(catalog, outlet)?;
		if !within_underground_reach(inlet_port.outside(), outlet_port.outside()) {
			return Err(Error::UndergroundTooLong {
				inlet,
				outlet,
				max: UNDERGROUND_MAX_LENGTH,
			});
		}
		Ok(())
	}

	fn building<'a>(&self, catalog: &'a Catalog, facility: FacilityId) -> Result<&'a BuildingDef> {
		let placed = self
			.facilities
			.get(&facility)
			.ok_or(Error::UnknownFacility(facility))?;
		catalog
			.building(&placed.building)
			.ok_or_else(|| Error::UnknownBuilding(placed.building.clone()))
	}

	pub(crate) fn resolve_port(&self, catalog: &Catalog, port: PortRef) -> Result<PortPlacement> {
		let facility = self
			.facilities
			.get(&port.facility)
			.ok_or(Error::UnknownFacility(port.facility))?;
		let def = catalog
			.building(&facility.building)
			.ok_or_else(|| Error::UnknownBuilding(facility.building.clone()))?;
		Placement {
			def,
			at: facility.at,
			rotation: facility.rotation,
		}
		.port(port.port)
		.ok_or(Error::UnknownPort {
			facility: port.facility,
			port: port.port,
		})
	}
}

/// A control port or a source sets an item and a limit; a gas reactor sets the environment it
/// activates. Each must fit the building.
fn validate_settings(
	catalog: &Catalog,
	id: FacilityId,
	facility: &Facility,
	def: &BuildingDef,
) -> Result<()> {
	let Settings {
		item,
		limit,
		environment,
		storage_mode,
		port_items,
		formation,
	} = &facility.settings;
	if facility.settings.is_default() {
		return Ok(());
	}
	if !formation.is_empty() {
		let Some(slots) = def.formation_slots.as_deref() else {
			return Err(Error::NotAFormationForge(id));
		};
		if formation.len() > slots.len() {
			return Err(Error::UnknownFormationSlot {
				facility: id,
				slot: formation.len() - 1,
			});
		}
		if let Some(kind) = formation.iter().find(|&kind| *kind == FormationKind::Equilibrium) {
			return Err(Error::EquilibriumNotSettable {
				facility: id,
				kind: *kind,
			});
		}
	}
	if *storage_mode == StorageMode::Local && def.storage != Some(Storage::Protocol) {
		return Err(Error::InvalidStorageMode {
			facility: id,
			mode: *storage_mode,
		});
	}
	for (&port, item) in port_items {
		validate_port_item(catalog, id, def, port, item)?;
	}
	if let Some(gas) = environment {
		match catalog.item(gas) {
			Some(item) if item.kind == ItemKind::Gas => {}
			Some(_) => return Err(Error::NotAGas(gas.clone())),
			None => return Err(Error::UnknownItem(gas.clone())),
		}
		if !def
			.environment
			.as_ref()
			.is_some_and(|environment| environment.gases.contains(gas))
		{
			return Err(Error::EnvironmentNotForFacility {
				facility: id,
				gas: gas.clone(),
			});
		}
	}
	let layers = def.item_layers(catalog);
	if item.is_none() && limit.is_none() {
		return Ok(());
	}
	let Some(&first) = layers.first() else {
		return Err(Error::NotConfigurable(id));
	};
	if limit.is_some() && def.control_layer().is_none() {
		return Err(Error::NotConfigurable(id));
	}
	let mut layer = first;
	if let Some(item) = item {
		let kind = catalog
			.item(item)
			.ok_or_else(|| Error::UnknownItem(item.clone()))?
			.kind;
		let Some(&carrying) = layers.iter().find(|layer| layer.carries(kind)) else {
			return Err(Error::ItemNotForLayer {
				facility: id,
				item: item.clone(),
				layer,
			});
		};
		layer = carrying;
		if def
			.extraction
			.as_ref()
			.is_some_and(|found| !found.items.contains(item))
		{
			return Err(Error::ItemNotExtractable {
				facility: id,
				item: item.clone(),
			});
		}
	}
	match limit {
		Some(limit) if !layer.limits().any(|legal| legal == *limit) => Err(Error::IllegalLimit {
			facility: id,
			limit: *limit,
			step: LIMIT_STEP,
			max: layer.max_limit(),
		}),
		_ => Ok(()),
	}
}

/// A per-port item belongs to a Depot Store or Unloader, on an output belt port, and is a solid.
fn validate_port_item(
	catalog: &Catalog,
	facility: FacilityId,
	def: &BuildingDef,
	port: usize,
	item: &crate::catalog::ItemId,
) -> Result<()> {
	let rejected = |reason| Error::InvalidPortItem {
		facility,
		port,
		item: item.clone(),
		reason,
	};
	if !matches!(def.depot, Some(Depot::Store | Depot::Unloader)) {
		return Err(rejected("only a Depot Store or Depot Unloader takes port items"));
	}
	let found = def
		.ports
		.get(port)
		.ok_or_else(|| rejected("the facility has no such port"))?;
	if found.flow != Flow::Output {
		return Err(rejected("the port is not an output"));
	}
	if found.layer != Layer::Belt {
		return Err(rejected("the port is not on the belt layer"));
	}
	let kind = catalog
		.item(item)
		.ok_or_else(|| Error::UnknownItem(item.clone()))?
		.kind;
	if kind != ItemKind::Solid {
		return Err(rejected("the item is not a solid"));
	}
	Ok(())
}

/// Every recipe must exist in the catalog and run in the facility or its cache source. A facility
/// hosts no more recipes than its slots allow, and none twice.
fn validate_recipe(catalog: &Catalog, id: FacilityId, facility: &Facility) -> Result<()> {
	let stored = catalog
		.building(&facility.building)
		.ok_or_else(|| Error::UnknownBuilding(facility.building.clone()))?;
	let recipes: Vec<&RecipeId> = facility.recipes().collect();
	if recipes.len() > usize::from(stored.max_recipes()) {
		return Err(Error::TooManyRecipes {
			facility: id,
			max: stored.max_recipes(),
		});
	}
	let mut seen = std::collections::BTreeSet::new();
	for recipe in recipes {
		let def = catalog
			.recipe(recipe)
			.ok_or_else(|| Error::UnknownRecipe(recipe.clone()))?;
		if !catalog.hosts(stored, def) {
			return Err(Error::RecipeNotForBuilding {
				facility: id,
				recipe: recipe.clone(),
				building: facility.building.clone(),
			});
		}
		if !seen.insert(recipe) {
			return Err(Error::DuplicateRecipe {
				facility: id,
				recipe: recipe.clone(),
			});
		}
	}
	Ok(())
}
