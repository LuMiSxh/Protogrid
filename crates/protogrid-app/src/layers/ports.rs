// SPDX-License-Identifier: MPL-2.0
//! Port arrows: the arrow drawn on each control port.

use protogrid_core::PortPlacement;
use protogrid_core::catalog::{Flow, Side};
use rune::{El, Spring, el};

use crate::camera::tile_rect;
use crate::editor::{Editor, PortArrow};
use crate::sprites::Sprites;

use super::grid::quarter_turns;
use super::layer;
use super::overlay::accepted_tint;

/// The arrows just outside the ports of the selected facilities, the dragged ones where the drag
/// would put them and the placement ghost; none while the facilities layer is off.
pub fn port_arrows(editor: &Editor, sprites: &Sprites) -> Option<El> {
	let selected = editor
		.port_arrows()
		.into_iter()
		.enumerate()
		.map(|(index, (_, port, wired))| (format!("port-arrow-{index}"), port, wired));
	let ghost_wires = editor.ghost_connection_tiles();
	let ghosts = editor.ghost_ports().into_iter().enumerate().map(|(index, port)| {
		(
			format!("ghost-arrow-{index}"),
			port,
			ghost_wires.contains(&port.tile),
		)
	});
	Some(layer(selected.chain(ghosts).fold(
		el(),
		|layer, (key, port, wired)| {
			layer.child(
				port_arrow(port, wired, sprites)
					.key(key)
					.motion(Spring::NONE)
					.rotate_motion(Spring::NONE),
			)
		},
	)))
}

/// One port's arrow on the tile outside it: the game's chevron in its layer's colour over a dark
/// rim, turned the way the item travels, so an input faces the facility and an output faces away.
fn port_arrow(port: PortPlacement, wired: bool, sprites: &Sprites) -> El {
	let arrow = PortArrow::of(port);
	let [x, y, w, h] = tile_rect(arrow.tile);
	let turns = match port.side {
		Side::North => 0,
		Side::East => 1,
		Side::South => 2,
		Side::West => 3,
	};
	let opacity = match port.flow {
		Flow::Input => 0.72,
		Flow::Output => 1.0,
	};
	let arrow = el()
		.absolute(x, y)
		.size(w, h)
		.pixels(sprites.port_mark(port.layer, port.flow))
		.opacity(opacity)
		.rotate(quarter_turns(turns));
	if wired {
		arrow.pixels_tint(accepted_tint(true))
	} else {
		arrow
	}
}
