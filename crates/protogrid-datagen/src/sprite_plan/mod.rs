// SPDX-License-Identifier: MPL-2.0
//! What the sprite fetch wants, decided from the catalog alone: no network, no files.

use std::collections::BTreeSet;

use protogrid_core::catalog::{BuildingDef, Catalog, Flow, Layer};

use crate::sprite_keys::SpriteKeys;

/// Directory of the game's UI sprites inside the asset repository.
pub const UI: &str = "assets/beyond/dynamicassets/gameplay/ui/sprites/";
/// The folders of the panel icons (building glyphs), relative to [`UI`]; the second has the few the
/// first lacks.
pub const GLYPH_DIRS: [&str; 2] = ["factory/buildingpanelicon", "factory/buildingpaneliconbig"];
/// The swap icon the game puts on a machine's item badge, relative to [`UI`].
pub const SWAP_ICON: &str = "factory/buildingcommon/icon_tips_replace.png";
/// The blueprint pieces folder, relative to [`UI`].
pub const BLUEPRINT_DIR: &str = "blueprint";

/// One of the game's facility status marks, written under `assets/sprites/icons`: the file it becomes
/// and the sprite it comes from, relative to [`UI`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusMark {
	pub file: &'static str,
	pub source: &'static str,
}

/// The machine-state badges the game draws over a facility in its top view. The app tints them per
/// status, so each is extracted as a white silhouette.
pub const STATUS_MARKS: [StatusMark; 4] = [
	StatusMark {
		file: "unpowered.webp",
		source: "factory/buildingcommon/icon_ui_machinestate02.png",
	},
	StatusMark {
		file: "starved.webp",
		source: "factory/buildingcommon/icon_ui_machinestate09.png",
	},
	StatusMark {
		file: "blocked.webp",
		source: "factory/buildingcommon/icon_ui_machinestate04.png",
	},
	StatusMark {
		file: "warning.webp",
		source: "factory/buildingcommon/icon_ui_machinestate10.png",
	},
];

/// One of the game's port chevrons, written as an app mark: the file it becomes under
/// `assets/sprites/marks` and the blueprint piece it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortMark {
	pub file: &'static str,
	pub source: &'static str,
	pub layer: Layer,
	pub flow: Flow,
}

/// The belt and pipe port chevrons, for inputs and outputs; the game draws both at one tile.
pub const PORT_MARKS: [PortMark; 4] = [
	PortMark {
		file: "port_in.webp",
		source: "port_in_1.png",
		layer: Layer::Belt,
		flow: Flow::Input,
	},
	PortMark {
		file: "port_out.webp",
		source: "port_out_1.png",
		layer: Layer::Belt,
		flow: Flow::Output,
	},
	PortMark {
		file: "pipe_port_in.webp",
		source: "pipe_port_in_1.png",
		layer: Layer::Pipe,
		flow: Flow::Input,
	},
	PortMark {
		file: "pipe_port_out.webp",
		source: "pipe_port_out_1.png",
		layer: Layer::Pipe,
		flow: Flow::Output,
	},
];

/// The straight and corner tiles of belts and pipes. Belts are generated (`belt_tile`), pipes are
/// copied from the game.
pub const CONDUIT_TILES: [&str; 6] = [
	"icon_belt_grid.png",
	"icon_belt_corner_1.png",
	"icon_belt_corner_2.png",
	"icon_pipe_grid.png",
	"icon_pipe_corner_1.png",
	"icon_pipe_corner_2.png",
];

/// Name prefixes of the blueprint pieces that are fetched: the tiles above and what the composed
/// building images are made of.
const BLUEPRINT_PREFIXES: [&str; 9] = [
	"bg_machine_",
	"deco_waist",
	"bg_logistic_log_",
	"icon_belt_",
	"icon_pipe_",
	"port_in_",
	"port_out_",
	"pipe_port_in_",
	"pipe_port_out_",
];
const BLUEPRINT_EXCLUDED_PREFIX: &str = "port_out_formation_";

/// One icon to write: its id and the repo paths to try, best first.
#[derive(Debug, PartialEq, Eq)]
pub struct Wanted {
	pub id: String,
	pub candidates: Vec<String>,
}

/// Item icons the app can show, one per distinct icon key (many items share one picture), keyed by
/// `ItemDef::icon`. The items are those of the facilities and the inputs, outputs and byproducts of
/// the recipes.
pub fn item_icons(catalog: &Catalog, keys: &SpriteKeys) -> Vec<Wanted> {
	let from_buildings = catalog.facilities().filter_map(|def| def.item.as_ref());
	let from_recipes = catalog.recipes.values().flat_map(|recipe| {
		let byproduct = recipe.byproduct.iter().map(|extra| &extra.item);
		let stacks = recipe
			.inputs
			.iter()
			.chain(&recipe.outputs)
			.map(|stack| &stack.item);
		stacks.chain(byproduct)
	});
	let icons: BTreeSet<&String> = from_buildings
		.chain(from_recipes)
		.filter_map(|id| catalog.item(id)?.icon.as_ref())
		.collect();
	icons
		.into_iter()
		.map(|icon| Wanted {
			id: icon.clone(),
			candidates: keys
				.icon(icon)
				.map(|key| format!("{UI}itemicon/{key}.png"))
				.into_iter()
				.collect(),
		})
		.collect()
}

/// One icon per facility, keyed by the facility's own id: the first of its variants. Anything that
/// holds a variant id resolves it with `Catalog::variants(id)[0]`. The game's files are found by the
/// game ids in `keys`.
pub fn building_icons(catalog: &Catalog, keys: &SpriteKeys) -> Vec<Wanted> {
	catalog
		.facilities()
		.filter(|def| !def.sim_only)
		.map(|def| {
			let candidates = catalog
				.variants(&def.id)
				.into_iter()
				.flat_map(|variant| building_candidates(catalog, keys, variant))
				.collect();
			Wanted {
				id: def.id.0.clone(),
				candidates,
			}
		})
		.collect()
}

