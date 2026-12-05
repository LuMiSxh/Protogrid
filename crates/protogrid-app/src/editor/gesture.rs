// SPDX-License-Identifier: MPL-2.0
//! The input side: turning toolkit-free events into gestures, and gestures into session ops.

use super::*;

impl Editor {
	pub fn handle(&mut self, event: Event) -> Effect {
		self.dispatch(event)
	}

	fn dispatch(&mut self, event: Event) -> Effect {
		match event {
			Event::Resize(size) => self.resize(size),
			Event::Move { at } => self.pointer_move(at),
			Event::Press {
				at,
				button,
				mods,
				time,
			} => self.press(at, button, mods, time),
			Event::Release { cancelled } => self.release(cancelled),
			Event::Wheel {
				at,
				delta,
				precise,
				zoom,
			} => self.wheel(at, delta, precise, zoom),
			Event::Magnify { at, delta } => self.zoom((1.0 + delta).max(0.01), at),
			Event::Key { key: Key::Space, .. } => self.hold_space(true),
			Event::Key { key, mods } => self
				.keymap
				.command(key, mods)
				.map_or(Effect::Ignored, |c| self.command(c)),
			Event::KeyUp(Key::Space) | Event::FocusLost => self.hold_space(false),
			Event::PointerCovered => self.cover_pointer(),
			Event::KeyUp(_) => Effect::Ignored,
			Event::Command(command) => self.command(command),
		}
	}

	/// A right-click without a drag. Returns whether a context menu should open, after selecting
	/// the facility or conduit under the cursor when it is not selected yet; an armed tool is cancelled instead.
	/// While a belt or pipe is being drawn it pins the path instead and opens no menu.
	pub fn secondary_click(&mut self, at: [f32; 2]) -> bool {
		if self.pin_run() {
			return false;
		}
		if !matches!(self.tool, Tool::None) {
			self.tool = Tool::None;
			self.refresh_ghost();
			return false;
		}
		let under = self
			.scene
			.note_at(self.camera.to_world(at))
			.map(Item::Comment)
			.or_else(|| self.facility_at(self.tile_under(at)).map(Item::Facility))
			.or_else(|| self.conduit_at(self.tile_under(at)).map(Item::Conduit));
		if let Some(item) = under.filter(|&item| !self.selection.contains(item)) {
			self.selection.apply(&[item], SelectMode::Replace);
		}
		true
	}

	fn resize(&mut self, size: [f32; 2]) -> Effect {
		if self.viewport == size {
			return Effect::Unchanged;
		}
		self.viewport = size;
		Effect::Redraw
	}

	fn hold_space(&mut self, down: bool) -> Effect {
		if self.space == down {
			return Effect::Unchanged;
		}
		self.space = down;
		Effect::Redraw
	}

	/// Drops the hover tile and what hangs on it, such as the ghost, while the pointer is over an overlay.
	fn cover_pointer(&mut self) -> Effect {
		if !matches!(self.gesture, Gesture::Idle) || self.hover.take().is_none() {
			return Effect::Unchanged;
		}
		self.refresh_ghost();
		Effect::Redraw
	}

	pub(super) fn tile_under(&self, at: [f32; 2]) -> Tile {
		tile_at(self.camera.to_world(at))
	}

	fn pointer_move(&mut self, at: [f32; 2]) -> Effect {
		self.pointer = at;
		if let Gesture::Pan { anchor, from } = self.gesture {
			self.camera = from.panned([at[0] - anchor[0], at[1] - anchor[1]]);
			return Effect::Pan;
		}
		let tile = self.tile_under(at);
		let mut changed = self.hover.replace(tile) != Some(tile);
		let world = self.camera.to_world(at);
		match &mut self.gesture {
			Gesture::Box { to, .. } => {
				*to = world;
				changed = true;
			}
			Gesture::Conduit { .. } | Gesture::Pair { .. } => changed = true,
			Gesture::Focus { to, .. } => {
				changed |= std::mem::replace(to, tile) != tile;
			}
			Gesture::Drag(drag) => {
				let offset = drag.offset_to(tile);
				changed |= std::mem::replace(&mut drag.offset, offset) != offset;
			}
			Gesture::Note { press, offset, .. } => {
				let moved = (tile.x - press.x, tile.y - press.y);
				changed |= std::mem::replace(offset, moved) != moved;
			}
			Gesture::Idle | Gesture::Pan { .. } => {}
		}
		if !changed {
			return Effect::Unchanged;
		}
		self.refresh_ghost();
		Effect::Redraw
	}

