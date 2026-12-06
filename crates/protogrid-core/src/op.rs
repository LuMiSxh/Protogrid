// SPDX-License-Identifier: MPL-2.0
//! Every mutation of a blueprint. Ops are plain data so the MCP server can take them as tool
//! input; [`Op::apply`] only edits a copy, and the session validates it before committing.

use std::collections::BTreeSet;

use crate::catalog::{BuildingId, Catalog, FormationKind, ItemId, Layer, RecipeId};
use serde::{Deserialize, Serialize};

use crate::clip::{Clip, id_set};
use crate::error::{Error, Result};
use crate::geometry::{Rect, Rotation, Tile};
use crate::model::{
	Blueprint, Comment, CommentId, Conduit, ConduitEnd, ConduitId, Facility, FacilityId, PortRef, Settings,
	Sheet, SheetId, StorageMode,
};
use crate::path::TilePath;
use crate::support::underground_lanes;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
	/// Adds an empty sheet whose AIC area is inset by `margin` tiles (none when omitted).
	AddSheet {
		name: String,
		w: u16,
		h: u16,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		margin: Option<u16>,
	},
	/// Adds a sheet named `name` with a copy of everything on `sheet` under fresh ids: facilities, runs,
	/// underground lanes, comments, rates and primes, and the sheet's size, margin and depot setting.
	DuplicateSheet {
		sheet: SheetId,
		name: String,
	},
	/// Resizes a sheet and sets its AIC margin. Content moves with the AIC area by the change in
	/// margin, so a layout anchored inside it stays put when build-outside is toggled.
	ResizeSheet {
		sheet: SheetId,
		w: u16,
		h: u16,
		#[serde(default)]
		margin: u16,
	},
	RenameSheet {
		sheet: SheetId,
		name: String,
	},
	/// Whether the sheet may read and write its own depot pool.
	SetSheetDepot {
		sheet: SheetId,
		enabled: bool,
	},
	/// Deletes the sheet with its facilities, conduits and comments; the last sheet cannot go.
	RemoveSheet {
		sheet: SheetId,
	},
	Place {
		sheet: SheetId,
		building: BuildingId,
		at: Tile,
		#[serde(default)]
		rotation: Rotation,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		recipe: Option<RecipeId>,
	},
	/// Drops a bridge, splitter, converger or control port onto a conduit of its layer: the tiles under it
	/// are cut out and each half is joined to the unit's port beside it, when one lines up. The unit is
	/// turned to follow the flow when `rotation` leaves ports off it.
	Insert {
		conduit: ConduitId,
		building: BuildingId,
		at: Tile,
		#[serde(default)]
		rotation: Rotation,
	},
	/// Moves facilities. A conduit with both ends among them moves along; any other conduit keeps its
	/// tiles and the end at a moved facility becomes free.
	Move {
		facilities: Vec<FacilityId>,
		dx: i32,
		dy: i32,
	},
	/// Puts one facility at the anchor `at` and, when given, turns it to `rotation`, checking only the
	/// final footprint. Conduits behave as under [`Op::Move`] and [`Op::Rotate`].
	MoveTo {
		facility: FacilityId,
		at: Tile,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		rotation: Option<Rotation>,
	},
	/// Sets the rotation of one facility. Its conduits keep their tiles and the ends at its ports become free.
	Rotate {
		facility: FacilityId,
		rotation: Rotation,
	},
	/// Sets or clears (`None`) the recipe of one facility; the recipe must run in its facility. A
	/// variant without the pipe ports the recipe needs becomes the smallest variant that has them.
	/// Clears the facility's extra cache-slot recipes.
	SetRecipe {
		facility: FacilityId,
		recipe: Option<RecipeId>,
	},
	/// Sets a facility's primary recipe (the first) and its extra cache-slot recipes. An empty list
	/// clears every recipe.
	SetRecipes {
		facility: FacilityId,
		recipes: Vec<RecipeId>,
	},
	/// Turns a facility into another variant of the same facility, such as the refining unit with
	/// pipe ports for the one without. Conduits move to the port of the same place and kind.
	SetVariant {
		facility: FacilityId,
		building: BuildingId,
	},
	/// Replaces the settings of one control port; the default settings clear them. Validation checks the
	/// item against the port's layer and the limit against the layer's legal values.
	Configure {
		facility: FacilityId,
		#[serde(default)]
		settings: Settings,
	},
	/// Sets how a Protocol Stash handles its contents; only a building with [`crate::catalog::Storage::Protocol`]
	/// may be set to Local.
	SetStorageMode {
		facility: FacilityId,
		mode: StorageMode,
	},
	/// Sets or clears (`None`) the item one output port of a Depot Store or Unloader delivers. The port must
	/// exist, be an output on the belt layer, and carry a solid item.
	SetPortItem {
		facility: FacilityId,
		port: usize,
		#[serde(default)]
		item: Option<ItemId>,
	},
	/// Sets the array kind one slot of a forge of luminance projects; the slot must exist and only
	/// the Luminous or Turbid kind may be set, because an Equilibrium array only emerges where one
	/// of each stacks on the same tiles.
	SetFormationKind {
		facility: FacilityId,
		slot: u8,
		kind: FormationKind,
	},
	/// Sets how fast a source facility delivers its item in the simulation, in items per minute; `None` or 0
	/// removes it. The facility must be a source whose data gives no rate (validation applies
	/// [`crate::catalog::BuildingDef::can_source`]); the item is its `settings.item`, set with `Configure`.
	/// `rate` must be given, as `null` to clear. Deleting the facility drops its rate; paste copies it.
	SetSourceRate {
		facility: FacilityId,
		#[serde(deserialize_with = "Option::deserialize")]
		rate: Option<f64>,
	},
	/// Sets how fast `item` is supplied from outside the facilities, in items per minute; `Some(0)` turns
	/// it off and `None` removes the override. The item must be in the catalog and the rate finite and
	/// non-negative.
	SetSupply {
		item: ItemId,
		#[serde(default)]
		rate: Option<f64>,
	},
	/// Sets what a machine holds when a fresh run starts, such as the seed that primes a plant loop;
	/// `None` clears it. The count is clamped to one stack by validation.
	SetPrime {
		facility: FacilityId,
		#[serde(default)]
		prime: Option<crate::sim::Prime>,
	},
	/// Deletes facilities, the conduits attached to them, and any conduits named in `conduits`.
	Delete {
		#[serde(default)]
		facilities: Vec<FacilityId>,
		#[serde(default)]
		conduits: Vec<ConduitId>,
	},
	Connect {
		layer: Layer,
		from: PortRef,
		to: PortRef,
		path: TilePath,
	},
	/// Routes a connection between two ports and commits it with the bridges its path needs, in one
	/// op. The ports decide the layer, like [`Blueprint::connection`]. The route passes through
	/// `waypoints` in order without reusing a tile, and is refused when it has more than `max_length`
	/// tiles.
	AutoConnect {
		from: PortRef,
		to: PortRef,
		#[serde(default, skip_serializing_if = "Vec::is_empty")]
		waypoints: Vec<Tile>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		max_length: Option<u32>,
	},
	/// Lays a conduit tile by tile. An end without a port starts or ends the run on bare ground or onto
	/// another conduit; validation flags it as dangling when nothing continues there.
	Draw {
		sheet: SheetId,
		layer: Layer,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		from: Option<PortRef>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		to: Option<PortRef>,
		path: TilePath,
	},
	/// Continues a conduit past its open `end` over `tiles`, listed away from that end, and attaches
	/// `port` to the new end when given.
	Extend {
		conduit: ConduitId,
		end: ConduitEnd,
		tiles: Vec<Tile>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		port: Option<PortRef>,
	},
	/// Merges two conduits of a layer into one that keeps the id of `first`: its free `To` end must meet the
	/// free `From` end of `second`, on the next tile.
	Join {
		first: ConduitId,
		second: ConduitId,
	},
	/// Removes tiles from a conduit. What is left of it splits into conduits that end where the tiles
	/// were; the first keeps the id and the others are new.
	CutTiles {
		conduit: ConduitId,
		tiles: Vec<Tile>,
	},
	Disconnect {
		conduit: ConduitId,
	},
	/// Links an inlet facility to an outlet facility, one lane per pipe port in port order. Validation checks the units,
	/// their tier and the straight-line length of each lane.
	PairUnderground {
		inlet: FacilityId,
		outlet: FacilityId,
	},
	/// Removes the underground link holding `facility` at either end.
	Unpair {
		facility: FacilityId,
	},
	Paste {
		sheet: SheetId,
		dx: i32,
		dy: i32,
		clip: Clip,
	},
	/// Pastes a copy of what lies inside `area` of `from_sheet` onto `to_sheet`, shifted by `(dx, dy)`:
	/// facilities whose footprint is wholly inside, the runs between them and runs lying wholly inside,
	/// and comments inside. The sheets may be the same.
	CopyArea {
		from_sheet: SheetId,
		area: Rect,
		to_sheet: SheetId,
		dx: i32,
		dy: i32,
	},
	AddComment {
		sheet: SheetId,
		at: Tile,
		text: String,
	},
	RemoveComment {
		comment: CommentId,
	},
	UpdateComment {
		comment: CommentId,
		text: String,
	},
	MoveComment {
		comment: CommentId,
		at: Tile,
	},
	/// Applies the ops in order and undoes as one step. Only the final state has to be valid.
	Batch {
		ops: Vec<Op>,
	},
}

