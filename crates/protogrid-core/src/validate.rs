// SPDX-License-Identifier: MPL-2.0
//! Whole-blueprint validation. Ops mutate a copy and run this once, so every rule lives here and
//! a batch only has to be valid at its end.

use std::collections::{HashMap, HashSet};

use crate::catalog::{BuildingDef, Catalog, Flow, ItemKind, LIMIT_STEP, Layer, Logistics, RecipeId};

use crate::error::{Error, Result};
use crate::geometry::{Placement, PortPlacement, Tile};
use crate::model::{
	Blueprint, ConduitId, Facility, FacilityId, PortRef, Settings, Sheet, SheetId, Underground,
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

impl Sheet {
	fn validate(&self, id: SheetId, catalog: &Catalog) -> Result<()> {
		let solid = self.validate_facilities(id, catalog)?;
		self.validate_conduits(id, catalog, &solid)?;
		self.validate_undergrounds(catalog)?;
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
		Ok(solid)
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
		match (
			underground_tier(&inlet_unit.id),
			underground_tier(&outlet_unit.id),
		) {
			(Some(inlet_tier), Some(outlet_tier)) if inlet_tier == outlet_tier => Ok(()),
			_ => Err(Error::UndergroundTier { inlet, outlet }),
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
	} = &facility.settings;
	if facility.settings.is_default() {
		return Ok(());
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
