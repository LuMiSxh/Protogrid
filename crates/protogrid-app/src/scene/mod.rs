// SPDX-License-Identifier: MPL-2.0
//! What the canvas draws and picks, derived from one sheet of a blueprint: placed facilities with
//! their ports, conduits as polylines, and a bucket index over the footprints.

use std::collections::{BTreeSet, HashMap};

use protogrid_core::analysis::{Warning, analyze};
use protogrid_core::catalog::Side;
use protogrid_core::catalog::{
	BuildingDef, Catalog, Depot, EnvironmentSpec, FormationKind, ItemId, Layer, Logistics, Rarity, RecipeId,
};
use protogrid_core::{
	Blueprint, CommentId, Conduit, ConduitId, DiagnosticTarget, Facility, FacilityId, Placement,
	PortPlacement, PortRef, Rect, Rotation, SheetId, Tile, Underground, power_report,
};

use crate::camera::{MAX_GRID, TILE, WorldRect, rect_world, tile_at, tile_rect};
use crate::pieces::{centre, polyline};

/// Tiles per index bucket edge.
const BUCKET: i32 = 8;
const BUCKETS: i32 = (MAX_GRID + BUCKET - 1) / BUCKET;

/// A facility with its footprint and ports resolved against the catalog.
pub struct Placed {
	pub id: FacilityId,
	pub rect: Rect,
	pub name: String,
	/// The catalog id of the building, which names its image.
	pub building: String,
	pub rotation: Rotation,
	/// The recipe the facility runs, when one is set.
	pub recipe: Option<RecipeId>,
	pub ports: Vec<PortPlacement>,
	/// Tiles of power coverage added on every side; `0` for buildings that cover nothing.
	pub reach: u8,
	/// The gaseous environment this facility projects, if any.
	pub environment: Option<EnvironmentSpec>,
	pub logistics: Option<Logistics>,
	/// The item shown on the facility's badge: what it makes, or what a control port lets through.
	pub badge: Option<String>,
	/// The tier of the badge item, which colours its ring.
	pub badge_rarity: Rarity,
	/// The item each output port of a Depot Store delivers, drawn on that port's tile.
	pub port_icons: Vec<PortIcon>,
	/// The layer of a conduit unit (bridge, splitter, converger or control port), which sits with the
	/// conduits of that layer; `None` for every other facility.
	pub unit_layer: Option<Layer>,
	/// Whether the building is protogrid's own, with no game image: it is drawn as a placeholder.
	pub sim_only: bool,
}

/// The item set on one output port of a facility, with the tile it is drawn on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortIcon {
	pub port: usize,
	pub tile: Tile,
	pub item: String,
	pub rarity: Rarity,
}

impl Placed {
	/// Whether this is an underground inlet or outlet, the units a link joins.
	pub fn is_underground(&self) -> bool {
		matches!(
			self.logistics,
			Some(Logistics::UndergroundInlet | Logistics::UndergroundOutlet)
		)
	}
}

/// World units of a comment's text box per character, per line and around the text. Estimates:
/// the box has to be known to pick and outline it.
const NOTE_CHAR_W: f32 = 7.0;
const NOTE_LINE_H: f32 = 15.0;
pub const NOTE_PAD: f32 = 4.0;

/// One array area a forge of luminance projects: its tiles, kind and tier, and whether a contributing
/// forge has no activation conduit.
pub struct Array {
	pub rect: WorldRect,
	pub kind: FormationKind,
	pub level: u8,
	pub stopped: bool,
}

impl Array {
	/// The short badge the canvas shows: the kind's letter and tier, and `(stopped)` while unfed.
	pub fn badge(&self) -> String {
		let stopped = if self.stopped { " (stopped)" } else { "" };
		format!("{}{}{stopped}", kind_letter(self.kind), self.level)
	}
}

/// The one-letter mark of a formation kind on its array badge.
fn kind_letter(kind: FormationKind) -> char {
	match kind {
		FormationKind::Luminous => 'L',
		FormationKind::Turbid => 'T',
		FormationKind::Equilibrium => 'E',
	}
}

