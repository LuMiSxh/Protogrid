// SPDX-License-Identifier: MPL-2.0
//! The flash pulse drawn over a facility that has just changed.

use crate::ui;
use rune::{El, Shape, canvas};

use crate::camera::rect_world;
use crate::flash::{Flash, Pulse};
use crate::scene::Scene;

use super::grid::conduit_style;
use super::{MARK, layer, ring};

/// How opaque the flash on an agent's edit is.
const FLASH: f32 = 0.55;

/// The accent flash on what an agent just edited, drawn while the pulse is lit; `None` while dark or over.
pub fn flash(scene: &Scene, flash: &Flash) -> Option<El> {
	(flash.pulse()? == Pulse::Lit).then(|| {
		let accent = ui::colors().accent;
		let facilities =
			flash
				.facilities()
				.iter()
				.filter_map(|&id| scene.get(id))
				.fold(Shape::new(), |shape, placed| {
					let area = rect_world(placed.rect);
					ring(shape.rect(area, accent.alpha(FLASH)), area, MARK, accent)
				});
		layer(canvas(
			flash
				.conduits()
				.iter()
				.filter_map(|&id| scene.conduit(id))
				.fold(facilities, |shape, run| {
					let (_, width) = conduit_style(run.layer);
					shape.stroke(run.points.clone(), width + 2.0 * MARK, accent.alpha(0.8))
				}),
		))
	})
}