/// What an op created.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
	pub sheets: Vec<SheetId>,
	pub facilities: Vec<FacilityId>,
	pub conduits: Vec<ConduitId>,
	pub comments: Vec<CommentId>,
}

impl Outcome {
	pub(crate) fn absorb(&mut self, other: Self) {
		self.sheets.extend(other.sheets);
		self.facilities.extend(other.facilities);
		self.conduits.extend(other.conduits);
		self.comments.extend(other.comments);
	}
}

impl Op {
	/// Edits `bp` without checking the geometry rules; the caller validates the result and drops
	/// `bp` on any error, so a failure may leave it half-edited.
	pub(crate) fn apply(&self, catalog: &Catalog, bp: &mut Blueprint) -> Result<Outcome> {
		let mut outcome = Outcome::default();
		match self {
			Self::AddSheet { name, w, h, margin } => {
				let margin = margin.unwrap_or(0);
				let id = SheetId(bp.alloc());
				check_sheet_size(id, *w, *h, margin)?;
				let mut sheet = Sheet::new(name.clone(), *w, *h);
				sheet.margin = margin;
				bp.sheets.insert(id, sheet);
				outcome.sheets.push(id);
			}
			Self::DuplicateSheet { sheet, name } => outcome = bp.duplicate_sheet(catalog, *sheet, name)?,
			Self::CopyArea {
				from_sheet,
				area,
				to_sheet,
				dx,
				dy,
			} => outcome = bp.copy_area(catalog, *from_sheet, *area, *to_sheet, *dx, *dy)?,
			Self::ResizeSheet { sheet, w, h, margin } => resize_sheet(bp, *sheet, *w, *h, *margin)?,
			Self::RenameSheet { sheet, name } => {
				bp.sheet_mut(*sheet)?.name = name.clone();
			}
			Self::SetSheetDepot { sheet, enabled } => bp.sheet_mut(*sheet)?.depot = *enabled,
			Self::RemoveSheet { sheet } => remove_sheet(bp, *sheet)?,
			Self::Place {
				sheet,
				building,
				at,
				rotation,
				recipe,
			} => {
				let id = FacilityId(bp.alloc());
				let facility = Facility {
					building: variant_running(catalog, building, recipe.as_ref()),
					at: *at,
					rotation: *rotation,
					recipe: recipe.clone(),
					extra_recipes: Vec::new(),
					settings: Settings::default(),
				};
				bp.sheet_mut(*sheet)?.facilities.insert(id, facility);
				outcome.facilities.push(id);
			}
			Self::Insert {
				conduit,
				building,
				at,
				rotation,
			} => outcome = bp.insert_unit(catalog, *conduit, building, *at, *rotation)?,
			Self::Move { facilities, dx, dy } => move_facilities(bp, &id_set(facilities), *dx, *dy)?,
			Self::MoveTo {
				facility,
				at,
				rotation,
			} => move_to(bp, *facility, *at, *rotation)?,
			Self::Rotate { facility, rotation } => rotate(bp, *facility, *rotation)?,
			Self::SetRecipe { facility, recipe } => {
				let current = facility_building(bp, *facility)?;
				let target = variant_running(catalog, &current, recipe.as_ref());
				if target != current {
					switch_variant(catalog, bp, *facility, &target)?;
				}
				let found = bp
					.sheets
					.values_mut()
					.find_map(|sheet| sheet.facilities.get_mut(facility));
				let placed = found.ok_or(Error::UnknownFacility(*facility))?;
				placed.recipe = recipe.clone();
				placed.extra_recipes.clear();
			}
			Self::SetRecipes { facility, recipes } => {
				let current = facility_building(bp, *facility)?;
				let primary = recipes.first().cloned();
				let target = variant_running(catalog, &current, primary.as_ref());
				if target != current {
					switch_variant(catalog, bp, *facility, &target)?;
				}
				let found = bp
					.sheets
					.values_mut()
					.find_map(|sheet| sheet.facilities.get_mut(facility));
				let placed = found.ok_or(Error::UnknownFacility(*facility))?;
				placed.recipe = primary;
				placed.extra_recipes = recipes.iter().skip(1).cloned().collect();
			}
			Self::SetVariant { facility, building } => switch_variant(catalog, bp, *facility, building)?,
			Self::Configure { facility, settings } => {
				let found = bp
					.sheets
					.values_mut()
					.find_map(|sheet| sheet.facilities.get_mut(facility));
				let placed = found.ok_or(Error::UnknownFacility(*facility))?;
				placed.settings = settings.clone();
				// A Spawner's rate is bounded by its item's lane, so a new item clamps it in the same op.
				let cap = catalog
					.building(&placed.building)
					.filter(|def| def.sim_only)
					.zip(settings.item.as_ref())
					.and_then(|(def, item)| def.item_lane_cap(catalog, item));
				if let (Some(cap), Some(&rate)) = (cap, bp.scenario.sources.get(facility)) {
					bp.scenario.set(*facility, Some(rate.min(f64::from(cap))));
				}
			}
			Self::SetStorageMode { facility, mode } => {
				let found = bp
					.sheets
					.values_mut()
					.find_map(|sheet| sheet.facilities.get_mut(facility));
				let placed = found.ok_or(Error::UnknownFacility(*facility))?;
				placed.settings.storage_mode = *mode;
			}
			Self::SetPortItem { facility, port, item } => {
				let found = bp
					.sheets
					.values_mut()
					.find_map(|sheet| sheet.facilities.get_mut(facility));
				let placed = found.ok_or(Error::UnknownFacility(*facility))?;
				match item {
					Some(item) => placed.settings.port_items.insert(*port, item.clone()),
					None => placed.settings.port_items.remove(port),
				};
			}
			Self::SetFormationKind { facility, slot, kind } => {
				let found = bp
					.sheets
					.values_mut()
					.find_map(|sheet| sheet.facilities.get_mut(facility));
				let placed = found.ok_or(Error::UnknownFacility(*facility))?;
				// The slot is checked here, not only in validation, so a far-off index cannot grow
				// the kind list before validation sees it.
				let slots = catalog
					.building(&placed.building)
					.and_then(|def| def.formation_slots.as_deref())
					.ok_or(Error::NotAFormationForge(*facility))?;
				if usize::from(*slot) >= slots.len() {
					return Err(Error::UnknownFormationSlot {
						facility: *facility,
						slot: usize::from(*slot),
					});
				}
				let kinds = &mut placed.settings.formation;
				while kinds.len() <= usize::from(*slot) {
					kinds.push(FormationKind::Luminous);
				}
				kinds[usize::from(*slot)] = *kind;
			}
			Self::SetSupply { item, rate } => {
				if let Some(rate) = rate.filter(|rate| !rate.is_finite() || *rate < 0.0) {
					return Err(Error::InvalidSupply {
						item: item.clone(),
						rate,
					});
				}
				catalog
					.item(item)
					.ok_or_else(|| Error::UnknownItem(item.clone()))?;
				match rate {
					Some(rate) => bp.scenario.supplies.set(item.clone(), *rate),
					None => bp.scenario.supplies.remove(item),
				}
			}
			Self::SetSourceRate { facility, rate } => {
				bp.sheet_of(*facility)?;
				if rate.is_some_and(|rate| !rate.is_finite() || rate < 0.0) {
					return Err(Error::InvalidRate {
						facility: *facility,
						rate: rate.unwrap_or_default(),
					});
				}
				bp.scenario.set(*facility, *rate);
			}
			Self::SetPrime { facility, prime } => {
				bp.sheet_of(*facility)?;
				bp.scenario.set_prime(*facility, prime.clone());
			}
			Self::Delete { facilities, conduits } => delete(bp, &id_set(facilities), &id_set(conduits))?,
			Self::AutoConnect {
				from,
				to,
				waypoints,
				max_length,
			} => {
				let connection = bp.connection_via(catalog, *from, *to, waypoints, *max_length)?;
				for op in &connection.bridges {
					outcome.absorb(op.apply(catalog, bp)?);
				}
				let connect = Self::Connect {
					layer: connection.layer,
					from: connection.from,
					to: connection.to,
					path: connection.path,
				};
				outcome.absorb(connect.apply(catalog, bp)?);
			}
			Self::Connect {
				layer,
				from,
				to,
				path,
			} => {
				let sheet = bp.sheet_of(from.facility)?;
				let conduit = Conduit {
					layer: *layer,
					from: Some(*from),
					to: Some(*to),
					path: path.clone(),
				};
				outcome = bp.draw(sheet, conduit)?;
			}
			Self::Draw {
				sheet,
				layer,
				from,
				to,
				path,
			} => {
				let conduit = Conduit {
					layer: *layer,
					from: *from,
					to: *to,
					path: path.clone(),
				};
				outcome = bp.draw(*sheet, conduit)?;
			}
			Self::Extend {
				conduit,
				end,
				tiles,
				port,
			} => bp.extend(*conduit, *end, tiles, *port)?,
			Self::Join { first, second } => bp.join(*first, *second)?,
			Self::CutTiles { conduit, tiles } => outcome = bp.cut_tiles(*conduit, tiles)?,
			Self::Disconnect { conduit } => {
				let removed = bp
					.sheets
					.values_mut()
					.find_map(|sheet| sheet.conduits.remove(conduit));
				removed.ok_or(Error::UnknownConduit(*conduit))?;
			}
			Self::PairUnderground { inlet, outlet } => {
				let sheet = bp.sheet_of(*inlet)?;
				if bp.sheet_of(*outlet)? != sheet {
					return Err(Error::MixedSheets);
				}
				pair_underground(catalog, bp.sheet_mut(sheet)?, *inlet, *outlet)?;
			}
			Self::Unpair { facility } => {
				let sheet = bp
					.sheets
					.values_mut()
					.find(|sheet| sheet.undergrounds.iter().any(|lane| lane.touches(*facility)))
					.ok_or(Error::UnknownUnderground { facility: *facility })?;
				sheet.undergrounds.retain(|lane| !lane.touches(*facility));
			}
			Self::Paste { sheet, dx, dy, clip } => outcome = bp.paste(catalog, *sheet, *dx, *dy, clip)?,
			Self::AddComment { sheet, at, text } => {
				let id = CommentId(bp.alloc());
				bp.sheet_mut(*sheet)?.comments.insert(
					id,
					Comment {
						at: *at,
						text: text.clone(),
					},
				);
				outcome.comments.push(id);
			}
			Self::RemoveComment { comment } => {
				let removed = bp
					.sheets
					.values_mut()
					.find_map(|sheet| sheet.comments.remove(comment));
				removed.ok_or(Error::UnknownComment(*comment))?;
			}
			Self::UpdateComment { comment, text } => comment_mut(bp, *comment)?.text = text.clone(),
			Self::MoveComment { comment, at } => comment_mut(bp, *comment)?.at = *at,
			Self::Batch { ops } => {
				for (index, op) in ops.iter().enumerate() {
					outcome.absorb(op.apply(catalog, bp).map_err(|source| Error::InBatch {
						index,
						source: Box::new(source),
					})?);
				}
			}
		}
		Ok(outcome)
	}
}

