// SPDX-License-Identifier: MPL-2.0
//! The game's images the canvas draws with, decoded on rune's decoder threads: one composed image
//! per building variant (see `protogrid-datagen`), the facility and item icons and the belt and pipe tiles. They
//! are compiled in.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use protogrid_core::catalog::{Catalog, Flow, FormationKind, Layer};
use rune::{Image, ImageCache, Pixels, Waker};

use crate::camera::TILE;
use crate::pieces::Turn;

include!(concat!(env!("OUT_DIR"), "/composed.rs"));

/// The straight tile and the two corner tiles of a belt or a pipe.
pub struct Tiles {
	straight: Image,
	lane: f32,
	corners: [Image; 2],
}

impl Tiles {
	fn load(cache: &ImageCache, lane: f32, straight: &'static [u8], corners: [&'static [u8]; 2]) -> Tiles {
		Tiles {
			straight: cache.load(straight),
			lane,
			corners: corners.map(|bytes| cache.load(bytes)),
		}
	}

	/// The width of the lane the straight tile draws, in world units.
	pub fn lane(&self) -> f32 {
		self.lane
	}

	pub fn straight(&self) -> &Pixels {
		self.straight.pixels()
	}

	pub fn corner(&self, turn: Turn) -> &Pixels {
		self.corners[turn as usize].pixels()
	}

	/// Whether every tile of this set has decoded, so a screenshot draws the real art.
	fn ready(&self) -> bool {
		self.straight.size().is_some() && self.corners.iter().all(|image| image.size().is_some())
	}
}

pub struct Sprites {
	buildings: HashMap<&'static str, Image>,
	/// By variant id; each is a square of the footprint's short edge that stays upright.
	glyphs: HashMap<&'static str, Image>,
	swap_mark: Image,
	belt_port_in: Image,
	belt_port_out: Image,
	pipe_port_in: Image,
	pipe_port_out: Image,
	/// The game's array zone art, one per formation kind.
	zone_luminous: Image,
	zone_turbid: Image,
	zone_equilibrium: Image,
	/// By variant id; the variants of one facility share their icon.
	building_icons: HashMap<String, Rc<Image>>,
	/// By item id; items that share a picture share its image.
	item_icons: HashMap<String, Rc<Image>>,
	/// The game's facility status marks, by role; a role the game lacks is absent.
	status: HashMap<&'static str, Image>,
	belt: Tiles,
	pipe: Tiles,
	belt_small: Tiles,
	pipe_small: Tiles,
}

impl Sprites {
	/// Starts decoding every image; `wake` redraws the window as each one lands.
	pub fn new(wake: Waker, catalog: &Catalog) -> Sprites {
		let cache = ImageCache::new(wake);
		Sprites {
			building_icons: building_icons(&cache, catalog),
			item_icons: item_icons(&cache, catalog),
			status: STATUS
				.iter()
				.map(|&(role, bytes)| (role, cache.load(bytes)))
				.collect(),
			buildings: COMPOSED
				.iter()
				.map(|&(id, bytes)| (id, cache.load(bytes)))
				.collect(),
			glyphs: GLYPHS
				.iter()
				.map(|&(id, bytes)| (id, cache.load(bytes)))
				.collect(),
			swap_mark: cache.load(include_bytes!("../../../../assets/sprites/marks/swap.webp").as_slice()),
			belt_port_in: cache
				.load(include_bytes!("../../../../assets/sprites/marks/port_in.webp").as_slice()),
			belt_port_out: cache
				.load(include_bytes!("../../../../assets/sprites/marks/port_out.webp").as_slice()),
			pipe_port_in: cache
				.load(include_bytes!("../../../../assets/sprites/marks/pipe_port_in.webp").as_slice()),
			pipe_port_out: cache
				.load(include_bytes!("../../../../assets/sprites/marks/pipe_port_out.webp").as_slice()),
			zone_luminous: cache
				.load(include_bytes!("../../../../assets/sprites/zones/formation_luminous.webp").as_slice()),
			zone_turbid: cache
				.load(include_bytes!("../../../../assets/sprites/zones/formation_turbid.webp").as_slice()),
			zone_equilibrium: cache.load(
				include_bytes!("../../../../assets/sprites/zones/formation_equilibrium.webp").as_slice(),
			),
			belt: Tiles::load(
				&cache,
				TILE,
				include_bytes!("../../../../assets/sprites/blueprint/icon_belt_grid.webp"),
				[
					include_bytes!("../../../../assets/sprites/blueprint/icon_belt_corner_1.webp"),
					include_bytes!("../../../../assets/sprites/blueprint/icon_belt_corner_2.webp"),
				],
			),
			pipe: Tiles::load(
				&cache,
				TILE,
				include_bytes!("../../../../assets/sprites/blueprint/icon_pipe_grid.webp"),
				[
					include_bytes!("../../../../assets/sprites/blueprint/icon_pipe_corner_1.webp"),
					include_bytes!("../../../../assets/sprites/blueprint/icon_pipe_corner_2.webp"),
				],
			),
			belt_small: Tiles::load(
				&cache,
				TILE,
				include_bytes!("../../../../assets/sprites/blueprint/icon_belt_grid_small.webp"),
				[
					include_bytes!("../../../../assets/sprites/blueprint/icon_belt_corner_1_small.webp"),
					include_bytes!("../../../../assets/sprites/blueprint/icon_belt_corner_2_small.webp"),
				],
			),
			pipe_small: Tiles::load(
				&cache,
				TILE,
				include_bytes!("../../../../assets/sprites/blueprint/icon_pipe_grid_small.webp"),
				[
					include_bytes!("../../../../assets/sprites/blueprint/icon_pipe_corner_1_small.webp"),
					include_bytes!("../../../../assets/sprites/blueprint/icon_pipe_corner_2_small.webp"),
				],
			),
		}
	}

