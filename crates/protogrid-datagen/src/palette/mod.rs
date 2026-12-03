// SPDX-License-Identifier: MPL-2.0
//! Recolours the game's light blueprint view into the app's dark palette. Pure: pixel in, pixel out.
//!
//! The pieces draw dark lines on light greys; the canvas is near black. Grey pixels are inverted into
//! the range between the panel tone and a light line tone, so the body ends up as a dark panel and the
//! outlines as light lines. Coloured pixels (the yellow port dots, item colours) are kept.

use image::{Rgba, RgbaImage};

/// Panel tone of the app (`#16181c`): what the lightest grey of the game becomes.
const PANEL: f32 = 24.0;
/// Light line tone: what the darkest grey of the game becomes.
const LINE: f32 = 208.0;
/// Grey level of the game's darkest outlines and of its lightest body; between them the mapping is linear.
const DARKEST: f32 = 40.0;
const LIGHTEST: f32 = 255.0;
/// Colour spread (max minus min channel) from which a pixel counts as fully coloured.
const COLOURED: f32 = 60.0;

/// The pixel in the dark palette; alpha is kept.
pub fn dark(pixel: Rgba<u8>) -> Rgba<u8> {
	let [r, g, b, a] = pixel.0.map(f32::from);
	let (low, high) = (r.min(g).min(b), r.max(g).max(b));
	let grey = (r + g + b) / 3.0;
	let light = ((LIGHTEST - grey) / (LIGHTEST - DARKEST)).clamp(0.0, 1.0);
	let mapped = PANEL + (LINE - PANEL) * light;
	let kept = ((high - low) / COLOURED).clamp(0.0, 1.0);
	let mix = |original: f32| (mapped + (original - mapped) * kept).round() as u8;
	Rgba([mix(r), mix(g), mix(b), a as u8])
}

/// Alpha band of a port piece's chevron: its body is drawn at half coverage and its tile outline
/// and cap are fully opaque, so the band picks the chevron alone.
const INK_MIN: u8 = 40;
const INK_MAX: u8 = 210;
/// The least area of the chevron in pixels, which leaves out stray antialiased specks.
const MIN_MARK: usize = 60;
/// How much of the tile the chevron spans, and how much its dark rim grows past it.
const CHEVRON_SHARE: f32 = 0.52;
const RIM_GROWTH: f32 = 1.16;
/// Pixels of padding kept around the chevron so its soft edge is not cut off.
const PAD: u32 = 1;

/// The game's port chevron alone, recoloured with a dark rim and laid centred on a transparent
/// tile `side` pixels square. The light tile body and the pipe cap are dropped. `None` when the
/// image has no chevron.
pub fn port_chevron(image: &RgbaImage, fill: [u8; 3], rim: [u8; 3], side: u32) -> Option<RgbaImage> {
	let [x0, y0, x1, y1] = chevron_bounds(image)?;
	let (width, height) = (x1 - x0 + 1, y1 - y0 + 1);
	let crop = RgbaImage::from_fn(width, height, |x, y| {
		Rgba([255, 255, 255, ink(image.get_pixel(x0 + x, y0 + y).0[3])])
	});
	let target_width = (side as f32 * CHEVRON_SHARE).round().max(1.0) as u32;
	let target_height = (target_width as f32 * height as f32 / width as f32)
		.round()
		.max(1.0) as u32;
	let shape = image::imageops::resize(
		&crop,
		target_width,
		target_height,
		image::imageops::FilterType::Lanczos3,
	);
	let grown = image::imageops::resize(
		&crop,
		(target_width as f32 * RIM_GROWTH).round() as u32,
		(target_height as f32 * RIM_GROWTH).round() as u32,
		image::imageops::FilterType::Lanczos3,
	);
	let mut output = RgbaImage::from_pixel(side, side, Rgba([0, 0, 0, 0]));
	blit(&mut output, &grown, rim);
	blit(&mut output, &shape, fill);
	Some(output)
}

