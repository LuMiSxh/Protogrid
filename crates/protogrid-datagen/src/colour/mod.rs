// SPDX-License-Identifier: MPL-2.0
//! Reads an item's material colour from its icon, and gives that colour enough lightness and chroma
//! to read as a small dot on the app's near-black canvas. Pure: pixels in, `#rrggbb` out.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use image::RgbaImage;
use protogrid_core::catalog::Catalog;

use crate::sprite_keys::SpriteKeys;
use crate::sprite_plan;
use crate::sprites::Cache;

/// Alpha from which an icon pixel belongs to the item rather than its soft edge or background.
const OPAQUE: u8 = 128;
/// The least lightness a dot gets, so a dark material does not vanish into the canvas.
const MIN_LIGHTNESS: f64 = 0.74;
/// Below this chroma the icon reads as a neutral material, which stays a light grey rather than
/// picking up a meaningless hue.
const NEUTRAL_CHROMA: f64 = 0.035;
/// The chroma a coloured dot gets at least, and at most: enough to tell materials apart without
/// turning into neon.
const MIN_CHROMA: f64 = 0.09;
const MAX_CHROMA: f64 = 0.16;

/// How many items got a colour, and how many item icons were found or missed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Filled {
	pub coloured: usize,
	pub icons: usize,
	pub missing: usize,
}

/// Sets every item's colour from the icon the sprite stage downloads for it. Items without an icon,
/// or whose icon has no opaque pixels, keep no colour and the app falls back to white.
pub fn fill(catalog: &mut Catalog, keys: &SpriteKeys, cache: &mut Cache) -> Result<Filled> {
	let mut colours: BTreeMap<String, Option<String>> = BTreeMap::new();
	let mut filled = Filled::default();
	for wanted in sprite_plan::item_icons(catalog, keys) {
		let Some((path, bytes)) = cache.first(&wanted.candidates)? else {
			filled.missing += 1;
			continue;
		};
		let image = image::load_from_memory(&bytes)
			.with_context(|| format!("decoding {path}"))?
			.to_rgba8();
		colours.insert(wanted.id, from_icon(&image));
		filled.icons += 1;
	}
	for item in catalog.items.values_mut() {
		let Some(colour) = item.icon.as_ref().and_then(|icon| colours.get(icon)) else {
			continue;
		};
		item.color = colour.clone();
		if item.color.is_some() {
			filled.coloured += 1;
		}
	}
	Ok(filled)
}

/// The material colour of `image`: the mean of its opaque pixels in OKLab, lifted in lightness and
/// chroma so it reads on the dark canvas. `None` when nothing opaque is there.
pub fn from_icon(image: &RgbaImage) -> Option<String> {
	let mut sum = [0.0; 3];
	let mut count = 0u32;
	for pixel in image.pixels().filter(|pixel| pixel.0[3] >= OPAQUE) {
		let lab = srgb_to_oklab([pixel.0[0], pixel.0[1], pixel.0[2]]);
		sum = [0, 1, 2].map(|axis| sum[axis] + lab[axis]);
		count += 1;
	}
	if count == 0 {
		return None;
	}
	let lab = sum.map(|channel| channel / f64::from(count));
	let [lightness, chroma, hue] = oklch(lab);
	let chroma = if chroma < NEUTRAL_CHROMA {
		0.0
	} else {
		chroma.clamp(MIN_CHROMA, MAX_CHROMA)
	};
	let [r, g, b] = oklch_srgb(lightness.max(MIN_LIGHTNESS), chroma, hue);
	Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// OKLCH of an OKLab colour, hue in degrees.
fn oklch([lightness, a, b]: [f64; 3]) -> [f64; 3] {
	let chroma = a.hypot(b);
	let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
	[lightness, chroma, hue]
}

/// An OKLCH colour as sRGB bytes; out-of-gamut channels are clamped.
pub fn oklch_srgb(lightness: f64, chroma: f64, hue: f64) -> [u8; 3] {
	let (sin, cos) = hue.to_radians().sin_cos();
	let a = chroma * cos;
	let b = chroma * sin;
	let l = lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
	let m = lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
	let s = lightness - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
	let (l, m, s) = (l * l * l, m * m * m, s * s * s);
	let rgb = [
		4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
		-1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
		-0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
	];
	rgb.map(encode)
}

/// sRGB bytes as OKLab.
fn srgb_to_oklab(rgb: [u8; 3]) -> [f64; 3] {
	let [r, g, b] = rgb.map(linearise);
	let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
	let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
	let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
	let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
	[
		0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
		1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
		0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
	]
}

/// One sRGB channel as linear light.
fn linearise(channel: u8) -> f64 {
	let channel = f64::from(channel) / 255.0;
	if channel <= 0.040_45 {
		channel / 12.92
	} else {
		((channel + 0.055) / 1.055).powf(2.4)
	}
}

/// Linear light as one sRGB channel.
fn encode(channel: f64) -> u8 {
	let channel = channel.clamp(0.0, 1.0);
	let encoded = if channel <= 0.003_130_8 {
		12.92 * channel
	} else {
		1.055 * channel.powf(1.0 / 2.4) - 0.055
	};
	(encoded * 255.0).round() as u8
}

#[cfg(test)]
mod tests;