/// The display name of a formation kind, as the game names the array it makes.
pub fn kind_name(kind: FormationKind) -> &'static str {
	match kind {
		FormationKind::Luminous => "L-Array",
		FormationKind::Turbid => "T-Array",
		FormationKind::Equilibrium => "E-Array",
	}
}

/// A comment with the world rectangle its text box covers.
pub struct Note {
	pub id: CommentId,
	pub at: Tile,
	pub text: String,
	pub rect: WorldRect,
}

fn note(id: CommentId, comment: &protogrid_core::Comment) -> Note {
	let lines = comment.text.lines().count().max(1);
	let chars = comment
		.text
		.lines()
		.map(|line| line.chars().count())
		.max()
		.unwrap_or(1)
		.max(1);
	let [x, y, ..] = tile_rect(comment.at);
	Note {
		id,
		at: comment.at,
		text: comment.text.clone(),
		rect: [
			x,
			y,
			chars as f32 * NOTE_CHAR_W + 2.0 * NOTE_PAD,
			lines as f32 * NOTE_LINE_H + 2.0 * NOTE_PAD,
		],
	}
}

/// A belt or pipe as a polyline through tile centres, from one port to the other, in world units.
/// A port tile joins the polyline only when neither the path nor the other end's port tile already
/// holds it, so no point repeats and the polyline never folds back on itself: `pieces` needs that to
/// cover every path tile.
pub struct Run {
	pub id: ConduitId,
	pub layer: Layer,
	pub points: Vec<[f32; 2]>,
	/// The path tiles, which a click picks one of; `points` also holds the port tiles at the ends.
	pub tiles: Vec<Tile>,
}

pub struct Scene {
	facilities: Vec<Placed>,
	conduits: Vec<Run>,
	notes: Vec<Note>,
	slot: HashMap<FacilityId, usize>,
	buckets: Vec<Vec<u32>>,
	/// Consumers outside every power coverage area.
	unpowered: BTreeSet<FacilityId>,
	/// Facilities and conduits that a warning names.
	warned_facilities: BTreeSet<FacilityId>,
	warned_conduits: BTreeSet<ConduitId>,
	/// Facilities a validation error names, including every production-to-production port contact.
	invalid: BTreeSet<FacilityId>,
	/// Underground pairs as the world centres of their two ports.
	undergrounds: Vec<[[f32; 2]; 2]>,
	/// The array areas the sheet's forges project.
	arrays: Vec<Array>,
	/// The sheet's total buildable rectangle.
	bounds: Rect,
	/// The AIC area inside its margin.
	aic: Rect,
}

impl Default for Scene {
	fn default() -> Self {
		Self {
			facilities: Vec::new(),
			conduits: Vec::new(),
			notes: Vec::new(),
			slot: HashMap::new(),
			buckets: vec![Vec::new(); (BUCKETS * BUCKETS) as usize],
			unpowered: BTreeSet::new(),
			warned_facilities: BTreeSet::new(),
			warned_conduits: BTreeSet::new(),
			invalid: BTreeSet::new(),
			undergrounds: Vec::new(),
			arrays: Vec::new(),
			bounds: Rect {
				min: Tile::new(0, 0),
				w: 0,
				h: 0,
			},
			aic: Rect {
				min: Tile::new(0, 0),
				w: 0,
				h: 0,
			},
		}
	}
}