/// Rejects an empty sheet or a margin that leaves no AIC area.
fn check_sheet_size(sheet: SheetId, w: u16, h: u16, margin: u16) -> Result<()> {
	if w == 0 || h == 0 || 2 * u32::from(margin) >= u32::from(w.min(h)) {
		return Err(Error::InvalidSheetSize { sheet, w, h, margin });
	}
	Ok(())
}

fn resize_sheet(bp: &mut Blueprint, id: SheetId, w: u16, h: u16, margin: u16) -> Result<()> {
	check_sheet_size(id, w, h, margin)?;
	let sheet = bp.sheet_mut(id)?;
	let shift = i32::from(margin) - i32::from(sheet.margin);
	if shift != 0 {
		for facility in sheet.facilities.values_mut() {
			facility.at = facility.at.shifted(shift, shift);
		}
		for conduit in sheet.conduits.values_mut() {
			conduit.path = conduit.path.shifted(shift, shift);
		}
		for comment in sheet.comments.values_mut() {
			comment.at = comment.at.shifted(shift, shift);
		}
	}
	sheet.w = w;
	sheet.h = h;
	sheet.margin = margin;
	Ok(())
}

fn remove_sheet(bp: &mut Blueprint, id: SheetId) -> Result<()> {
	if !bp.sheets.contains_key(&id) {
		return Err(Error::UnknownSheet(id));
	}
	if bp.sheets.len() == 1 {
		return Err(Error::LastSheet);
	}
	if let Some(sheet) = bp.sheets.remove(&id) {
		bp.scenario
			.drop_facilities(&sheet.facilities.keys().copied().collect());
	}
	Ok(())
}

