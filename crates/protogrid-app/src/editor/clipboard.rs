// SPDX-License-Identifier: MPL-2.0
//! Copy, paste, duplicate and drag: the ops and ghosts a clipboard or drag would put down.

use super::*;

impl Editor {
	/// The selection as a clip; a failure becomes the status error.
	pub(super) fn selection_clip(&mut self) -> Option<Clip> {
		let ids = self.selection.ids();
		let parts = self.selection.parts();
		if ids.is_empty() && parts.is_empty() {
			return None;
		}
		let copied = self.shared.lock().copy_parts(&ids, &parts);
		match copied {
			Ok(clip) => Some(clip),
			Err(error) => {
				self.error = Some(error.info());
				None
			}
		}
	}

	pub(super) fn copy_selection(&mut self) -> bool {
		let Some(clip) = self.selection_clip() else {
			return false;
		};
		self.clipboard = Some(clip);
		true
	}

	pub(super) fn arm(&mut self, tool: Tool) {
		self.tool = tool;
		self.refresh_ghost();
	}

	pub(super) fn arm_paste(&mut self) {
		match self.clipboard.clone() {
			Some(clip) => self.arm(Tool::Paste { clip, turns: 0 }),
			None => {
				self.error = Some(
					ErrorInfo::new("NothingToPaste", "Nothing to paste: copy something first.")
						.with_hint("Copy a selection first."),
				)
			}
		}
	}

	pub(super) fn pending(&self) -> Option<Pending> {
		match (&self.gesture, &self.tool) {
			(Gesture::Drag(drag), _) => self.drag_pending(drag),
			(
				Gesture::Idle,
				Tool::Place {
					building,
					rotation,
					recipe,
				},
			) => self.place_pending(building, *rotation, recipe.as_ref()),
			(Gesture::Idle, Tool::Paste { clip, turns }) => self.paste_pending(clip, *turns),
			_ => None,
		}
	}

	/// The one conduit on the unit's layer that the footprint covers. With none, the unit is placed as
	/// usual; with several it is placed too, which the overlap check then refuses.
	fn split_target(
		&self,
		def: &protogrid_core::catalog::BuildingDef,
		footprint: &Rect,
	) -> Option<ConduitId> {
		let layer = def.ports.first()?.layer;
		let covered: BTreeSet<ConduitId> = footprint
			.tiles()
			.flat_map(|tile| self.scene.conduits_on(tile))
			.filter(|run| run.layer == layer)
			.map(|run| run.id)
			.collect();
		match covered.len() {
			1 => covered.first().copied(),
			_ => None,
		}
	}

	/// The footprint is centred on the cursor tile (rounding towards the top-left).
	fn place_pending(
		&self,
		building: &BuildingId,
		rotation: Rotation,
		recipe: Option<&RecipeId>,
	) -> Option<Pending> {
		let cursor = self.hover?;
		let def = self.catalog().building(building)?;
		let size = Placement {
			def,
			at: Tile::new(0, 0),
			rotation,
		}
		.footprint();
		let at = cursor.shifted(-(size.w / 2), -(size.h / 2));
		let footprint = Rect { min: at, ..size };
		let split = def
			.is_conduit_unit()
			.then(|| self.split_target(def, &footprint))
			.flatten();
		let op = match split {
			Some(conduit) => Op::Insert {
				conduit,
				building: building.clone(),
				at,
				rotation,
			},
			None => Op::Place {
				sheet: self.sheet,
				building: building.clone(),
				at,
				rotation,
				recipe: recipe.cloned(),
			},
		};
		Some(Pending {
			op,
			shown: vec![Shown {
				rect: Rect { min: at, ..size },
				building: building.clone(),
				rotation,
			}],
			conduits: Vec::new(),
			connections: Vec::new(),
			pasted: 0,
		})
	}

	/// The clip's bounding box, turned as the tool asks, is centred on the cursor tile.
	fn paste_pending(&self, clip: &Clip, turns: u8) -> Option<Pending> {
		let cursor = self.hover?;
		let clip = &clip.rotated(self.catalog(), turns);
		let shown = self.clip_shown(clip);
		let bounds = bounds(&shown)?;
		let (dx, dy) = (
			cursor.x - (bounds.min.x + bounds.w / 2),
			cursor.y - (bounds.min.y + bounds.h / 2),
		);
		Some(Pending {
			op: Op::Paste {
				sheet: self.sheet,
				dx,
				dy,
				clip: clip.clone(),
			},
			shown: shifted(&shown, dx, dy),
			conduits: self.clip_conduits(clip, dx, dy),
			connections: self.paste_connections(clip, dx, dy),
			pasted: 0,
		})
	}

	/// The tiles where the paste would wire a free conduit end to a port already on the sheet.
	fn paste_connections(&self, clip: &Clip, dx: i32, dy: i32) -> Vec<Tile> {
		let session = self.shared.lock();
		let Some(sheet) = session.blueprint().sheet(self.sheet) else {
			return Vec::new();
		};
		clip.connections(sheet, &self.catalog, dx, dy)
			.into_iter()
			.map(|connection| connection.tile)
			.collect()
	}