	/// A sprites set that never wakes anyone, for tests and benches.
	pub fn silent(catalog: &Catalog) -> Sprites {
		Sprites::new(Arc::new(|| {}), catalog)
	}

	/// The composed image of a building, in its canonical rotation.
	pub fn building(&self, id: &str) -> Option<&Pixels> {
		self.buildings.get(id).map(Image::pixels)
	}

	/// The glyph of a building: a square of its footprint's short edge, drawn unrotated at its centre.
	pub fn glyph(&self, id: &str) -> Option<&Pixels> {
		self.glyphs.get(id).map(Image::pixels)
	}

	/// The swap mark of an item badge on a machine.
	pub fn swap_mark(&self) -> &Pixels {
		self.swap_mark.pixels()
	}

	/// The game's chevron for a port of `layer` and `flow`, on a transparent one-tile mark.
	pub fn port_mark(&self, layer: Layer, flow: Flow) -> &Pixels {
		let image = match (layer, flow) {
			(Layer::Belt, Flow::Input) => &self.belt_port_in,
			(Layer::Belt, Flow::Output) => &self.belt_port_out,
			(Layer::Pipe, Flow::Input) => &self.pipe_port_in,
			(Layer::Pipe, Flow::Output) => &self.pipe_port_out,
		};
		image.pixels()
	}

	/// The game's zone art for an array of `kind`, drawn across its five tiles.
	pub fn zone(&self, kind: FormationKind) -> &Pixels {
		let image = match kind {
			FormationKind::Luminous => &self.zone_luminous,
			FormationKind::Turbid => &self.zone_turbid,
			FormationKind::Equilibrium => &self.zone_equilibrium,
		};
		image.pixels()
	}

	/// The upright icon of a building, if it has one.
	pub fn building_icon(&self, id: &str) -> Option<&Pixels> {
		self.building_icons.get(id).map(|image| image.pixels())
	}

	/// The icon of an item, if the game has one.
	pub fn item_icon(&self, id: &str) -> Option<&Pixels> {
		self.item_icons.get(id).map(|image| image.pixels())
	}

	/// Whether every sprite has decoded. An export waits for this so the image never catches a
	/// half-loaded set; the callback that wakes the app as each image lands brings the next check.
	pub fn ready(&self) -> bool {
		self.buildings.values().all(|image| image.size().is_some())
			&& self.glyphs.values().all(|image| image.size().is_some())
			&& self.building_icons.values().all(|image| image.size().is_some())
			&& self.item_icons.values().all(|image| image.size().is_some())
			&& self.status.values().all(|image| image.size().is_some())
			&& [
				&self.swap_mark,
				&self.belt_port_in,
				&self.belt_port_out,
				&self.pipe_port_in,
				&self.pipe_port_out,
				&self.zone_luminous,
				&self.zone_turbid,
				&self.zone_equilibrium,
			]
			.iter()
			.all(|image| image.size().is_some())
			&& self.belt.ready()
			&& self.pipe.ready()
			&& self.belt_small.ready()
			&& self.pipe_small.ready()
	}

	/// Whether the sprite set has an icon for `item`; pickers leave the rest out.
	pub fn has_item_icon(&self, id: &str) -> bool {
		self.item_icons.contains_key(id)
	}

	/// The game's mark for a facility status role (`unpowered`, `warning`, ...), if it has one; the
	/// app tints it to the status colour.
	pub fn status_mark(&self, role: &str) -> Option<&Pixels> {
		self.status.get(role).map(Image::pixels)
	}

	pub fn tiles(&self, layer: Layer) -> &Tiles {
		match layer {
			Layer::Belt => &self.belt,
			Layer::Pipe => &self.pipe,
		}
	}

	/// The prefiltered quarter-size tiles, drawn at the 1x view where the full art minifies roughly.
	pub fn small_tiles(&self, layer: Layer) -> &Tiles {
		match layer {
			Layer::Belt => &self.belt_small,
			Layer::Pipe => &self.pipe_small,
		}
	}
}

fn building_icons(cache: &ImageCache, catalog: &Catalog) -> HashMap<String, Rc<Image>> {
	let mut icons = HashMap::new();
	for facility in catalog.facilities() {
		let Some(&(_, bytes)) = ICONS.iter().find(|(id, _)| *id == facility.id.0) else {
			continue;
		};
		let image = Rc::new(cache.load(bytes));
		for variant in catalog.variants(&facility.id) {
			icons.insert(variant.id.0.clone(), Rc::clone(&image));
		}
	}
	icons
}

/// Item icons by item id, each from the picture its icon key names; items that share a key share it.
fn item_icons(cache: &ImageCache, catalog: &Catalog) -> HashMap<String, Rc<Image>> {
	let images: HashMap<&str, Rc<Image>> = ITEMS
		.iter()
		.map(|&(key, bytes)| (key, Rc::new(cache.load(bytes))))
		.collect();
	catalog
		.items
		.values()
		.filter_map(|item| {
			let image = images.get(item.icon.as_deref()?)?;
			Some((item.id.0.clone(), Rc::clone(image)))
		})
		.collect()
}

#[cfg(test)]
mod tests;
