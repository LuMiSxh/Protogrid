// SPDX-License-Identifier: MPL-2.0
//! Fetches the in-game icons from a pinned 555me/EndfieldAssets commit into `assets/sprites`.
//!
//! Network is touched only for files missing from the gitignored `.cache/sprites/<rev>/`; a repo
//! path that does not exist is remembered with an `.absent` marker. The files written are exactly
//! the ones `sources.json` lists: anything else under the three sprite folders is deleted.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{ExtendedColorType, ImageReader, Rgba, RgbaImage};
use protogrid_core::catalog::{BuildingDef, Catalog, Layer};
use serde::Deserialize;
use serde_json::json;

use crate::colour;
use crate::compose::{self, Body, Pieces};
use crate::conduit_tile;
use crate::palette;
use crate::sprite_keys::SpriteKeys;
use crate::sprite_plan::{self, BLUEPRINT_DIR, CONDUIT_TILES, GLYPH_DIRS, PORT_MARKS, SWAP_ICON, UI, Wanted};

const REPO: &str = "555me/EndfieldAssets";
const REV: &str = "b87c1316fd9702954576811e9478b16da510d5a0";
const ICON_SIZE: u32 = 64;
/// Pixels per side of an array zone, which the game draws over five tiles: the same 64 px per tile
/// the composed building art uses.
const ZONE_SIZE: u32 = 64 * 5;
/// The dark red-grey every array zone is redrawn in, so the three kinds share the canvas's design.
const ZONE_TINT: [u8; 3] = [60, 53, 53];
/// The game draws the turbid and equilibrium zones fainter than the luminous one; lift all three
/// so they read on the canvas.
const ZONE_ALPHA_GAIN: f32 = 1.8;
/// Pixels per edge of a port mark, one tile; the game's own port pieces are 128.
const MARK_SIZE: u32 = 128;
const DELAY: Duration = Duration::from_millis(200);
const ATTEMPTS: u64 = 4;
const MAX_DOWNLOAD_BYTES: u64 = 16 << 20;

/// Repo files by path, cached on disk; counts the downloads so a rerun can show it made none.
pub(crate) struct Cache {
	root: PathBuf,
	downloads: usize,
}

impl Cache {
	/// The cache under `root/.cache/sprites/<rev>`.
	pub(crate) fn at(root: &Path) -> Cache {
		Cache {
			root: root.join(".cache/sprites").join(REV),
			downloads: 0,
		}
	}

	pub(crate) fn downloads(&self) -> usize {
		self.downloads
	}

	/// The file at `path` in the pinned repo, or `None` when the repo has no such file.
	fn file(&mut self, path: &str) -> Result<Option<Vec<u8>>> {
		let target = self.root.join(path);
		let absent = target.with_file_name(format!("{}.absent", file_name(&target)));
		if let Ok(bytes) = fs::read(&target) {
			return Ok(Some(bytes));
		}
		if absent.exists() {
			return Ok(None);
		}
		let url = format!("https://raw.githubusercontent.com/{REPO}/{REV}/{path}");
		let Some(bytes) = self.download(&url)? else {
			write_file(&absent, b"")?;
			return Ok(None);
		};
		write_file(&target, &bytes)?;
		Ok(Some(bytes))
	}

	/// The first of `candidates` the repo has, with its bytes.
	pub(crate) fn first(&mut self, candidates: &[String]) -> Result<Option<(String, Vec<u8>)>> {
		for path in candidates {
			if let Some(bytes) = self.file(path)? {
				return Ok(Some((path.clone(), bytes)));
			}
		}
		Ok(None)
	}

	/// Names of the files in the blueprint folder, from the GitHub contents API.
	fn blueprint_listing(&mut self) -> Result<Vec<String>> {
		#[derive(Deserialize)]
		struct Entry {
			name: String,
		}
		let path = format!("{UI}{BLUEPRINT_DIR}.listing.json");
		let cached = fs::read(self.root.join(&path)).ok();
		let body = match cached {
			Some(body) => body,
			None => {
				let url =
					format!("https://api.github.com/repos/{REPO}/contents/{UI}{BLUEPRINT_DIR}?ref={REV}");
				let body = self
					.download(&url)?
					.with_context(|| format!("{url} does not exist"))?;
				write_file(&self.root.join(&path), &body)?;
				body
			}
		};
		let entries: Vec<Entry> = serde_json::from_slice(&body).context("parsing the blueprint listing")?;
		Ok(entries.into_iter().map(|entry| entry.name).collect())
	}

