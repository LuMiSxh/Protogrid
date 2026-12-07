// SPDX-License-Identifier: MPL-2.0
//! The blueprint model: sheets, facilities, conduits and comments.

use std::collections::BTreeMap;

use crate::catalog::{Aliases, BuildingId, Catalog, FormationKind, ItemId, Layer, RecipeId};
use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::geometry::{Placement, Rect, Rotation, Tile};
use crate::path::TilePath;
use crate::sim::Scenario;

macro_rules! id_type {
	($($name:ident),*) => {$(
		#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
		#[serde(transparent)]
		pub struct $name(pub u32);
	)*};
}

// Ids are never reused within a blueprint, so a redo or a paste replays to the same ids.
id_type!(SheetId, FacilityId, ConduitId, CommentId);

/// One end of a conduit: a port of a facility, by index into the building's catalog ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PortRef {
	pub facility: FacilityId,
	pub port: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facility {
	pub building: BuildingId,
	/// Top-left tile of the rotated footprint.
	pub at: Tile,
	pub rotation: Rotation,
	/// The recipe the facility runs; validation requires it to run in `building`'s facility.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub recipe: Option<RecipeId>,
	/// Further recipes a cache-slot facility hosts beside `recipe`.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub extra_recipes: Vec<RecipeId>,
	/// What a control port or a source is set to; validation requires the default for every other building.
	#[serde(default, skip_serializing_if = "Settings::is_default")]
	pub settings: Settings,
}

impl Facility {
	/// The recipes the facility runs, the primary one first.
	pub fn recipes(&self) -> impl Iterator<Item = &RecipeId> {
		self.recipe.iter().chain(&self.extra_recipes)
	}
}

/// How a Protocol Stash handles its contents: Remote flushes them to the depot, Local holds them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageMode {
	#[default]
	Remote,
	Local,
}

impl StorageMode {
	pub fn is_remote(&self) -> bool {
		matches!(self, Self::Remote)
	}
}

/// What a configurable building is set to. For a control port the default lets everything through at the
/// lane's own capacity; for a source (Depot Unloader, mining rig, pump) the item is what it delivers;
/// for a gas reactor the environment is the gas it activates from its own pipes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
	/// The only item a control port lets through, or the item a source delivers; it must travel on the
	/// building's layer, and a mining rig or pump takes only what its data lists.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub item: Option<ItemId>,
	/// The most the control port lets through per minute, one of [`crate::catalog::Layer::limits`].
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub limit: Option<u8>,
	/// The gas a gas reactor activates around itself; it needs the gas at the environment minimum.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub environment: Option<ItemId>,
	/// How a Protocol Stash handles its contents; every other building keeps the default.
	#[serde(default, skip_serializing_if = "StorageMode::is_remote")]
	pub storage_mode: StorageMode,
	/// The item each output port delivers, for a Depot Store or Unloader; other buildings leave it empty.
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub port_items: BTreeMap<usize, ItemId>,
	/// The array kind each formation slot projects, in slot order; a slot missing from the list
	/// keeps the default `Luminous` kind. Only a forge of luminance carries any.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub formation: Vec<FormationKind>,
}

impl Settings {
	pub fn is_default(&self) -> bool {
		*self == Self::default()
	}
}

/// A belt or pipe run in flow order. An end is an output port (`from`) or an input port (`to`), or
/// `None` when the run starts or ends on bare ground or onto another conduit. `path` starts on the
/// tile outside `from` and ends on the tile outside `to` when those are ports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conduit {
	pub layer: Layer,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub from: Option<PortRef>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub to: Option<PortRef>,
	pub path: TilePath,
}

/// One end of a conduit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConduitEnd {
	/// Where the flow starts: the first path tile.
	From,
	/// Where the flow ends: the last path tile.
	To,
}

impl Conduit {
	/// The ports at the ends of the run.
	pub fn ports(&self) -> impl Iterator<Item = PortRef> {
		self.from.into_iter().chain(self.to)
	}