	fn press(&mut self, at: [f32; 2], button: Button, mods: Mods, time: Duration) -> Effect {
		self.pointer = at;
		if button == Button::Secondary && self.pin_run() {
			return Effect::Redraw;
		}
		if button != Button::Primary || self.space {
			// A running box or drag keeps the gesture; the extra button does nothing.
			if !matches!(self.gesture, Gesture::Idle) {
				return Effect::Unchanged;
			}
			self.gesture = Gesture::Pan {
				anchor: at,
				from: self.camera,
			};
			return Effect::Redraw;
		}
		self.error = None;
		let tile = self.tile_under(at);
		self.hover = Some(tile);
		let double = self.note_press(tile, time);
		let reach = if double || mods.cmd || mods.ctrl {
			Reach::Line
		} else {
			Reach::Tile
		};
		let world = self.camera.to_world(at);
		if matches!(self.tool, Tool::Place { .. } | Tool::Paste { .. }) {
			self.commit_tool(mods);
		} else if matches!(self.tool, Tool::Comment) {
			self.place_comment(tile, world);
		} else if matches!(self.tool, Tool::Pair) {
			self.begin_pair(tile);
		} else if let Tool::Draw(layer) = self.tool {
			self.begin_draw(world, layer, tile);
		} else if matches!(self.tool, Tool::Focus) {
			self.gesture = Gesture::Focus { from: tile, to: tile };
		} else if let Some(id) = self.scene.note_at(world) {
			self.begin_note(id, tile, mods);
		} else if let Some(from) = self.port_at(world, PORT_GRAB, Flow::Output) {
			self.begin_conduit(from);
		} else {
			let part = self.conduit_part_at(tile, reach);
			// A stacked tile shows its conduit on top: one click takes that, a double click the
			// facility beneath it.
			let facility = (double || part.is_none())
				.then(|| self.facility_at(tile))
				.flatten();
			if let Some(id) = facility {
				self.begin_drag(id, tile, mods);
			} else if !double && !mods.shift && !mods.alt && part.is_some_and(|part| self.is_selected(part)) {
				self.begin_conduit_drag(tile);
			} else {
				self.gesture = Gesture::Box {
					from: world,
					to: world,
					mode: SelectMode::from_mods(mods),
					clicked: part,
				};
			}
		}
		Effect::Redraw
	}

	/// Records a primary press on `tile` at `time` and returns whether it completes a double click: the
	/// press before was on the same tile within [`DOUBLE_CLICK`]. A double click does not start another.
	fn note_press(&mut self, tile: Tile, time: Duration) -> bool {
		let double = self
			.last_press
			.is_some_and(|(last, on)| on == tile && time.saturating_sub(last) <= DOUBLE_CLICK);
		self.last_press = (!double).then_some((time, tile));
		double
	}

	/// The run tile under `tile`, or its whole run when `reach` is the line.
	fn conduit_part_at(&self, tile: Tile, reach: Reach) -> Option<ConduitPart> {
		let id = self.conduit_at(tile)?;
		Some(match reach {
			Reach::Line => ConduitPart::Line(id),
			Reach::Tile => ConduitPart::Tile(id, tile),
		})
	}

	fn is_selected(&self, part: ConduitPart) -> bool {
		self.selection.contains(part_item(part))
			|| matches!(part, ConduitPart::Tile(id, _) if self.selection.contains(Item::Conduit(id)))
	}

	fn commit_tool(&mut self, mods: Mods) {
		let Some(pending) = self.pending() else {
			return;
		};
		if let Some(outcome) = self.apply(pending.op) {
			self.show_layers_of(&outcome);
			self.selection
				.apply(&facility_items(&outcome.facilities), SelectMode::Replace);
			if !mods.shift {
				self.tool = Tool::None;
			}
			self.refresh_ghost();
		}
	}

	fn begin_drag(&mut self, id: FacilityId, press: Tile, mods: Mods) {
		let was_selected = self.selection.contains(Item::Facility(id));
		if !was_selected {
			let mode = if mods.shift && !mods.alt {
				SelectMode::Add
			} else {
				SelectMode::Replace
			};
			self.selection.apply(&[Item::Facility(id)], mode);
		}
		self.gesture = Gesture::Drag(Drag {
			ids: self.selection.ids(),
			parts: self.selection.parts(),
			press,
			offset: (0, 0),
			duplicate: mods.alt,
			turns: 0,
			collapse_to: (was_selected && !mods.shift && !mods.alt).then_some(id),
		});
	}

