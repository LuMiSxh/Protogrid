// SPDX-License-Identifier: MPL-2.0
//! An ASCII picture of one sheet for an agent: where every facility sits, which way its belts and
//! pipes run, and what each port links to. Exact paths stay in `get_blueprint`.

use std::collections::{BTreeMap, BTreeSet};

use protogrid_core::analysis;
use protogrid_core::catalog::{BuildingDef, Catalog, Layer};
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

/// The overview of `sheet`, whose id is `sheet_id`. `focus` is the temporary region when it belongs
/// to this sheet.
pub fn json(
	sheet_id: SheetId,
	sheet: &Sheet,
	scenario: &Scenario,
	catalog: &Catalog,
	focus: Option<Rect>,
) -> Value {
	let placed = placed(sheet, catalog);
	let port_at = ports_by_ref(&placed);
	let touching = analysis::touching_links(sheet, catalog);
	let touching_by_port: BTreeMap<PortRef, PortRef> = touching
		.iter()
		.flat_map(|&(from, to)| [(from, to), (to, from)])
		.collect();
	let conduit_end = conduit_ends(sheet);
	let link_of = |port: PortRef| link_json(port, &conduit_end, &touching_by_port);

	let legend: Vec<Value> = placed
		.iter()
		.map(|placed| facility_json(placed, scenario, &link_of))
		.collect();
	let connections = connections_json(sheet, &port_at, &touching);
	let comments: Vec<Value> = sheet
		.comments
		.iter()
		.map(|(&id, comment)| json!({ "comment": id, "at": comment.at, "text": comment.text }))
		.collect();
	let (ascii, area) = picture(sheet_id, sheet, &placed, scenario, catalog);

	json!({
		"sheet": sheet_id,
		"name": sheet.name,
		"size": { "w": sheet.w, "h": sheet.h },
		"aic": rect_json(sheet.aic()),
		"focus": focus.map_or(Value::Null, rect_json),
		"area": area,
		"ascii": ascii,
		"legend": legend,
		"connections": connections,
		"comments": comments,
	})
}

/// A rectangle as `{x, y, w, h}`.
pub(crate) fn rect_json(rect: Rect) -> Value {
	json!({ "x": rect.min.x, "y": rect.min.y, "w": rect.w, "h": rect.h })
}

fn placed<'a>(sheet: &'a Sheet, catalog: &'a Catalog) -> Vec<Placed<'a>> {
	let mut placed: Vec<Placed<'a>> = sheet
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
	for (index, entry) in placed.iter_mut().enumerate() {
		entry.glyph = GLYPHS.get(index).map_or('?', |&glyph| char::from(glyph));
	}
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
) -> Vec<Value> {
	let mut connections: Vec<Value> = sheet
		.conduits
		.iter()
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
		if let Some(at) = port_at.get(&from) {
			connections.push(json!({
				"kind": "touching",
				"layer": at.layer,
				"from": from,
				"to": to,
			}));
		}
	}
	for Underground { inlet, outlet } in &sheet.undergrounds {
		connections.push(json!({ "kind": "underground", "inlet": inlet, "outlet": outlet }));
	}
	connections
}

fn picture(
	sheet_id: SheetId,
	sheet: &Sheet,
	placed: &[Placed<'_>],
	scenario: &Scenario,
	catalog: &Catalog,
) -> (String, Value) {
	let mut facility_cells: BTreeMap<Tile, char> = BTreeMap::new();
	for entry in placed {
		for tile in entry.footprint.tiles() {
			facility_cells.insert(tile, entry.glyph);
		}
	}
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
	let comment_tiles: BTreeSet<Tile> = sheet.comments.values().map(|comment| comment.at).collect();

	let mut used: BTreeSet<Tile> = facility_cells.keys().copied().collect();
	used.extend(belt.keys().copied());
	used.extend(pipe.keys().copied());
	used.extend(comment_tiles.iter().copied());
	let Some(first) = used.iter().next().copied() else {
		return (
			format!(
				"sheet {} \"{}\" {}x{} is empty\n",
				sheet_id.0, sheet.name, sheet.w, sheet.h
			),
			Value::Null,
		);
	};
	let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
	for tile in &used {
		x0 = x0.min(tile.x);
		y0 = y0.min(tile.y);
		x1 = x1.max(tile.x);
		y1 = y1.max(tile.y);
	}
	x0 = (x0 - 1).max(0);
	y0 = (y0 - 1).max(0);
	x1 = (x1 + 1).min(i32::from(sheet.w) - 1);
	y1 = (y1 + 1).min(i32::from(sheet.h) - 1);
	let area = json!({ "x": x0, "y": y0, "w": x1 - x0 + 1, "h": y1 - y0 + 1 });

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
	ascii.push_str(&legend_text(placed, scenario, sheet, catalog));
	(ascii, area)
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

fn legend_text(placed: &[Placed<'_>], scenario: &Scenario, sheet: &Sheet, catalog: &Catalog) -> String {
	let mut text = String::from("legend:\n");
	for entry in placed {
		text.push_str("  ");
		text.push_str(&legend_line(entry, scenario, catalog));
		text.push('\n');
	}
	for link in &sheet.undergrounds {
		text.push_str(&format!(
			"  underground: {} -> {}\n",
			port_label(link.inlet),
			port_label(link.outlet)
		));
	}
	for comment in sheet.comments.values() {
		let note = comment.text.replace(['\n', '\r'], " ");
		text.push_str(&format!(
			"  note at ({},{}): {}\n",
			comment.at.x, comment.at.y, note
		));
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