	/// Frees every end whose port satisfies `detached`; the tiles stay where they are.
	pub(crate) fn detach(&mut self, detached: impl Fn(PortRef) -> bool) {
		for end in [&mut self.from, &mut self.to] {
			if end.is_some_and(&detached) {
				*end = None;
			}
		}
	}

	pub fn port(&self, end: ConduitEnd) -> Option<PortRef> {
		match end {
			ConduitEnd::From => self.from,
			ConduitEnd::To => self.to,
		}
	}
}

/// One lane of an underground link: fluid entering the inlet port arrives at the outlet port with
/// no physical route between them. A link joins two facilities and holds one lane per pipe port of
/// its inlet, each paired with the outlet's pipe port of the same order. Both ports belong to
/// facilities of one sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Underground {
	pub inlet: PortRef,
	pub outlet: PortRef,
}

impl Underground {
	pub(crate) fn touches(&self, facility: FacilityId) -> bool {
		self.inlet.facility == facility || self.outlet.facility == facility
	}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
	pub at: Tile,
	pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
	pub name: String,
	pub w: u16,
	pub h: u16,
	/// The AIC area is inset by this many tiles on every side; content may still lie in the margin.
	#[serde(default, skip_serializing_if = "is_zero")]
	pub margin: u16,
	/// Whether the sheet may read and write its own depot pool.
	#[serde(default = "default_true", skip_serializing_if = "is_true")]
	pub depot: bool,
	pub facilities: BTreeMap<FacilityId, Facility>,
	pub conduits: BTreeMap<ConduitId, Conduit>,
	/// Underground lanes in pairing order; a link is all the lanes between two facilities, and a port belongs to at most one lane.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub undergrounds: Vec<Underground>,
	pub comments: BTreeMap<CommentId, Comment>,
}

fn is_zero(value: &u16) -> bool {
	*value == 0
}

fn default_true() -> bool {
	true
}

fn is_true(value: &bool) -> bool {
	*value
}

impl Sheet {
	pub(crate) fn new(name: String, w: u16, h: u16) -> Self {
		Self {
			name,
			w,
			h,
			margin: 0,
			depot: true,
			facilities: BTreeMap::new(),
			conduits: BTreeMap::new(),
			undergrounds: Vec::new(),
			comments: BTreeMap::new(),
		}
	}

	pub fn contains(&self, tile: Tile) -> bool {
		(0..i32::from(self.w)).contains(&tile.x) && (0..i32::from(self.h)).contains(&tile.y)
	}

	/// The AIC area: the buildable rectangle inset by [`Sheet::margin`] on every side.
	pub fn aic(&self) -> Rect {
		let margin = i32::from(self.margin);
		Rect {
			min: Tile::new(margin, margin),
			w: i32::from(self.w) - 2 * margin,
			h: i32::from(self.h) - 2 * margin,
		}
	}

	/// The AIC area's width and height.
	pub fn aic_size(&self) -> (u16, u16) {
		let aic = self.aic();
		(
			u16::try_from(aic.w.max(0)).unwrap_or(0),
			u16::try_from(aic.h.max(0)).unwrap_or(0),
		)
	}
}

/// All sheets of a design. Only [`crate::Session`] changes one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Blueprint {
	pub(crate) sheets: BTreeMap<SheetId, Sheet>,
	/// What the source facilities deliver for the simulation. Saved and shared with the blueprint; it
	/// lives here so every op, undo and redo covers it with the facilities.
	#[serde(default, skip_serializing_if = "Scenario::is_empty")]
	pub(crate) scenario: Scenario,
	next_id: u32,
}

impl Blueprint {
	pub fn sheets(&self) -> &BTreeMap<SheetId, Sheet> {
		&self.sheets
	}

	pub fn scenario(&self) -> &Scenario {
		&self.scenario
	}