	/// Starts moving the selection by a plain press on a run or run tile that is already part of it.
	fn begin_conduit_drag(&mut self, press: Tile) {
		self.gesture = Gesture::Drag(Drag {
			ids: self.selection.ids(),
			parts: self.selection.parts(),
			press,
			offset: (0, 0),
			duplicate: false,
			turns: 0,
			collapse_to: None,
		});
	}

	fn release(&mut self, cancelled: bool) -> Effect {
		match std::mem::replace(&mut self.gesture, Gesture::Idle) {
			Gesture::Idle => return Effect::Unchanged,
			Gesture::Pan { .. } => self.hover = Some(self.tile_under(self.pointer)),
			Gesture::Box {
				from,
				to,
				mode,
				clicked,
			} if !cancelled => self.finish_box(from, to, mode, clicked),
			Gesture::Drag(drag) if !cancelled => self.finish_drag(&drag),
			Gesture::Conduit {
				stroke,
				layer,
				pinned,
			} if !cancelled => {
				self.finish_conduit(stroke, layer, &pinned);
			}
			Gesture::Note {
				id,
				offset,
				was_selected,
				..
			} if !cancelled => self.finish_note(id, offset, was_selected),
			Gesture::Pair {
				source,
				role,
				targets,
			} if !cancelled => self.finish_pair(source, role, &targets),
			Gesture::Focus { from, to } if !cancelled => self.finish_focus(from, to),
			Gesture::Box { .. }
			| Gesture::Drag(_)
			| Gesture::Conduit { .. }
			| Gesture::Note { .. }
			| Gesture::Pair { .. }
			| Gesture::Focus { .. } => {}
		}
		self.refresh_ghost();
		Effect::Redraw
	}

	fn finish_box(&mut self, from: [f32; 2], to: [f32; 2], mode: SelectMode, clicked: Option<ConduitPart>) {
		let span = (to[0] - from[0]).abs().max((to[1] - from[1]).abs()) * self.camera.scale;
		let items: Vec<Item> = if span < BOX_MIN {
			clicked.map(part_item).into_iter().collect()
		} else {
			self.box_items(spanning(from, to))
		};
		self.selection.apply(&items, mode);
	}

	/// The facilities, conduit tiles and comments a box over `rect` takes.
	fn box_items(&self, rect: WorldRect) -> Vec<Item> {
		let facilities = (self.scene.in_rect(rect).into_iter())
			.filter(|&id| self.is_visible(id))
			.map(Item::Facility);
		let conduits = (self.scene.tiles_in(rect).into_iter())
			.filter(|&(id, _)| {
				self.scene
					.conduit(id)
					.is_some_and(|run| self.shows(run.layer.into()))
			})
			.map(|(id, tile)| Item::Segment(id, tile));
		let notes = self.scene.notes_in(rect).into_iter().map(Item::Comment);
		facilities.chain(conduits).chain(notes).collect()
	}

	fn finish_drag(&mut self, drag: &Drag) {
		let Some(pending) = self.drag_pending(drag) else {
			if let Some(id) = drag.collapse_to {
				self.selection.apply(&[Item::Facility(id)], SelectMode::Replace);
			}
			return;
		};
		let Some(outcome) = self.apply(pending.op) else {
			return;
		};
		self.show_layers_of(&outcome);
		if drag.duplicate {
			self.selection
				.apply(&facility_items(&outcome.facilities), SelectMode::Replace);
		}
		let pasted = outcome.conduits.len().saturating_sub(pending.pasted);
		let runs: Vec<Item> = outcome.conduits[pasted..]
			.iter()
			.copied()
			.map(Item::Conduit)
			.collect();
		self.selection.apply(&runs, SelectMode::Add);
	}

	/// Notched wheels and Ctrl/Cmd+wheel zoom about the cursor; a precise wheel pans.
	fn wheel(&mut self, at: [f32; 2], delta: [f32; 2], precise: bool, zoom: bool) -> Effect {
		if zoom || !precise {
			return self.zoom((-delta[1] * WHEEL_ZOOM).exp(), at);
		}
		self.camera = self.camera.panned(delta);
		if matches!(self.tool, Tool::None) && matches!(self.gesture, Gesture::Idle | Gesture::Pan { .. }) {
			return Effect::Pan;
		}
		self.pointer = at;
		self.follow_pointer();
		Effect::Redraw
	}