	/// GET with a pause before each request and retries on server errors; `None` on 404.
	fn download(&mut self, url: &str) -> Result<Option<Vec<u8>>> {
		self.downloads += 1;
		for attempt in 1..=ATTEMPTS {
			sleep(DELAY);
			match ureq::get(url).call() {
				Ok(response) => {
					let bytes = response
						.into_body()
						.with_config()
						.limit(MAX_DOWNLOAD_BYTES)
						.read_to_vec()
						.with_context(|| format!("reading {url}"))?;
					return Ok(Some(bytes));
				}
				Err(ureq::Error::StatusCode(404)) => return Ok(None),
				Err(ureq::Error::StatusCode(code)) if code < 500 => bail!("GET {url}: status {code}"),
				Err(error) if attempt == ATTEMPTS => return Err(error).context(format!("GET {url}")),
				Err(_) => sleep(Duration::from_secs(2 * attempt)),
			}
		}
		unreachable!("the last attempt returns")
	}
}

/// Rewrites `assets/sprites` for the catalog at `root/data/catalog.json`.
pub fn run(root: &Path) -> Result<()> {
	let catalog_path = root.join("data/catalog.json");
	let text =
		fs::read_to_string(&catalog_path).with_context(|| format!("reading {}", catalog_path.display()))?;
	let catalog = Catalog::from_json(&text).context("parsing the catalog")?;
	let keys = SpriteKeys::read(&root.join("data/sprite-keys.json"))?;
	let mut cache = Cache::at(root);
	let out = root.join("assets/sprites");

	let items = write_icons(
		&mut cache,
		&sprite_plan::item_icons(&catalog, &keys),
		&out.join("items"),
		ICON_SIZE,
	)?;
	let buildings = write_icons(
		&mut cache,
		&sprite_plan::building_icons(&catalog, &keys),
		&out.join("buildings"),
		ICON_SIZE,
	)?;
	let listing = cache.blueprint_listing()?;
	let pieces = sprite_plan::blueprint_pieces(&listing);
	let blueprint = write_blueprint(&out.join("blueprint"))?;
	let zones = write_zones(&mut cache, &sprite_plan::formation_zones(), &out.join("zones"))?;
	let composed = write_composed(&mut cache, &catalog, &keys, &pieces, &out)?;
	write_marks(&mut cache, &out.join("marks"))?;
	let icons = write_status_icons(&mut cache, &out.join("icons"))?;

	let manifest = json!({
		"source": format!("{REPO}@{REV}"),
		"catalog": catalog.version,
		"sources": { "items": items.found, "buildings": buildings.found, "blueprint": blueprint, "zones": zones.found, "composed": composed, "icons": icons },
		"missing": { "items": items.missing, "buildings": buildings.missing, "zones": zones.missing },
	});
	let path = out.join("sources.json");
	write_file(
		&path,
		(serde_json::to_string_pretty(&manifest)? + "\n").as_bytes(),
	)?;
	println!(
		"items {}/{} icons, buildings {}/{} icons, {} conduit tiles, {} composed buildings; {} downloads",
		items.found.len(),
		items.found.len() + items.missing.len(),
		buildings.found.len(),
		buildings.found.len() + buildings.missing.len(),
		blueprint.len(),
		composed.len(),
		cache.downloads(),
	);
	Ok(())
}

struct Written {
	/// Id to the repo path (relative to the UI folder) the icon came from.
	found: BTreeMap<String, String>,
	missing: Vec<String>,
}

/// The array zone art at [`ZONE_SIZE`] in the shared red-grey design. The game's own colours carry
/// no meaning the canvas keeps (the glyph shape does), and the three kinds should read alike.
fn write_zones(cache: &mut Cache, wanted: &[Wanted], dir: &Path) -> Result<Written> {
	let mut written = Written {
		found: BTreeMap::new(),
		missing: Vec::new(),
	};
	for item in wanted {
		match cache.first(&item.candidates)? {
			Some((path, bytes)) => {
				let mut image = fitted_image(&bytes, ZONE_SIZE)?;
				for pixel in image.pixels_mut() {
					let alpha = (f32::from(pixel.0[3]) * ZONE_ALPHA_GAIN).round().min(255.0) as u8;
					*pixel = Rgba([ZONE_TINT[0], ZONE_TINT[1], ZONE_TINT[2], alpha]);
				}
				write_webp(&dir.join(format!("{}.webp", item.id)), &image)?;
				written
					.found
					.insert(item.id.clone(), path.trim_prefix(UI).to_owned());
			}
			None => written.missing.push(item.id.clone()),
		}
	}
	prune(
		dir,
		&written.found.keys().map(|id| format!("{id}.webp")).collect(),
	)?;
	Ok(written)
}