/// Building image, then item icon, then panel icon.
fn building_candidates(catalog: &Catalog, keys: &SpriteKeys, def: &BuildingDef) -> Vec<String> {
	let Some(art) = keys.building(&def.id) else {
		return Vec::new();
	};
	let item = def
		.item
		.iter()
		.filter_map(|item| keys.icon(catalog.item(item)?.icon.as_deref()?))
		.map(|key| format!("{UI}itemicon/{key}.png"));
	[format!("{UI}factory/buildingimage/image_{art}.png")]
		.into_iter()
		.chain(item)
		.chain([format!("{UI}factory/buildingpanelicon/icon_{art}.png")])
		.collect()
}

/// The listed file names that belong to the blueprint families the canvas needs, sorted. The
/// formation zone pieces are fetched by [`formation_zones`] instead: they are their own family,
/// no building composes from them.
pub fn blueprint_pieces(listing: &[String]) -> Vec<String> {
	let mut pieces: Vec<String> = listing
		.iter()
		.filter(|name| {
			name.ends_with(".png")
				&& !name.starts_with(BLUEPRINT_EXCLUDED_PREFIX)
				&& BLUEPRINT_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
		})
		.cloned()
		.collect();
	pieces.sort();
	pieces
}

/// The array zone art the game draws over a projected area: one piece per kind plus the bare
/// frame a stopped area keeps. The game names them `ming`, `hui` and `heng` for the kinds its
/// items call Luminarite, Turbidarite and the Equilibrium pair.
pub fn formation_zones() -> Vec<Wanted> {
	[
		("formation_luminous", "bg_formation_magic_ming.png"),
		("formation_turbid", "bg_formation_magic_hui.png"),
		("formation_equilibrium", "bg_formation_magic_heng.png"),
		("formation_frame", "bg_formation_magic_line.png"),
	]
	.into_iter()
	.map(|(id, source)| Wanted {
		id: id.to_owned(),
		candidates: vec![format!("{UI}{BLUEPRINT_DIR}/{source}")],
	})
	.collect()
}

/// File names of the panel icon (a white silhouette, the glyph the game draws in the middle of a
/// building) of the building with game id `id`, best first. The game's file names abbreviate some ids and misspell
/// udpipe as `pot`; the fluid marker and the generation suffix are dropped as for the body piece.
pub fn glyph_candidates(id: &str) -> Vec<String> {
	const ABBREVIATIONS: [(&str, &str); 8] = [
		("sp_sub_hub", "sp_hub"),
		("miner_4", "liquid_miner"),
		("component_mc", "cmpt_mc"),
		("filling_powder_mc", "filling_pd_mc"),
		("power_station", "power_sta"),
		("seedcollector", "seedcol"),
		("tools_assebling_mc", "tools_asm_mc"),
		("wonder_supply_port", "supplyport"),
	];
	let plain = id.replace("_nop", "");
	let base = plain.strip_suffix("_1").unwrap_or(&plain);
	let mut names: Vec<String> = [id, plain.as_str(), base]
		.into_iter()
		.flat_map(|name| {
			let short = ABBREVIATIONS
				.iter()
				.fold(name.to_owned(), |name, (long, short)| name.replace(long, short));
			[name.to_owned(), short]
		})
		.flat_map(|name| {
			[
				format!("icon_port_{name}.png"),
				format!("icon_pot_{name}.png"),
				format!("icon_{name}.png"),
			]
		})
		.collect();
	let mut seen = BTreeSet::new();
	names.retain(|name| seen.insert(name.clone()));
	names
}

/// Buildings drawn on another building's piece: the pylons on the round `bg_machine_power`, the
/// Xiranite relay on the relay tower's.
const BODY_SHARED: [(&str, &str); 3] = [
	("power_diffuser_1", "power"),
	("power_diffuser_2", "power"),
	("power_pole_3", "power_pole_2"),
];

/// Own pieces that draw only the output ports of their building: the game's fluid tank art shows the
/// output on its east and lacks the input on the west that AKEData lists.
const PIECES_WITHOUT_INPUTS: [&str; 1] = ["bg_machine_liquid_storager_1.png"];

/// Whether the body piece `name` lacks the input ports of its building.
pub fn lacks_inputs(name: &str) -> bool {
	PIECES_WITHOUT_INPUTS.contains(&name)
}

/// The listed piece that is the body of the building with game id `id`: its own bg_machine piece, with the fluid
/// marker and the generation suffix dropped if need be, or its bg_logistic_log piece.
pub fn body_piece<'a>(id: &str, pieces: &'a [String]) -> Option<&'a str> {
	let plain = id.replace("_nop", "");
	let base = plain.strip_suffix("_1").unwrap_or(&plain);
	let shared = BODY_SHARED
		.iter()
		.find(|(own, _)| *own == id)
		.map(|(_, piece)| format!("bg_machine_{piece}.png"));
	let logistic = id
		.strip_prefix("log_")
		.map(|rest| format!("bg_logistic_log_{rest}.png"));
	[
		Some(format!("bg_machine_{id}.png")),
		Some(format!("bg_machine_{plain}.png")),
		Some(format!("bg_machine_{base}.png")),
		shared,
		logistic,
	]
	.into_iter()
	.flatten()
	.find_map(|name| pieces.iter().find(|piece| **piece == name))
	.map(String::as_str)
}

#[cfg(test)]
mod tests;
