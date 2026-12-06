// SPDX-License-Identifier: MPL-2.0
//! An ASCII picture of one sheet for an agent: where every facility sits, which way its belts and
//! pipes run, and what each port links to. Exact paths stay in `get_blueprint`.

use std::collections::{BTreeMap, BTreeSet};

use protogrid_core::catalog::{BuildingDef, Catalog, Layer};
use protogrid_core::topology::Topology;
use protogrid_core::{
	Facility, FacilityId, PortPlacement, PortRef, Rect, Scenario, Sheet, SheetId, Tile, Underground,
};
use serde_json::{Value, json};

/// Facility glyphs in id order. A sheet with more facilities than this marks the rest `?`.
const GLYPHS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

struct Placed<'a> {
	id: FacilityId,
	facility: &'a Facility,
	def: &'a BuildingDef,
	footprint: Rect,
	ports: Vec<PortPlacement>,
	glyph: char,
}

/// The part of the sheet the picture shows, and the facilities inside it.
struct Shown<'a> {
	rect: Rect,
	visible: &'a [usize],
	grouped: bool,
}

/// How much of the overview comes back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verbosity {
	/// The picture and its text legend, which names each facility, its id and its recipe.
	#[default]
	Ascii,
	/// Also the per-port legend, every connection and the comments as JSON.
	Full,
}

/// The overview of `sheet`, whose id is `sheet_id`. `focus` is the temporary region when it belongs
/// to this sheet, and `view` limits the picture, legend and connections to one rectangle.
pub fn json(
	sheet_id: SheetId,
	sheet: &Sheet,
	scenario: &Scenario,
	catalog: &Catalog,
	focus: Option<Rect>,
	view: Option<Rect>,
	verbosity: Verbosity,
) -> Value {
	let mut placed = placed(sheet, catalog);
	let mut answer = json!({
		"sheet": sheet_id,
		"name": sheet.name,
		"size": { "w": sheet.w, "h": sheet.h },
		"aic": rect_json(sheet.aic()),
		"focus": focus.map_or(Value::Null, rect_json),
	});
	let Some(rect) = view.or_else(|| content_view(&placed, sheet)) else {
		answer["area"] = Value::Null;
		answer["ascii"] = json!(format!(
			"sheet {} \"{}\" {}x{} is empty\n",
			sheet_id.0, sheet.name, sheet.w, sheet.h
		));
		if verbosity == Verbosity::Full {
			answer["legend"] = json!([]);
			answer["connections"] = json!([]);
			answer["comments"] = json!([]);
		}
		return answer;
	};
	let visible: Vec<usize> = placed
		.iter()
		.enumerate()
		.filter(|(_, entry)| entry.footprint.overlaps(rect))
		.map(|(index, _)| index)
		.collect();
	let grouped = glyphs(&mut placed, &visible);
	let shown = Shown {
		rect,
		visible: &visible,
		grouped,
	};
	answer["area"] = rect_json(shown.rect);
	answer["ascii"] = json!(picture(sheet_id, sheet, &placed, scenario, catalog, &shown));
	if verbosity == Verbosity::Full {
		let visible_ids: BTreeSet<FacilityId> = visible.iter().map(|&index| placed[index].id).collect();
		let port_at = ports_by_ref(&placed);
		let touching = Topology::new(sheet, catalog).touching_links();
		let touching_by_port: BTreeMap<PortRef, PortRef> = touching
			.iter()
			.flat_map(|&(from, to)| [(from, to), (to, from)])
			.collect();
		let conduit_end = conduit_ends(sheet);
		let link_of = |port: PortRef| link_json(port, &conduit_end, &touching_by_port);
		let legend: Vec<Value> = visible
			.iter()
			.map(|&index| facility_json(&placed[index], scenario, &link_of))
			.collect();
		let comments: Vec<Value> = sheet
			.comments
			.iter()
			.filter(|(_, comment)| rect.contains(comment.at))
			.map(|(&id, comment)| json!({ "comment": id, "at": comment.at, "text": comment.text }))
			.collect();
		answer["legend"] = json!(legend);
		answer["connections"] = json!(connections_json(sheet, &port_at, &touching, rect, &visible_ids));
		answer["comments"] = json!(comments);
	}
	answer
}