	/// Moves the zoom goal by `factor` about `at`; [`Editor::advance`] eases the camera there.
	fn zoom(&mut self, factor: f32, at: [f32; 2]) -> Effect {
		let from = self.zoom.map_or(self.camera.scale, |goal| goal.scale);
		self.zoom = Some(ZoomGoal {
			scale: (from * factor).clamp(Camera::MIN_SCALE, Camera::MAX_SCALE),
			at,
		});
		self.pointer = at;
		Effect::Pan
	}

	/// Eases the camera `dt` seconds towards the zoom goal: `Pan` while it moves, `Redraw` when it
	/// lands, which is when everything that depends on the scale is rebuilt.
	pub fn advance(&mut self, dt: f32) -> Effect {
		let Some(goal) = self.zoom else {
			return Effect::Ignored;
		};
		let (camera, arrived) = self.camera.eased_to(goal, dt);
		self.camera = camera;
		if arrived {
			self.zoom = None;
			self.follow_pointer();
			return Effect::Redraw;
		}
		Effect::Pan
	}

	/// Re-derives everything that hangs off the pointer after the camera moved under it, so a
	/// release commits what the ghost or box shows.
	fn follow_pointer(&mut self) {
		let tile = self.tile_under(self.pointer);
		self.hover = Some(tile);
		let world = self.camera.to_world(self.pointer);
		match &mut self.gesture {
			Gesture::Box { to, .. } => *to = world,
			Gesture::Drag(drag) => drag.offset = drag.offset_to(tile),
			Gesture::Note { press, offset, .. } => *offset = (tile.x - press.x, tile.y - press.y),
			Gesture::Focus { to, .. } => *to = tile,
			Gesture::Idle | Gesture::Pan { .. } | Gesture::Conduit { .. } | Gesture::Pair { .. } => {}
		}
		self.refresh_ghost();
	}

	/// Frames the facilities and conduits `placed` names; what is already gone from the sheet is skipped.
	pub(super) fn frame(&mut self, placed: &[Outcome]) {
		let scene = &self.scene;
		let facilities = placed
			.iter()
			.flat_map(|o| &o.facilities)
			.filter_map(|&id| scene.get(id));
		let conduits = placed
			.iter()
			.flat_map(|o| &o.conduits)
			.filter_map(|&id| scene.conduit(id));
		let spots = facilities
			.map(|placed| rect_world(placed.rect))
			.chain(conduits.flat_map(|run| run.points.iter().map(|&[x, y]| [x, y, 0.0, 0.0])));
		if let Some(target) = camera::bounds(spots) {
			self.zoom = None;
			self.camera = Camera::framing(target, self.viewport, FOLLOW_MARGIN, FOLLOW_MAX_SCALE);
		}
	}

	/// Normalizes the focus drag inside the sheet and hands it to the session; a click clears it.
	fn finish_focus(&mut self, from: Tile, to: Tile) {
		if from == to {
			self.clear_focus_area();
			return;
		}
		let bounds = self.sheet_bounds();
		let max = Tile::new(
			(bounds.min.x + bounds.w - 1).max(bounds.min.x),
			(bounds.min.y + bounds.h - 1).max(bounds.min.y),
		);
		let clamp = |tile: Tile| {
			Tile::new(
				tile.x.clamp(bounds.min.x, max.x),
				tile.y.clamp(bounds.min.y, max.y),
			)
		};
		let (from, to) = (clamp(from), clamp(to));
		let x0 = from.x.min(to.x);
		let y0 = from.y.min(to.y);
		let x1 = from.x.max(to.x);
		let y1 = from.y.max(to.y);
		self.set_focus_area(Rect {
			min: Tile::new(x0, y0),
			w: x1 - x0 + 1,
			h: y1 - y0 + 1,
		});
	}

	/// Frames everything on the sheet, or the whole sheet while it is empty.
	pub(super) fn fit_content(&mut self) {
		let scene = &self.scene;
		let spots = scene
			.facilities()
			.iter()
			.map(|placed| rect_world(placed.rect))
			.chain(
				scene
					.conduits()
					.iter()
					.flat_map(|run| run.points.iter().map(|&[x, y]| [x, y, 0.0, 0.0])),
			);
		self.zoom = None;
		self.camera = match camera::bounds(spots) {
			Some(target) => Camera::framing(target, self.viewport, FOLLOW_MARGIN, FOLLOW_MAX_SCALE),
			None => Camera::fitted_to(self.sheet_world(), self.viewport),
		};
	}
}