impl Scene {
	/// The scene of `sheet`; empty when the blueprint has no such sheet.
	pub fn build(blueprint: &Blueprint, catalog: &Catalog, sheet: SheetId) -> Scene {
		let Some(sheet) = blueprint.sheet(sheet) else {
			return Scene::default();
		};
		let facilities: Vec<Placed> = sheet
			.facilities
			.iter()
			.filter_map(|(&id, facility)| place(id, facility, catalog))
			.collect();
		let slot: HashMap<FacilityId, usize> =
			facilities.iter().enumerate().map(|(i, f)| (f.id, i)).collect();
		let conduits = sheet
			.conduits
			.iter()
			.filter_map(|(&id, conduit)| run(id, conduit, &facilities, &slot))
			.collect();
		let undergrounds = sheet
			.undergrounds
			.iter()
			.filter_map(|pair| underground(pair, &facilities, &slot))
			.collect();
		let notes = sheet
			.comments
			.iter()
			.map(|(&id, comment)| note(id, comment))
			.collect();
		let analysis = analyze(sheet, catalog);
		let missing_activation: BTreeSet<FacilityId> = analysis
			.warnings
			.iter()
			.filter_map(|warning| match warning {
				Warning::MissingActivation { facility } => Some(*facility),
				_ => None,
			})
			.collect();
		let arrays = analysis
			.arrays
			.iter()
			.map(|area| Array {
				rect: rect_world(area.rect),
				kind: area.kind,
				level: area.level,
				stopped: area
					.slots
					.iter()
					.any(|(facility, _)| missing_activation.contains(facility)),
			})
			.collect();
		let warnings = analysis.warnings;
		let warned_facilities = warnings.iter().flat_map(facilities_named).collect();
		let warned_conduits = warnings.iter().filter_map(conduit_named).collect();
		let mut invalid: BTreeSet<FacilityId> = blueprint
			.validate(catalog)
			.err()
			.into_iter()
			.flat_map(|error| error.targets())
			.filter_map(|target| match target {
				DiagnosticTarget::Facility(id) => Some(id),
				DiagnosticTarget::Port(port) => Some(port.facility),
				_ => None,
			})
			.collect();
		invalid.extend(
			warnings
				.iter()
				.filter(|warning| matches!(warning, Warning::DirectContact { .. }))
				.flat_map(facilities_named),
		);
		invalid.retain(|id| slot.contains_key(id));
		let buckets = index(&facilities);
		Scene {
			facilities,
			conduits,
			notes,
			slot,
			buckets,
			unpowered: power_report(sheet, catalog).unpowered,
			warned_facilities,
			warned_conduits,
			invalid,
			undergrounds,
			arrays,
			bounds: Rect {
				min: Tile::new(0, 0),
				w: i32::from(sheet.w),
				h: i32::from(sheet.h),
			},
			aic: sheet.aic(),
		}
	}

	/// The sheet's total buildable rectangle.
	pub fn bounds(&self) -> Rect {
		self.bounds
	}

	/// The AIC area inside the sheet's margin.
	pub fn aic(&self) -> Rect {
		self.aic
	}

	pub fn facilities(&self) -> &[Placed] {
		&self.facilities
	}

	pub fn conduits(&self) -> &[Run] {
		&self.conduits
	}

	pub fn notes(&self) -> &[Note] {
		&self.notes
	}

	pub fn note(&self, id: CommentId) -> Option<&Note> {
		self.notes.iter().find(|note| note.id == id)
	}

	/// The topmost comment whose box covers `world`.
	pub fn note_at(&self, world: [f32; 2]) -> Option<CommentId> {
		let point = [world[0], world[1], 0.0, 0.0];
		self.notes
			.iter()
			.rev()
			.find(|note| overlaps(note.rect, point))
			.map(|note| note.id)
	}

	/// The comments whose box touches the world rectangle `rect`.
	pub fn notes_in(&self, rect: WorldRect) -> Vec<CommentId> {
		self.notes
			.iter()
			.filter(|note| overlaps(note.rect, rect))
			.map(|note| note.id)
			.collect()
	}

	pub fn conduit(&self, id: ConduitId) -> Option<&Run> {
		self.conduits.iter().find(|run| run.id == id)
	}