fn facility_building(bp: &Blueprint, id: FacilityId) -> Result<BuildingId> {
	let (_, facility) = bp.facility(id).ok_or(Error::UnknownFacility(id))?;
	Ok(facility.building.clone())
}

/// The variant of `building` that runs `recipe`; `building` itself without a recipe or when the
/// recipe is unknown or another facility's, which validation reports.
fn variant_running(catalog: &Catalog, building: &BuildingId, recipe: Option<&RecipeId>) -> BuildingId {
	recipe
		.and_then(|id| catalog.recipe(id))
		.and_then(|recipe| catalog.variant_for(building, recipe))
		.map_or_else(|| building.clone(), |def| def.id.clone())
}

/// Makes `facility` a `to` building, which must be a variant of its facility, run its recipe and
/// have a port of the same side, offset, flow and layer for every port that has a conduit or an
/// underground lane.
fn switch_variant(
	catalog: &Catalog,
	bp: &mut Blueprint,
	facility: FacilityId,
	to: &BuildingId,
) -> Result<()> {
	let sheet = bp.sheet_of(facility)?;
	let current = facility_building(bp, facility)?;
	let target = catalog
		.variants(&current)
		.into_iter()
		.find(|def| def.id == *to)
		.ok_or_else(|| Error::NotAVariant {
			facility,
			building: to.clone(),
		})?;
	let placed = bp.sheet_mut(sheet)?;
	let recipes: Vec<RecipeId> = placed
		.facilities
		.get(&facility)
		.map(|f| f.recipes().cloned().collect())
		.unwrap_or_default();
	for recipe in recipes.iter().filter_map(|id| catalog.recipe(id)) {
		if !catalog.supports(target, recipe) {
			return Err(Error::VariantLacksPorts {
				facility,
				building: to.clone(),
				recipe: recipe.id.clone(),
			});
		}
	}
	let old = catalog
		.building(&current)
		.ok_or_else(|| Error::UnknownBuilding(current.clone()))?;
	let moved = |port: &mut PortRef| -> Result<()> {
		if port.facility != facility {
			return Ok(());
		}
		let def = old.ports.get(port.port).ok_or(Error::UnknownPort {
			facility,
			port: port.port,
		})?;
		port.port = target
			.ports
			.iter()
			.position(|other| other == def)
			.ok_or_else(|| Error::VariantLosesPort {
				facility,
				building: to.clone(),
				port: port.port,
			})?;
		Ok(())
	};
	for conduit in placed.conduits.values_mut() {
		conduit.from.iter_mut().try_for_each(&moved)?;
		conduit.to.iter_mut().try_for_each(&moved)?;
	}
	for lane in &mut placed.undergrounds {
		moved(&mut lane.inlet)?;
		moved(&mut lane.outlet)?;
	}
	if let Some(found) = placed.facilities.get_mut(&facility) {
		found.building = to.clone();
	}
	Ok(())
}