/// The chevron's coverage as opaque alpha. The piece draws the chevron at half coverage over its
/// body, so its core becomes fully opaque while the faint body shadow stays empty.
fn ink(alpha: u8) -> u8 {
	if alpha < INK_MIN {
		return 0;
	}
	(u32::from(alpha) * 255 / 128).min(255) as u8
}

/// The bounding box of the largest eight-connected group drawn in [`INK_MIN`]..=[`INK_MAX`] that
/// does not touch the piece's border: the chevron, not the tile's outline, its body arc or its cap.
fn chevron_bounds(image: &RgbaImage) -> Option<[u32; 4]> {
	let (width, height) = image.dimensions();
	let index = |x: u32, y: u32| (y * width + x) as usize;
	let mut seen = vec![false; (width * height) as usize];
	let mut best: Option<(usize, [u32; 4])> = None;
	for (x, y, pixel) in image.enumerate_pixels() {
		let alpha = pixel.0[3];
		if seen[index(x, y)] || !(INK_MIN..=INK_MAX).contains(&alpha) {
			continue;
		}
		seen[index(x, y)] = true;
		let (mut area, mut border) = (0usize, false);
		let (mut low, mut high) = ([u32::MAX; 2], [0; 2]);
		let mut open = vec![[x, y]];
		while let Some([x, y]) = open.pop() {
			area += 1;
			border |= x == 0 || y == 0 || x + 1 == width || y + 1 == height;
			low = [low[0].min(x), low[1].min(y)];
			high = [high[0].max(x), high[1].max(y)];
			for (nx, ny) in (x.saturating_sub(1)..=(x + 1).min(width - 1))
				.flat_map(|nx| (y.saturating_sub(1)..=(y + 1).min(height - 1)).map(move |ny| (nx, ny)))
			{
				if seen[index(nx, ny)] || !(INK_MIN..=INK_MAX).contains(&image.get_pixel(nx, ny).0[3]) {
					continue;
				}
				seen[index(nx, ny)] = true;
				open.push([nx, ny]);
			}
		}
		if !border && area >= MIN_MARK && best.is_none_or(|(found, _)| area > found) {
			best = Some((area, [low[0], low[1], high[0], high[1]]));
		}
	}
	best.map(|(_, [x0, y0, x1, y1])| {
		[
			x0.saturating_sub(PAD),
			y0.saturating_sub(PAD),
			(x1 + PAD).min(width - 1),
			(y1 + PAD).min(height - 1),
		]
	})
}

/// Draws `piece` centred on `output`, each pixel in `colour` over what is already there.
fn blit(output: &mut RgbaImage, piece: &RgbaImage, colour: [u8; 3]) {
	let left = (output.width() - piece.width()) / 2;
	let top = (output.height() - piece.height()) / 2;
	for (x, y, pixel) in piece.enumerate_pixels() {
		if pixel.0[3] == 0 {
			continue;
		}
		let Some(below) = output.get_pixel_mut_checked(left + x, top + y) else {
			continue;
		};
		*below = over(*below, [colour[0], colour[1], colour[2], pixel.0[3]]);
	}
}

/// `top` over `below`, both in straight alpha.
fn over(below: Rgba<u8>, top: [u8; 4]) -> Rgba<u8> {
	let alpha = f32::from(top[3]) / 255.0;
	let under = f32::from(below.0[3]) / 255.0;
	let out = alpha + under * (1.0 - alpha);
	if out <= 0.0 {
		return Rgba([0, 0, 0, 0]);
	}
	let channel = |axis: usize| {
		((f32::from(top[axis]) * alpha + f32::from(below.0[axis]) * under * (1.0 - alpha)) / out).round()
			as u8
	};
	Rgba([channel(0), channel(1), channel(2), (out * 255.0).round() as u8])
}

/// Recolours every pixel of `image` in place.
pub fn recolour(image: &mut RgbaImage) {
	for pixel in image.pixels_mut() {
		*pixel = dark(*pixel);
	}
}

#[cfg(test)]
mod tests;