	pub fn sheet(&self, id: SheetId) -> Option<&Sheet> {
		self.sheets.get(&id)
	}

	/// Renames every building, item and recipe id of a save made before the catalog used display-name
	/// ids, and of a later one whose id a game update renamed, to the id that replaced it.
	pub(crate) fn migrate(&mut self, aliases: &Aliases) {
		for facility in self
			.sheets
			.values_mut()
			.flat_map(|sheet| sheet.facilities.values_mut())
		{
			aliases.rename_building(&mut facility.building);
			facility
				.recipe
				.iter_mut()
				.chain(&mut facility.extra_recipes)
				.for_each(|recipe| aliases.rename_recipe(recipe));
			let settings = &mut facility.settings;
			settings
				.item
				.iter_mut()
				.chain(&mut settings.environment)
				.chain(settings.port_items.values_mut())
				.for_each(|item| aliases.rename_item(item));
		}
		self.scenario.migrate(aliases);
	}

	/// The facility and the sheet holding it.
	pub fn facility(&self, id: FacilityId) -> Option<(SheetId, &Facility)> {
		self.sheets
			.iter()
			.find_map(|(&sheet, s)| s.facilities.get(&id).map(|f| (sheet, f)))
	}

	/// A read-only view of one sheet, optionally limited to `area`: facilities whose footprint
	/// overlaps it, conduits that cross it or end in a kept facility, comments inside it, and the
	/// underground lanes with a kept end. Ids stay the same, so the view is for reading, not saving.
	pub fn cropped(
		&self,
		catalog: &Catalog,
		sheet_id: SheetId,
		area: Option<Rect>,
	) -> Result<Blueprint, Error> {
		let mut cropped = self.clone();
		cropped.sheets.retain(|&id, _| id == sheet_id);
		let sheet = cropped
			.sheets
			.get_mut(&sheet_id)
			.ok_or(Error::UnknownSheet(sheet_id))?;
		if let Some(area) = area {
			let bounds = Rect {
				min: Tile::new(0, 0),
				w: i32::from(sheet.w),
				h: i32::from(sheet.h),
			};
			let area = area.intersection(bounds).ok_or(Error::OutOfSheet {
				sheet: sheet_id,
				tile: area.min,
			})?;
			sheet.facilities.retain(|_, facility| {
				catalog.building(&facility.building).is_some_and(|def| {
					Placement {
						def,
						at: facility.at,
						rotation: facility.rotation,
					}
					.footprint()
					.overlaps(area)
				})
			});
			let kept: std::collections::BTreeSet<FacilityId> = sheet.facilities.keys().copied().collect();
			sheet.conduits.retain(|_, conduit| {
				conduit.ports().any(|port| kept.contains(&port.facility))
					|| conduit.path.tiles().iter().any(|tile| area.contains(*tile))
			});
			sheet.comments.retain(|_, comment| area.contains(comment.at));
			sheet
				.undergrounds
				.retain(|lane| kept.contains(&lane.inlet.facility) || kept.contains(&lane.outlet.facility));
		}
		let kept: std::collections::BTreeSet<FacilityId> =
			cropped.sheets[&sheet_id].facilities.keys().copied().collect();
		cropped
			.scenario
			.sources
			.retain(|facility, _| kept.contains(facility));
		cropped
			.scenario
			.primes
			.retain(|facility, _| kept.contains(facility));
		Ok(cropped)
	}

	pub(crate) fn alloc(&mut self) -> u32 {
		self.next_id += 1;
		self.next_id
	}

	pub(crate) fn sheet_mut(&mut self, id: SheetId) -> Result<&mut Sheet, Error> {
		self.sheets.get_mut(&id).ok_or(Error::UnknownSheet(id))
	}

	pub(crate) fn sheet_of(&self, facility: FacilityId) -> Result<SheetId, Error> {
		self.facility(facility)
			.map(|(sheet, _)| sheet)
			.ok_or(Error::UnknownFacility(facility))
	}
}