fn require_facilities(bp: &Blueprint, ids: &BTreeSet<FacilityId>) -> Result<()> {
	ids.iter().try_for_each(|&id| bp.sheet_of(id).map(drop))
}

fn move_facilities(bp: &mut Blueprint, moving: &BTreeSet<FacilityId>, dx: i32, dy: i32) -> Result<()> {
	require_facilities(bp, moving)?;
	for sheet in bp.sheets.values_mut() {
		for conduit in sheet.conduits.values_mut() {
			// A run follows when every wired end is on a moving facility; free ends do not hold it
			// back. A run tied to a facility left behind stays and loses its moving end.
			let carried = {
				let mut ports = conduit.ports();
				ports.next().is_some() && conduit.ports().all(|port| moving.contains(&port.facility))
			};
			if carried {
				conduit.path = conduit.path.shifted(dx, dy);
			} else {
				conduit.detach(|port| moving.contains(&port.facility));
			}
		}
		for (id, facility) in &mut sheet.facilities {
			if moving.contains(id) {
				facility.at = facility.at.shifted(dx, dy);
			}
		}
	}
	Ok(())
}

fn move_to(bp: &mut Blueprint, id: FacilityId, at: Tile, rotation: Option<Rotation>) -> Result<()> {
	let (_, facility) = bp.facility(id).ok_or(Error::UnknownFacility(id))?;
	let (dx, dy) = (at.x - facility.at.x, at.y - facility.at.y);
	let turn = rotation.filter(|&rotation| rotation != facility.rotation);
	if (dx, dy) != (0, 0) {
		move_facilities(bp, &BTreeSet::from([id]), dx, dy)?;
	}
	if let Some(rotation) = turn {
		rotate(bp, id, rotation)?;
	}
	Ok(())
}