	/// Every conduit with a path tile on `tile`; a belt and a pipe may share one.
	pub fn conduits_on(&self, tile: Tile) -> impl Iterator<Item = &Run> + '_ {
		self.conduits.iter().filter(move |run| run.tiles.contains(&tile))
	}

	/// The conduit with a path tile on `tile`.
	pub fn conduit_at(&self, tile: Tile) -> Option<ConduitId> {
		self.conduits
			.iter()
			.find(|run| run.tiles.contains(&tile))
			.map(|run| run.id)
	}

	/// The conduit tiles whose cell the world rectangle `rect` touches, with their run.
	pub fn tiles_in(&self, rect: WorldRect) -> Vec<(ConduitId, Tile)> {
		let touched = |tile: &&Tile| overlaps(tile_rect(**tile), rect);
		self.conduits
			.iter()
			.flat_map(|run| run.tiles.iter().filter(touched).map(|&tile| (run.id, tile)))
			.collect()
	}

	/// The facilities outside every power coverage area.
	pub fn unpowered(&self) -> impl Iterator<Item = &Placed> + '_ {
		self.unpowered.iter().filter_map(|&id| self.get(id))
	}

	/// The facilities that a warning names.
	pub fn warned_facilities(&self) -> impl Iterator<Item = &Placed> + '_ {
		self.warned_facilities.iter().filter_map(|&id| self.get(id))
	}

	/// The facilities a validation error names.
	pub fn invalid(&self) -> impl Iterator<Item = &Placed> + '_ {
		self.invalid.iter().filter_map(|&id| self.get(id))
	}

	/// The conduits that a warning names.
	pub fn warned_conduits(&self) -> impl Iterator<Item = &Run> + '_ {
		self.warned_conduits.iter().filter_map(|&id| self.conduit(id))
	}

	/// The area each pylon or relay covers: its footprint grown by its reach.
	pub fn coverage(&self) -> impl Iterator<Item = WorldRect> + '_ {
		self.facilities
			.iter()
			.filter(|placed| placed.reach > 0)
			.map(|placed| grown(rect_world(placed.rect), f32::from(placed.reach) * TILE))
	}

	/// The area each gas environment covers: its provider and its footprint grown by its radius.
	pub fn gas_areas(&self) -> impl Iterator<Item = (FacilityId, WorldRect)> + '_ {
		self.facilities.iter().filter_map(|placed| {
			let environment = placed.environment.as_ref()?;
			Some((
				placed.id,
				grown(rect_world(placed.rect), f32::from(environment.radius) * TILE),
			))
		})
	}

	/// Each underground pair as the world centres of its two ports.
	pub fn undergrounds(&self) -> &[[[f32; 2]; 2]] {
		&self.undergrounds
	}

	/// The array areas the sheet's forges project, in tile order.
	pub fn arrays(&self) -> &[Array] {
		&self.arrays
	}

	pub fn get(&self, id: FacilityId) -> Option<&Placed> {
		self.slot.get(&id).map(|&i| &self.facilities[i])
	}

	/// The facility covering `tile`.
	pub fn facility_at(&self, tile: Tile) -> Option<FacilityId> {
		contains(self.bounds, tile).then_some(())?;
		self.buckets[bucket_of(tile)]
			.iter()
			.map(|&i| &self.facilities[i as usize])
			.find(|f| contains(f.rect, tile))
			.map(|f| f.id)
	}

	/// The port nearest `world` on its tile, if the point is within `reach` tiles of the port's edge
	/// midpoint. Ports of a 1x1 building share its tile, so the nearest edge picks one.
	pub fn port_at(&self, world: [f32; 2], reach: f32) -> Option<PortRef> {
		let tile = tile_at(world);
		let placed = self.get(self.facility_at(tile)?)?;
		let from_centre = |axis: f32, tile_coord: i32| axis / TILE - tile_coord as f32 - 0.5;
		let (dx, dy) = (from_centre(world[0], tile.x), from_centre(world[1], tile.y));
		placed
			.ports
			.iter()
			.enumerate()
			.filter(|(_, port)| port.tile == tile)
			.map(|(port, placement)| {
				let (ex, ey) = edge_midpoint(placement.side);
				(f32::hypot(dx - ex, dy - ey), port)
			})
			.filter(|&(distance, _)| distance <= reach)
			.min_by(|a, b| a.0.total_cmp(&b.0))
			.map(|(_, port)| PortRef {
				facility: placed.id,
				port,
			})
	}

	/// Facilities touching the world rectangle `rect`, in id order.
	pub fn in_rect(&self, rect: WorldRect) -> Vec<FacilityId> {
		let span = |lo: f32, len: f32| {
			let first = (lo / TILE).floor() as i32 / BUCKET;
			let last = ((lo + len) / TILE).floor() as i32 / BUCKET;
			first.clamp(0, BUCKETS - 1)..=last.clamp(0, BUCKETS - 1)
		};
		let mut hits: Vec<u32> = span(rect[1], rect[3])
			.flat_map(|by| span(rect[0], rect[2]).map(move |bx| (by * BUCKETS + bx) as usize))
			.flat_map(|bucket| self.buckets[bucket].iter().copied())
			.filter(|&i| overlaps(rect_world(self.facilities[i as usize].rect), rect))
			.collect();
		hits.sort_unstable();
		hits.dedup();
		hits.into_iter().map(|i| self.facilities[i as usize].id).collect()
	}

	/// Facilities, labels and conduit segments: the drawable items.
	pub fn item_count(&self) -> usize {
		let segments: usize = self.conduits.iter().map(|run| run.points.len() - 1).sum();
		2 * self.facilities.len() + segments
	}
}