	pub(super) fn drag_pending(&self, drag: &Drag) -> Option<Pending> {
		let (dx, dy) = drag.offset;
		let (mut ops, pasted, conduits, connections) = if (dx, dy) == (0, 0) {
			(Vec::new(), 0, Vec::new(), Vec::new())
		} else if drag.duplicate {
			let clip = self.shared.lock().copy_parts(&drag.ids, &drag.parts).ok()?;
			let pasted = clip.conduits.len();
			let conduits = self.clip_conduits(&clip, dx, dy);
			let connections = self.paste_connections(&clip, dx, dy);
			(
				vec![Op::Paste {
					sheet: self.sheet,
					dx,
					dy,
					clip,
				}],
				pasted,
				conduits,
				connections,
			)
		} else {
			let (ops, pasted, connections) = self.move_selection(drag, dx, dy)?;
			let conduits = self.moved_conduits(drag, dx, dy);
			(ops, pasted, conduits, connections)
		};
		ops.extend(self.turn_ops(drag));
		Some(Pending {
			op: batch(ops)?,
			shown: self.dragged_shown(drag),
			conduits,
			connections,
			pasted,
		})
	}

	/// The clip's runs as ghost polylines at the place a paste would put them.
	fn clip_conduits(&self, clip: &Clip, dx: i32, dy: i32) -> Vec<ConduitGhost> {
		let port_tile = |port: Option<ClipPort>| -> Option<Tile> {
			let port = port?;
			let facility = clip.facilities.get(port.facility)?;
			let def = self.catalog.building(&facility.building)?;
			let at = facility.at.shifted(dx, dy);
			Some(
				Placement {
					def,
					at,
					rotation: facility.rotation,
				}
				.port(port.port)?
				.tile,
			)
		};
		clip.conduits
			.iter()
			.map(|conduit| {
				let mut points = Vec::new();
				points.extend(port_tile(conduit.from).map(centre));
				points.extend(
					conduit
						.path
						.tiles()
						.iter()
						.map(|&tile| centre(tile.shifted(dx, dy))),
				);
				points.extend(port_tile(conduit.to).map(centre));
				ConduitGhost {
					layer: conduit.layer,
					points,
				}
			})
			.collect()
	}

	/// The runs a facility drag carries whole: those with both ends on facilities that move.
	fn moved_conduits(&self, drag: &Drag, dx: i32, dy: i32) -> Vec<ConduitGhost> {
		let session = self.shared.lock();
		let Some(sheet) = session.blueprint().sheet(self.sheet) else {
			return Vec::new();
		};
		sheet
			.conduits
			.values()
			.filter(|run| {
				let mut ports = run.ports();
				ports.next().is_some() && run.ports().all(|port| drag.ids.contains(&port.facility))
			})
			.map(|run| ConduitGhost {
				layer: run.layer,
				points: run
					.path
					.tiles()
					.iter()
					.map(|&tile| centre(tile.shifted(dx, dy)))
					.collect(),
			})
			.collect()
	}

	/// The rotations a drag puts down: each carried facility turned by the drag's quarter turns.
	fn turn_ops(&self, drag: &Drag) -> Vec<Op> {
		drag.ids
			.iter()
			.filter_map(|&id| {
				let placed = self.scene.get(id)?;
				let rotation = turned(placed.rotation, drag.turns);
				(rotation != placed.rotation).then_some(Op::Rotate {
					facility: id,
					rotation,
				})
			})
			.collect()
	}

	/// The footprints the dragged facilities would take: turned by the drag, then moved along with it.
	fn dragged_shown(&self, drag: &Drag) -> Vec<Shown> {
		let shown: Vec<Shown> = drag
			.ids
			.iter()
			.filter_map(|&id| self.scene.get(id))
			.filter_map(|placed| {
				let building = BuildingId(placed.building.clone());
				let rotation = turned(placed.rotation, drag.turns);
				let def = self.catalog().building(&building)?;
				let rect = Placement {
					def,
					at: placed.rect.min,
					rotation,
				}
				.footprint();
				Some(Shown {
					rect,
					building,
					rotation,
				})
			})
			.collect();
		shifted(&shown, drag.offset.0, drag.offset.1)
	}

	/// The ports of the dragged facilities where the drag would put them.
	pub(super) fn dragged_ports(&self) -> Vec<(FacilityId, PortPlacement)> {
		let Gesture::Drag(drag) = &self.gesture else {
			return Vec::new();
		};
		let (dx, dy) = drag.offset;
		let mut ports = Vec::new();
		for &id in &drag.ids {
			if !self.is_visible(id) {
				continue;
			}
			let Some(placed) = self.scene.get(id) else {
				continue;
			};
			let building = BuildingId(placed.building.clone());
			let Some(def) = self.catalog().building(&building) else {
				continue;
			};
			let rotation = turned(placed.rotation, drag.turns);
			let at = placed.rect.min.shifted(dx, dy);
			ports.extend(Placement { def, at, rotation }.ports().map(|port| (id, port)));
		}
		ports
	}