/// The rectangle covering every facility, conduit and comment, with one tile of margin, clamped
/// to the sheet; `None` for a sheet with no content.
fn content_view(placed: &[Placed<'_>], sheet: &Sheet) -> Option<Rect> {
	let mut used: BTreeSet<Tile> = placed.iter().flat_map(|entry| entry.footprint.tiles()).collect();
	used.extend(
		sheet
			.conduits
			.values()
			.flat_map(|run| run.path.tiles().iter().copied()),
	);
	used.extend(sheet.comments.values().map(|comment| comment.at));
	let first = used.iter().next().copied()?;
	let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
	for tile in &used {
		x0 = x0.min(tile.x);
		y0 = y0.min(tile.y);
		x1 = x1.max(tile.x);
		y1 = y1.max(tile.y);
	}
	let min = Tile::new((x0 - 1).max(0), (y0 - 1).max(0));
	let max = Tile::new(
		(x1 + 1).min(i32::from(sheet.w) - 1),
		(y1 + 1).min(i32::from(sheet.h) - 1),
	);
	Some(Rect {
		min,
		w: max.x - min.x + 1,
		h: max.y - min.y + 1,
	})
}

/// Gives each visible facility a glyph. With more facilities than glyphs, one glyph stands for each
/// building type so the picture stays readable; returns whether it grouped.
fn glyphs(placed: &mut [Placed<'_>], visible: &[usize]) -> bool {
	if visible.len() <= GLYPHS.len() {
		for (index, &position) in visible.iter().enumerate() {
			placed[position].glyph = GLYPHS.get(index).map_or('?', |&glyph| char::from(glyph));
		}
		return false;
	}
	let mut by_building: BTreeMap<String, char> = BTreeMap::new();
	for &position in visible {
		let building = placed[position].def.id.0.clone();
		let next = by_building.len();
		let glyph = *by_building
			.entry(building)
			.or_insert_with(|| GLYPHS.get(next).map_or('?', |&glyph| char::from(glyph)));
		placed[position].glyph = glyph;
	}
	true
}

/// A rectangle as `{x, y, w, h}`.
pub(crate) fn rect_json(rect: Rect) -> Value {
	json!({ "x": rect.min.x, "y": rect.min.y, "w": rect.w, "h": rect.h })
}

fn placed<'a>(sheet: &'a Sheet, catalog: &'a Catalog) -> Vec<Placed<'a>> {
	let placed: Vec<Placed<'a>> = sheet
		.facilities
		.iter()
		.filter_map(|(&id, facility)| {
			let def = catalog.building(&facility.building)?;
			let placement = protogrid_core::Placement {
				def,
				at: facility.at,
				rotation: facility.rotation,
			};
			Some(Placed {
				id,
				facility,
				def,
				footprint: placement.footprint(),
				ports: placement.ports().collect(),
				glyph: '?',
			})
		})
		.collect();
	placed
}

fn ports_by_ref(placed: &[Placed<'_>]) -> BTreeMap<PortRef, PortPlacement> {
	placed
		.iter()
		.flat_map(|entry| {
			entry.ports.iter().enumerate().map(move |(port, at)| {
				(
					PortRef {
						facility: entry.id,
						port,
					},
					*at,
				)
			})
		})
		.collect()
}

/// The conduit that ends on each port, with the port at its other end.
fn conduit_ends(sheet: &Sheet) -> BTreeMap<PortRef, (protogrid_core::ConduitId, Option<PortRef>)> {
	let mut ends = BTreeMap::new();
	for (&id, run) in &sheet.conduits {
		if let Some(from) = run.from {
			ends.entry(from).or_insert((id, run.to));
		}
		if let Some(to) = run.to {
			ends.entry(to).or_insert((id, run.from));
		}
	}
	ends
}

fn link_json(
	port: PortRef,
	conduit_end: &BTreeMap<PortRef, (protogrid_core::ConduitId, Option<PortRef>)>,
	touching: &BTreeMap<PortRef, PortRef>,
) -> Value {
	if let Some((conduit, other)) = conduit_end.get(&port) {
		let mut link = json!({ "kind": "conduit", "conduit": conduit });
		if let Some(other) = other {
			link["other"] = json!(other);
		}
		return link;
	}
	match touching.get(&port) {
		Some(other) => json!({ "kind": "touching", "other": other }),
		None => Value::Null,
	}
}

fn facility_json(placed: &Placed<'_>, scenario: &Scenario, link_of: &impl Fn(PortRef) -> Value) -> Value {
	let mut entry = json!({
		"glyph": placed.glyph.to_string(),
		"facility": placed.id,
		"building": placed.facility.building,
		"name": placed.def.name,
		"at": placed.facility.at,
		"size": { "w": placed.footprint.w, "h": placed.footprint.h },
		"rotation": placed.facility.rotation,
	});
	if let Some(recipe) = &placed.facility.recipe {
		entry["recipe"] = json!(recipe);
	}
	if !placed.facility.extra_recipes.is_empty() {
		entry["extra_recipes"] = json!(placed.facility.extra_recipes);
	}
	if !placed.facility.settings.is_default() {
		entry["settings"] = json!(placed.facility.settings);
	}
	if let Some(rate) = scenario.sources.get(&placed.id) {
		entry["source_rate"] = json!(rate);
	}
	if let Some(prime) = scenario.primes.get(&placed.id) {
		entry["prime"] = json!(prime);
	}
	if !placed.ports.is_empty() {
		let ports: Vec<Value> = placed
			.ports
			.iter()
			.enumerate()
			.map(|(port, at)| {
				json!({
					"port": port,
					"tile": at.tile,
					"outside": at.outside(),
					"side": at.side,
					"flow": at.flow,
					"layer": at.layer,
					"link": link_of(PortRef { facility: placed.id, port }),
				})
			})
			.collect();
		entry["ports"] = Value::Array(ports);
	}
	entry
}

fn connections_json(
	sheet: &Sheet,
	port_at: &BTreeMap<PortRef, PortPlacement>,
	touching: &[(PortRef, PortRef)],
	view: Rect,
	visible: &BTreeSet<FacilityId>,
) -> Vec<Value> {
	let mut connections: Vec<Value> = sheet
		.conduits
		.iter()
		.filter(|(_, run)| {
			run.ports().any(|port| visible.contains(&port.facility))
				|| run.path.tiles().iter().any(|tile| view.contains(*tile))
		})
		.map(|(&id, run)| {
			json!({
				"kind": "conduit",
				"conduit": id,
				"layer": run.layer,
				"from": run.from,
				"to": run.to,
				"tiles": run.path.tiles().len(),
			})
		})
		.collect();
	for &(from, to) in touching {
		if (visible.contains(&from.facility) || visible.contains(&to.facility))
			&& let Some(at) = port_at.get(&from)
		{
			connections.push(json!({
				"kind": "touching",
				"layer": at.layer,
				"from": from,
				"to": to,
			}));
		}
	}
	for Underground { inlet, outlet } in &sheet.undergrounds {
		if visible.contains(&inlet.facility) || visible.contains(&outlet.facility) {
			connections.push(json!({ "kind": "underground", "inlet": inlet, "outlet": outlet }));
		}
	}
	connections
}

fn picture(
	sheet_id: SheetId,
	sheet: &Sheet,
	placed: &[Placed<'_>],
	scenario: &Scenario,
	catalog: &Catalog,
	shown: &Shown<'_>,
) -> String {
	let facility_cells: BTreeMap<Tile, char> = shown
		.visible
		.iter()
		.flat_map(|&index| {
			let entry = &placed[index];
			entry.footprint.tiles().map(move |tile| (tile, entry.glyph))
		})
		.collect();
	let port_at = ports_by_ref(placed);
	let mut belt: BTreeMap<Tile, char> = BTreeMap::new();
	let mut pipe: BTreeMap<Tile, char> = BTreeMap::new();
	for run in sheet.conduits.values() {
		for (tile, belt_char, pipe_char) in conduit_chars(run, &port_at) {
			match run.layer {
				Layer::Belt => belt.insert(tile, belt_char),
				Layer::Pipe => pipe.insert(tile, pipe_char),
			};
		}
	}
	let comment_tiles: BTreeSet<Tile> = sheet
		.comments
		.values()
		.map(|comment| comment.at)
		.filter(|tile| shown.rect.contains(*tile))
		.collect();

	let (x0, y0) = (shown.rect.min.x, shown.rect.min.y);
	let (x1, y1) = (x0 + shown.rect.w - 1, y0 + shown.rect.h - 1);
	let mut ascii = format!(
		"sheet {} \"{}\" {}x{}, showing x {}..{} and y {}..{}\n",
		sheet_id.0, sheet.name, sheet.w, sheet.h, x0, x1, y0, y1
	);
	let columns = decimal_places(x1.max(0) as u32);
	let gutter = decimal_places(y1.max(0) as u32).max(2);
	let lead = " ".repeat(gutter + 3);
	for place in (0..columns).rev() {
		ascii.push_str(&lead);
		for x in x0..=x1 {
			ascii.push(digit(x.max(0) as u32, place));
		}
		ascii.push('\n');
	}
	for y in y0..=y1 {
		ascii.push_str(&format!("{y:>gutter$} | "));
		for x in x0..=x1 {
			ascii.push(cell(
				Tile::new(x, y),
				&facility_cells,
				&belt,
				&pipe,
				&comment_tiles,
			));
		}
		ascii.push('\n');
	}
	ascii.push_str(&legend_text(placed, scenario, sheet, catalog, shown));
	ascii
}

fn cell(
	tile: Tile,
	facility: &BTreeMap<Tile, char>,
	belt: &BTreeMap<Tile, char>,
	pipe: &BTreeMap<Tile, char>,
	comments: &BTreeSet<Tile>,
) -> char {
	if let Some(&glyph) = facility.get(&tile) {
		return glyph;
	}
	match (belt.get(&tile), pipe.get(&tile)) {
		(Some(_), Some(_)) => '*',
		(Some(&glyph), None) | (None, Some(&glyph)) => glyph,
		(None, None) if comments.contains(&tile) => '#',
		(None, None) => '.',
	}
}

/// The belt arrow and pipe line for each tile of `run`, in flow order.
fn conduit_chars(
	run: &protogrid_core::Conduit,
	port_at: &BTreeMap<PortRef, PortPlacement>,
) -> Vec<(Tile, char, char)> {
	let tiles = run.path.tiles();
	let implied = match (run.from, run.to) {
		(Some(from), Some(to)) => port_at
			.get(&from)
			.zip(port_at.get(&to))
			.and_then(|(from, to)| step(from.outside(), to.outside())),
		_ => None,
	};
	(0..tiles.len())
		.map(|index| {
			let previous = match index.checked_sub(1) {
				Some(before) => step(tiles[before], tiles[index]).or(implied),
				None => implied,
			};
			let next = tiles
				.get(index + 1)
				.and_then(|after| step(tiles[index], *after))
				.or(implied);
			(
				tiles[index],
				belt_char(next.or(previous)),
				pipe_char(previous, next),
			)
		})
		.collect()
}

fn step(from: Tile, to: Tile) -> Option<(i32, i32)> {
	let (dx, dy) = (to.x - from.x, to.y - from.y);
	(dx.abs() + dy.abs() == 1).then_some((dx, dy))
}

fn belt_char(direction: Option<(i32, i32)>) -> char {
	match direction {
		Some((1, 0)) => '>',
		Some((-1, 0)) => '<',
		Some((0, 1)) => 'v',
		Some((0, -1)) => '^',
		_ => '?',
	}
}

fn pipe_char(previous: Option<(i32, i32)>, next: Option<(i32, i32)>) -> char {
	if previous.is_some() && next.is_some() && previous != next {
		return '+';
	}
	match next.or(previous) {
		Some((_, 0)) => '-',
		Some((0, _)) => '|',
		_ => '+',
	}
}

fn legend_text(
	placed: &[Placed<'_>],
	scenario: &Scenario,
	sheet: &Sheet,
	catalog: &Catalog,
	shown: &Shown<'_>,
) -> String {
	let visible_ids: BTreeSet<FacilityId> = shown.visible.iter().map(|&index| placed[index].id).collect();
	let mut text = String::from("legend:\n");
	for &index in shown.visible {
		text.push_str("  ");
		text.push_str(&legend_line(&placed[index], scenario, catalog));
		text.push('\n');
	}
	for link in &sheet.undergrounds {
		if visible_ids.contains(&link.inlet.facility) || visible_ids.contains(&link.outlet.facility) {
			text.push_str(&format!(
				"  underground: {} -> {}\n",
				port_label(link.inlet),
				port_label(link.outlet)
			));
		}
	}
	for comment in sheet
		.comments
		.values()
		.filter(|comment| shown.rect.contains(comment.at))
	{
		let note = comment.text.replace(['\n', '\r'], " ");
		text.push_str(&format!(
			"  note at ({},{}): {}\n",
			comment.at.x, comment.at.y, note
		));
	}
	if shown.grouped {
		text.push_str("  glyphs group facilities by building type\n");
	}
	text.push_str("  belt: > < ^ v (flow)  pipe: - | +  belt and pipe on a tile: *  comment: #  empty: .\n");
	text
}

fn port_label(port: PortRef) -> String {
	format!("#{}/{}", port.facility.0, port.port)
}

fn legend_line(placed: &Placed<'_>, scenario: &Scenario, catalog: &Catalog) -> String {
	let mut line = format!(
		"{}  #{}  {} ({})  {}x{} at ({},{}) rot {}",
		placed.glyph,
		placed.id.0,
		placed.def.name,
		placed.def.id.0,
		placed.footprint.w,
		placed.footprint.h,
		placed.facility.at.x,
		placed.facility.at.y,
		u16::from(placed.facility.rotation),
	);
	if let Some(recipe) = &placed.facility.recipe {
		line.push_str(&format!("  recipe {}", recipe.0));
	}
	if !placed.facility.extra_recipes.is_empty() {
		let recipes: Vec<&str> = placed
			.facility
			.extra_recipes
			.iter()
			.map(|recipe| recipe.0.as_str())
			.collect();
		line.push_str(&format!("  recipes {}", recipes.join(", ")));
	}
	let settings = &placed.facility.settings;
	if let Some(item) = &settings.item {
		line.push_str(&format!("  item {}", item_name(catalog, item)));
	}
	if let Some(limit) = settings.limit {
		line.push_str(&format!("  limit {limit}"));
	}
	if let Some(gas) = &settings.environment {
		line.push_str(&format!("  environment {}", item_name(catalog, gas)));
	}
	if let Some(rate) = scenario.sources.get(&placed.id) {
		line.push_str(&format!("  rate {rate}/min"));
	}
	if let Some(prime) = scenario.primes.get(&placed.id) {
		line.push_str(&format!(
			"  primed {} {}",
			prime.count,
			item_name(catalog, &prime.item)
		));
	}
	line
}

fn item_name<'a>(catalog: &'a Catalog, item: &'a protogrid_core::catalog::ItemId) -> &'a str {
	catalog
		.item(item)
		.map_or(item.0.as_str(), |def| def.name.as_str())
}

fn decimal_places(mut value: u32) -> usize {
	let mut places = 1;
	while value >= 10 {
		value /= 10;
		places += 1;
	}
	places
}

fn digit(value: u32, place: usize) -> char {
	let divisor = 10u32.pow(place as u32);
	char::from(b'0' + ((value / divisor) % 10) as u8)
}