/// Writes each wanted image as a lossless WebP fitted into `size` pixels.
fn write_icons(cache: &mut Cache, wanted: &[Wanted], dir: &Path, size: u32) -> Result<Written> {
	let mut written = Written {
		found: BTreeMap::new(),
		missing: Vec::new(),
	};
	for item in wanted {
		match cache.first(&item.candidates)? {
			Some((path, bytes)) => {
				write_file(
					&dir.join(format!("{}.webp", item.id)),
					&resized_webp(&bytes, size)?,
				)?;
				written
					.found
					.insert(item.id.clone(), path.trim_prefix(UI).to_owned());
			}
			None => written.missing.push(item.id.clone()),
		}
	}
	prune(
		dir,
		&written.found.keys().map(|id| format!("{id}.webp")).collect(),
	)?;
	Ok(written)
}

/// The conduit tiles as WebPs, plus a quarter-size copy of each for the 1x view; returns file name to
/// its source, which is protogrid's generator for every one of them.
fn write_blueprint(dir: &Path) -> Result<BTreeMap<String, String>> {
	let mut written = BTreeMap::new();
	let mut keep = BTreeSet::new();
	for name in CONDUIT_TILES {
		let image = conduit_tile::named(name).with_context(|| format!("no tile named {name}"))?;
		let full = webp_name(name);
		let small = small_name(name);
		write_webp(&dir.join(&full), &image)?;
		write_webp(&dir.join(&small), &small_tile(&image))?;
		keep.extend([full.clone(), small]);
		written.insert(full, "generated".to_owned());
	}
	prune(dir, &keep)?;
	Ok(written)
}

/// A game file name with the app's WebP extension.
fn webp_name(name: &str) -> String {
	name.strip_suffix(".png")
		.map_or_else(|| format!("{name}.webp"), |stem| format!("{stem}.webp"))
}

/// `name` with `_small` before its extension.
fn small_name(name: &str) -> String {
	name.strip_suffix(".png").map_or_else(
		|| format!("{name}_small.webp"),
		|stem| format!("{stem}_small.webp"),
	)
}

/// A quarter-size copy, Lanczos-filtered in linear light with premultiplied alpha: a transparent
/// pixel must not darken the edge it lies next to, or the round corner rims read as rough.
fn small_tile(image: &RgbaImage) -> RgbaImage {
	let (w, h) = (image.width(), image.height());
	let mut linear = image::Rgba32FImage::new(w, h);
	for (dst, src) in linear.pixels_mut().zip(image.pixels()) {
		let alpha = f32::from(src[3]) / 255.0;
		*dst = image::Rgba([
			srgb_to_linear(src[0]) * alpha,
			srgb_to_linear(src[1]) * alpha,
			srgb_to_linear(src[2]) * alpha,
			alpha,
		]);
	}
	let small = image::imageops::resize(&linear, (w / 4).max(1), (h / 4).max(1), FilterType::Lanczos3);
	let mut out = RgbaImage::new(small.width(), small.height());
	for (dst, src) in out.pixels_mut().zip(small.pixels()) {
		let alpha = src[3].clamp(0.0, 1.0);
		let straight = |channel: f32| {
			if alpha > 0.0 {
				linear_to_srgb(channel / alpha)
			} else {
				0
			}
		};
		*dst = image::Rgba([
			straight(src[0]),
			straight(src[1]),
			straight(src[2]),
			(alpha * 255.0).round() as u8,
		]);
	}
	out
}

fn srgb_to_linear(channel: u8) -> f32 {
	let s = f32::from(channel) / 255.0;
	if s <= 0.04045 {
		s / 12.92
	} else {
		((s + 0.055) / 1.055).powf(2.4)
	}
}

fn linear_to_srgb(channel: f32) -> u8 {
	let s = channel.clamp(0.0, 1.0);
	let encoded = if s <= 0.003_130_8 {
		s * 12.92
	} else {
		1.055 * s.powf(1.0 / 2.4) - 0.055
	};
	(encoded * 255.0).round() as u8
}