	/// The ports of a shown footprint, resolved against the catalog.
	pub(super) fn shown_ports(&self, shown: &Shown) -> Vec<PortPlacement> {
		self.catalog()
			.building(&shown.building)
			.map(|def| {
				Placement {
					def,
					at: shown.rect.min,
					rotation: shown.rotation,
				}
				.ports()
				.collect()
			})
			.unwrap_or_default()
	}

	/// Moves the facilities, which carry the runs between them along. Any other selected run or run tile
	/// is cut out and pasted at the new place, wired to any ports it lands on.
	fn move_selection(&self, drag: &Drag, dx: i32, dy: i32) -> Option<(Vec<Op>, usize, Vec<Tile>)> {
		let loose = self.loose_parts(drag);
		let clip = self.shared.lock().copy_parts(&[], &loose).ok()?;
		let pasted = clip.conduits.len();
		let connections = if pasted > 0 {
			self.moved_connections(drag, &clip, dx, dy)
		} else {
			Vec::new()
		};
		let mut ops = removal_ops(&loose);
		if !drag.ids.is_empty() {
			ops.push(Op::Move {
				facilities: drag.ids.clone(),
				dx,
				dy,
			});
		}
		if pasted > 0 {
			ops.push(Op::Paste {
				sheet: self.sheet,
				dx,
				dy,
				clip,
			});
		}
		Some((ops, pasted, connections))
	}

	/// The tiles where a moved run would wire to a port once the drag lands: the sheet with the
	/// dragged facilities already at their new place, so the preview matches the paste after the move.
	fn moved_connections(&self, drag: &Drag, clip: &Clip, dx: i32, dy: i32) -> Vec<Tile> {
		let session = self.shared.lock();
		let Some(sheet) = session.blueprint().sheet(self.sheet) else {
			return Vec::new();
		};
		let mut after = sheet.clone();
		for &id in &drag.ids {
			if let Some(facility) = after.facilities.get_mut(&id) {
				facility.at = facility.at.shifted(dx, dy);
			}
		}
		for part in &drag.parts {
			if let ConduitPart::Line(id) = part {
				after.conduits.remove(id);
			}
		}
		clip.connections(&after, &self.catalog, dx, dy)
			.into_iter()
			.map(|connection| connection.tile)
			.collect()
	}

	/// The parts of a drag that no moved facility carries: all but the runs whose ports are all on
	/// them, whether the run or one of its tiles was selected.
	fn loose_parts(&self, drag: &Drag) -> Vec<ConduitPart> {
		let session = self.shared.lock();
		let Some(sheet) = session.blueprint().sheet(self.sheet) else {
			return Vec::new();
		};
		let carried = |part: &ConduitPart| {
			let id = match *part {
				ConduitPart::Line(id) | ConduitPart::Tile(id, _) => id,
			};
			sheet.conduits.get(&id).is_some_and(|run| {
				run.ports().next().is_some() && run.ports().all(|port| drag.ids.contains(&port.facility))
			})
		};
		drag.parts.iter().copied().filter(|part| !carried(part)).collect()
	}

	/// The run tiles a drag would put down, with the layer of their run.
	pub fn dragged_tiles(&self) -> Vec<(Layer, Tile)> {
		let Gesture::Drag(drag) = &self.gesture else {
			return Vec::new();
		};
		let (dx, dy) = drag.offset;
		let tiles_of = |part: &ConduitPart| -> Vec<(Layer, Tile)> {
			match *part {
				ConduitPart::Line(id) => self
					.scene
					.conduit(id)
					.map(|run| run.tiles.iter().map(|&tile| (run.layer, tile)).collect())
					.unwrap_or_default(),
				ConduitPart::Tile(id, tile) => self
					.scene
					.conduit(id)
					.map(|run| vec![(run.layer, tile)])
					.unwrap_or_default(),
			}
		};
		drag.parts
			.iter()
			.flat_map(tiles_of)
			.map(|(layer, tile)| (layer, tile.shifted(dx, dy)))
			.collect()
	}

	/// The single tiles of runs that are selected.
	pub fn selected_tiles(&self) -> impl Iterator<Item = Tile> + '_ {
		self.selection.segments().map(|(_, tile)| tile)
	}

	fn clip_shown(&self, clip: &Clip) -> Vec<Shown> {
		clip.facilities
			.iter()
			.filter_map(|facility| {
				let def = self.catalog().building(&facility.building)?;
				let rect = Placement {
					def,
					at: facility.at,
					rotation: facility.rotation,
				}
				.footprint();
				Some(Shown {
					rect,
					building: facility.building.clone(),
					rotation: facility.rotation,
				})
			})
			.collect()
	}
}