fn place(id: FacilityId, facility: &Facility, catalog: &Catalog) -> Option<Placed> {
	let def = catalog.building(&facility.building)?;
	let placement = Placement {
		def,
		at: facility.at,
		rotation: facility.rotation,
	};
	Some(Placed {
		id,
		rect: placement.footprint(),
		name: def.name.clone(),
		building: def.id.0.clone(),
		rotation: facility.rotation,
		recipe: facility.recipe.clone(),
		ports: placement.ports().collect(),
		reach: def.power_reach,
		environment: def.environment.clone(),
		logistics: def.logistics,
		badge: badge_item(facility, catalog).map(|item| item.0.clone()),
		badge_rarity: badge_rarity(facility, catalog),
		port_icons: port_icons(facility, def, &placement, catalog),
		unit_layer: unit_layer(def),
		sim_only: def.sim_only,
	})
}

/// The item a facility's badge shows: the first output of its recipe, else the item a control port is
/// set to; nothing for any other facility.
fn badge_item<'a>(facility: &'a Facility, catalog: &'a Catalog) -> Option<&'a ItemId> {
	let made = facility
		.recipe
		.as_ref()
		.and_then(|id| catalog.recipe(id))
		.and_then(|recipe| recipe.outputs.first())
		.map(|stack| &stack.item);
	made.or(facility.settings.item.as_ref())
}

/// The items a Depot Store's output ports are set to, each at its port's tile. Other facilities show
/// theirs on the badge.
fn port_icons(
	facility: &Facility,
	def: &BuildingDef,
	placement: &Placement,
	catalog: &Catalog,
) -> Vec<PortIcon> {
	if def.depot != Some(Depot::Store) {
		return Vec::new();
	}
	placement
		.ports()
		.enumerate()
		.filter_map(|(port, placed)| {
			let item = facility.settings.port_items.get(&port)?;
			Some(PortIcon {
				port,
				tile: placed.tile,
				item: item.0.clone(),
				rarity: catalog.item(item).map_or_else(Rarity::default, |def| def.rarity),
			})
		})
		.collect()
}

/// The tier of the item on a facility's badge; common when there is none.
fn badge_rarity(facility: &Facility, catalog: &Catalog) -> Rarity {
	badge_item(facility, catalog)
		.and_then(|item| catalog.item(item))
		.map_or_else(Rarity::default, |item| item.rarity)
}

/// The layer of a conduit unit: its control port's layer, else the layer of its ports.
fn unit_layer(def: &BuildingDef) -> Option<Layer> {
	if !def.is_conduit_unit() {
		return None;
	}
	def.control_layer()
		.or_else(|| def.ports.first().map(|port| port.layer))
}