/// Writes `image` as a lossless WebP, keeping its colours as they are.
fn write_webp(path: &Path, image: &RgbaImage) -> Result<()> {
	let mut bytes = Vec::new();
	WebPEncoder::new_lossless(&mut bytes).encode(
		image.as_raw(),
		image.width(),
		image.height(),
		ExtendedColorType::Rgba8,
	)?;
	write_file(path, &bytes)
}

/// One composed WebP per building variant under `out/composed` and one glyph WebP under `out/glyphs`
/// for each that has a glyph; returns variant id to the body piece it is drawn on (`default` for the
/// frame with port strips).
fn write_composed(
	cache: &mut Cache,
	catalog: &Catalog,
	keys: &SpriteKeys,
	names: &[String],
	out: &Path,
) -> Result<BTreeMap<String, String>> {
	let mut pieces = Pieces::new();
	for name in names {
		let path = format!("{UI}{BLUEPRINT_DIR}/{name}");
		let bytes = cache.file(&path)?.with_context(|| format!("{path} is missing"))?;
		let image = image::load_from_memory(&bytes).with_context(|| format!("decoding {name}"))?;
		pieces.insert(name.clone(), image.to_rgba8());
	}
	let mut written = BTreeMap::new();
	let mut glyphs = BTreeSet::new();
	for facility in catalog.facilities() {
		for def in catalog.variants(&facility.id) {
			if def.sim_only {
				continue;
			}
			let id = &def.id.0;
			let art = keys
				.building(&def.id)
				.with_context(|| format!("{id} has no game art id"))?;
			let own = sprite_plan::body_piece(art, names);
			let body = match own {
				Some(name) if sprite_plan::lacks_inputs(name) => Body::PieceWithoutInputs(&pieces[name]),
				Some(name) => Body::Piece(&pieces[name]),
				None => Body::Frame,
			};
			let image = compose::compose(def, &body, &pieces).with_context(|| format!("composing {id}"))?;
			write_composed_webp(&out.join("composed").join(format!("{id}.webp")), image)?;
			if let Some(glyph) = glyph_of(cache, def, art)? {
				let image = compose::glyph_sprite(def, &glyph);
				write_composed_webp(&out.join("glyphs").join(format!("{id}.webp")), image)?;
				glyphs.insert(id.clone());
			}
			written.insert(id.clone(), own.unwrap_or("default").to_owned());
		}
	}
	prune(
		&out.join("composed"),
		&written.keys().map(|id| format!("{id}.webp")).collect(),
	)?;
	prune(
		&out.join("glyphs"),
		&glyphs.iter().map(|id| format!("{id}.webp")).collect(),
	)?;
	Ok(written)
}

/// The swap mark of an item badge and the four port chevrons, under `marks`.
fn write_marks(cache: &mut Cache, dir: &Path) -> Result<()> {
	write_swap_mark(cache, dir)?;
	let rim = colour::oklch_srgb(0.17, 0.01, 250.0);
	for mark in PORT_MARKS {
		let path = format!("{UI}{BLUEPRINT_DIR}/{}", mark.source);
		let bytes = cache.file(&path)?.with_context(|| format!("{path} is missing"))?;
		let image = image::load_from_memory(&bytes)
			.with_context(|| format!("decoding {path}"))?
			.to_rgba8();
		let fill = match mark.layer {
			Layer::Belt => colour::oklch_srgb(0.917, 0.157, 103.5),
			Layer::Pipe => colour::oklch_srgb(0.65, 0.12, 235.0),
		};
		let output = palette::port_chevron(&image, fill, rim, MARK_SIZE)
			.with_context(|| format!("{path} has no chevron"))?;
		write_webp(&dir.join(mark.file), &output)?;
	}
	let keep = std::iter::once("swap.webp".to_owned())
		.chain(PORT_MARKS.iter().map(|mark| mark.file.to_owned()))
		.collect();
	prune(dir, &keep)
}

/// The machine-state badges the app tints per facility status, under `icons`.
fn write_status_icons(cache: &mut Cache, dir: &Path) -> Result<BTreeMap<String, String>> {
	let mut written = BTreeMap::new();
	for mark in sprite_plan::STATUS_MARKS {
		let path = format!("{UI}{}", mark.source);
		let bytes = cache.file(&path)?.with_context(|| format!("{path} is missing"))?;
		let image = image::load_from_memory(&bytes)
			.with_context(|| format!("decoding {path}"))?
			.to_rgba8();
		let icon = compose::status_mark(&image).with_context(|| format!("{path} draws nothing"))?;
		write_webp(&dir.join(mark.file), &icon)?;
		written.insert(mark.file.to_owned(), mark.source.to_owned());
	}
	prune(dir, &written.keys().cloned().collect())?;
	Ok(written)
}

