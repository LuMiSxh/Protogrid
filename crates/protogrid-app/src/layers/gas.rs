// SPDX-License-Identifier: MPL-2.0
//! The gas layer: the gas elements and the active-gas marks.

use std::rc::Rc;

use crate::ui;
use protogrid_core::sim::TickState;
use rune::{El, Shape, canvas_with};

use crate::scene::Scene;

use super::layer;

/// The square gas environments, faint under the routes.
pub(super) fn gas(scene: Rc<Scene>) -> El {
	layer(canvas_with(move |_, _| {
		scene.gas_areas().fold(Shape::new(), |shape, (_, area)| {
			shape.rect(area, ui::gas_cover().alpha(0.10))
		})
	}))
}

/// The environments that are active in the running simulation, over their static areas.
pub(super) fn gas_active(scene: Rc<Scene>, state: TickState) -> El {
	layer(canvas_with(move |_, _| {
		scene
			.gas_areas()
			.filter(|(id, _)| state.environments.contains_key(id))
			.fold(Shape::new(), |shape, (_, area)| {
				shape.rect(area, ui::gas_cover().alpha(0.22))
			})
	}))
}