fn run(
	id: ConduitId,
	conduit: &Conduit,
	facilities: &[Placed],
	slot: &HashMap<FacilityId, usize>,
) -> Option<Run> {
	// A free end adds no tile; a port whose facility is gone drops the whole run.
	let end = |port: Option<PortRef>| match port {
		None => Some(None),
		Some(port) => port_tile(port, facilities, slot).map(Some),
	};
	let (start, finish) = (end(conduit.from)?, end(conduit.to)?);
	let tiles = conduit.path.tiles();
	let points = polyline(tiles, start, finish);
	Some(Run {
		id,
		layer: conduit.layer,
		points,
		tiles: tiles.to_vec(),
	})
}

/// The tile of a port, or `None` when its facility is not on the sheet.
fn port_tile(port: PortRef, facilities: &[Placed], slot: &HashMap<FacilityId, usize>) -> Option<Tile> {
	let placed = &facilities[*slot.get(&port.facility)?];
	placed.ports.get(port.port).map(|p| p.tile)
}

fn underground(
	pair: &Underground,
	facilities: &[Placed],
	slot: &HashMap<FacilityId, usize>,
) -> Option<[[f32; 2]; 2]> {
	let centre_of = |port: PortRef| port_tile(port, facilities, slot).map(centre);
	Some([centre_of(pair.inlet)?, centre_of(pair.outlet)?])
}

/// The facilities a warning names.
pub(crate) fn facilities_named(warning: &Warning) -> Vec<FacilityId> {
	match warning {
		Warning::Unpowered { facility }
		| Warning::NoRecipe { facility }
		| Warning::MissingFlow { facility, .. }
		| Warning::UnusedFeed { facility, .. }
		| Warning::OutsideEnvironment { facility, .. }
		| Warning::EnvironmentUnfed { facility }
		| Warning::MissingActivation { facility }
		| Warning::DepotSectionOrphan { facility }
		| Warning::FacilityOutsideAic { facility } => {
			vec![*facility]
		}
		Warning::EnvironmentOverlap { first, second } => vec![*first, *second],
		Warning::DirectContact { first, second } => vec![first.facility, second.facility],
		Warning::DanglingEnd { .. } | Warning::ConduitOutsideAic { .. } => Vec::new(),
	}
}

fn conduit_named(warning: &Warning) -> Option<ConduitId> {
	match warning {
		Warning::UnusedFeed { conduit, .. }
		| Warning::DanglingEnd { conduit, .. }
		| Warning::ConduitOutsideAic { conduit } => Some(*conduit),
		_ => None,
	}
}

/// Offset from a tile's centre to the middle of its `side` edge, in tiles.
fn edge_midpoint(side: Side) -> (f32, f32) {
	match side {
		Side::North => (0.0, -0.5),
		Side::East => (0.5, 0.0),
		Side::South => (0.0, 0.5),
		Side::West => (-0.5, 0.0),
	}
}

fn contains(rect: Rect, tile: Tile) -> bool {
	(rect.min.x..rect.min.x + rect.w).contains(&tile.x) && (rect.min.y..rect.min.y + rect.h).contains(&tile.y)
}

fn grown([x, y, w, h]: WorldRect, by: f32) -> WorldRect {
	[x - by, y - by, w + 2.0 * by, h + 2.0 * by]
}

fn overlaps(a: WorldRect, b: WorldRect) -> bool {
	a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn bucket_of(tile: Tile) -> usize {
	(tile.y / BUCKET * BUCKETS + tile.x / BUCKET) as usize
}

fn index(facilities: &[Placed]) -> Vec<Vec<u32>> {
	let mut buckets = vec![Vec::new(); (BUCKETS * BUCKETS) as usize];
	for (i, placed) in facilities.iter().enumerate() {
		let Rect { min, w, h } = placed.rect;
		let last = Tile::new(
			(min.x + w - 1).min(MAX_GRID - 1),
			(min.y + h - 1).min(MAX_GRID - 1),
		);
		for by in min.y.max(0) / BUCKET..=last.y / BUCKET {
			for bx in min.x.max(0) / BUCKET..=last.x / BUCKET {
				buckets[(by * BUCKETS + bx) as usize].push(i as u32);
			}
		}
	}
	buckets
}

#[cfg(test)]
mod tests;