fn rotate(bp: &mut Blueprint, id: FacilityId, rotation: Rotation) -> Result<()> {
	let sheet = bp.sheet_mut(bp.sheet_of(id)?)?;
	let facility = sheet.facilities.get_mut(&id).ok_or(Error::UnknownFacility(id))?;
	facility.rotation = rotation;
	for conduit in sheet.conduits.values_mut() {
		conduit.detach(|port| port.facility == id);
	}
	Ok(())
}

fn comment_mut(bp: &mut Blueprint, comment: CommentId) -> Result<&mut Comment> {
	bp.sheets
		.values_mut()
		.find_map(|sheet| sheet.comments.get_mut(&comment))
		.ok_or(Error::UnknownComment(comment))
}

/// Links the inlet facility to the outlet facility lane by lane, once neither is linked yet.
fn pair_underground(
	catalog: &Catalog,
	sheet: &mut Sheet,
	inlet: FacilityId,
	outlet: FacilityId,
) -> Result<()> {
	for facility in [inlet, outlet] {
		if sheet.undergrounds.iter().any(|lane| lane.touches(facility)) {
			return Err(Error::FacilityPaired { facility });
		}
	}
	sheet.validate_units(catalog, inlet, outlet)?;
	let facility = |id: FacilityId| sheet.facilities.get(&id).ok_or(Error::UnknownFacility(id));
	let lanes = underground_lanes(catalog, (inlet, facility(inlet)?), (outlet, facility(outlet)?))?;
	sheet.undergrounds.extend(lanes);
	Ok(())
}

fn delete(bp: &mut Blueprint, doomed: &BTreeSet<FacilityId>, conduits: &BTreeSet<ConduitId>) -> Result<()> {
	require_facilities(bp, doomed)?;
	for &conduit in conduits {
		bp.sheet_of_conduit(conduit)?;
	}
	bp.scenario.drop_facilities(doomed);
	for sheet in bp.sheets.values_mut() {
		sheet.facilities.retain(|id, _| !doomed.contains(id));
		sheet
			.conduits
			.retain(|id, c| !conduits.contains(id) && !c.ports().any(|port| doomed.contains(&port.facility)));
		sheet
			.undergrounds
			.retain(|pair| !doomed.contains(&pair.inlet.facility) && !doomed.contains(&pair.outlet.facility));
	}
	Ok(())
}