/// The swap mark of the item badge, `swap.webp`, made from the game's icon.
fn write_swap_mark(cache: &mut Cache, dir: &Path) -> Result<()> {
	let path = format!("{UI}{SWAP_ICON}");
	let bytes = cache.file(&path)?.with_context(|| format!("{path} is missing"))?;
	let icon = image::load_from_memory(&bytes).with_context(|| format!("decoding {path}"))?;
	write_webp(&dir.join("swap.webp"), &compose::swap_mark(&icon.to_rgba8()))
}

/// Recolours `image` to the app's dark palette and writes it as a lossless WebP.
fn write_composed_webp(path: &Path, mut image: RgbaImage) -> Result<()> {
	palette::recolour(&mut image);
	write_webp(path, &image)
}

/// The panel icon of the building, which the game draws as a glyph in its middle; none for the
/// logistics pieces, which are drawn whole.
fn glyph_of(cache: &mut Cache, def: &BuildingDef, art: &str) -> Result<Option<RgbaImage>> {
	if art.starts_with("log_") {
		return Ok(None);
	}
	if matches!(
		art,
		"power_diffuser_1" | "power_diffuser_2" | "power_pole_2" | "power_pole_3"
	) {
		return Ok(Some(power_pole_glyph()));
	}
	let names = sprite_plan::glyph_candidates(art);
	let candidates: Vec<String> = GLYPH_DIRS
		.iter()
		.flat_map(|dir| names.iter().map(move |name| format!("{UI}{dir}/{name}")))
		.collect();
	let Some((path, bytes)) = cache.first(&candidates)? else {
		bail!("{} has no panel icon among {names:?}", def.id.0);
	};
	let image = image::load_from_memory(&bytes).with_context(|| format!("decoding {path}"))?;
	Ok(Some(image.to_rgba8()))
}

/// The panel glyph of the power pylons and relay towers: a crossbar with a nub on top, a post and a
/// wider foot. The game has no panel icon for them, and its port symbols read as a broadcast mark.
fn power_pole_glyph() -> RgbaImage {
	let white = image::Rgba([255, 255, 255, 255]);
	let mut image = RgbaImage::new(128, 256);
	let mut fill = |x0: u32, y0: u32, x1: u32, y1: u32| {
		for y in y0..y1 {
			for x in x0..x1 {
				image.put_pixel(x, y, white);
			}
		}
	};
	fill(56, 20, 72, 40);
	fill(16, 40, 112, 64);
	fill(48, 64, 80, 196);
	fill(40, 196, 88, 232);
	image
}

/// Fits the image into `size` pixels, keeping its aspect, never enlarging.
fn fitted_image(png: &[u8], size: u32) -> Result<RgbaImage> {
	let image = ImageReader::new(Cursor::new(png))
		.with_guessed_format()?
		.decode()
		.context("decoding an icon")?;
	let image = if image.width() > size || image.height() > size {
		image.resize(size, size, FilterType::Lanczos3)
	} else {
		image
	};
	Ok(image.to_rgba8())
}

/// Fits the image into `size` pixels, keeping its aspect, never enlarging; lossless WebP.
fn resized_webp(png: &[u8], size: u32) -> Result<Vec<u8>> {
	let rgba = fitted_image(png, size)?;
	let mut out = Vec::new();
	WebPEncoder::new_lossless(&mut out).encode(
		rgba.as_raw(),
		rgba.width(),
		rgba.height(),
		ExtendedColorType::Rgba8,
	)?;
	Ok(out)
}

/// Deletes the files of `dir` not named in `keep`, so dropped or renamed ids do not linger.
fn prune(dir: &Path, keep: &BTreeSet<String>) -> Result<()> {
	let Ok(entries) = fs::read_dir(dir) else {
		return Ok(());
	};
	for entry in entries {
		let entry = entry?;
		if !keep.contains(&*entry.file_name().to_string_lossy()) {
			fs::remove_file(entry.path()).with_context(|| format!("removing {}", entry.path().display()))?;
		}
	}
	Ok(())
}

fn file_name(path: &Path) -> String {
	path.file_name()
		.unwrap_or_default()
		.to_string_lossy()
		.into_owned()
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
	if let Some(parent) = path.parent() {
		fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
	}
	fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests;
