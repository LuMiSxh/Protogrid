// SPDX-License-Identifier: MPL-2.0
//! Commands and the blueprint changes behind them, including undo, history and rebuilds.

use super::*;

impl Editor {
	/// Takes in edits an agent made through the shared session: rebuilds what the editor derives
	/// from the blueprint, drops what no longer exists and shows the layers of what `placed` created.
	pub fn follow_agent(&mut self, placed: &[Outcome]) {
		self.changed();
		for outcome in placed {
			self.show_layers_of(outcome);
		}
		if self.follow {
			self.frame(placed);
		}
	}

	/// Shows `session` (a whole new blueprint) with `sheet` as its sheet. Nothing in it can be undone
	/// back to the old one, so the history restarts, and so does a running tick simulation: the ids are
	/// unrelated, and its state would be meaningless on the new blueprint.
	pub fn replace_session(&mut self, session: Session, sheet: SheetId) {
		self.shared.replace(session);
		self.sheet = sheet;
		self.comment = None;
		self.selection = Selection::default();
		self.gesture = Gesture::Idle;
		self.changed();
		self.zoom = None;
		self.camera = Camera::fitted_to(self.sheet_world(), self.viewport);
		if self.ticks.is_some() {
			self.command(Command::TickReset);
		}
	}

	/// Shows `sheet` on the canvas. The selection and a running gesture belong to the sheet they were
	/// made on, so both are dropped.
	pub fn select_sheet(&mut self, sheet: SheetId) {
		self.sheet = sheet;
		self.comment = None;
		self.selection = Selection::default();
		self.gesture = Gesture::Idle;
		self.changed();
		self.zoom = None;
		self.camera = Camera::fitted_to(self.sheet_world(), self.viewport);
	}

	/// Adds an empty sheet named by its count, sized like a new blueprint's, and shows it.
	pub fn add_sheet(&mut self) {
		let name = format!("Sheet {}", self.session().blueprint().sheets().len() + 1);
		let side = u16::try_from(DEFAULT_GRID).unwrap_or(u16::MAX);
		let Some(outcome) = self.apply(Op::AddSheet {
			name,
			w: side,
			h: side,
			margin: None,
		}) else {
			return;
		};
		if let Some(&sheet) = outcome.sheets.first() {
			self.select_sheet(sheet);
		}
	}

	/// Renames `sheet`; the status bar names what the core refuses.
	pub fn rename_sheet(&mut self, sheet: SheetId, name: String) {
		self.apply(Op::RenameSheet { sheet, name });
	}

	/// Removes `sheet` with what it holds; the core refuses the last sheet, and the status bar says so.
	pub fn remove_sheet(&mut self, sheet: SheetId) {
		self.apply(Op::RemoveSheet { sheet });
	}

	/// Whether the current sheet may read and write its own depot pool.
	pub fn set_sheet_depot(&mut self, enabled: bool) {
		self.apply(Op::SetSheetDepot {
			sheet: self.sheet,
			enabled,
		});
	}

	/// Sets the external supply of `item` per minute; `None` restores its default.
	pub fn set_supply(&mut self, item: ItemId, rate: Option<f64>) {
		self.apply(Op::SetSupply { item, rate });
	}

	/// Sets how a Protocol Stash handles its contents.
	pub fn set_storage_mode(&mut self, facility: FacilityId, mode: StorageMode) {
		self.apply(Op::SetStorageMode { facility, mode });
	}

	/// Sets or clears the item one output port of a Depot Store or Unloader delivers.
	pub fn set_port_item(&mut self, facility: FacilityId, port: usize, item: Option<ItemId>) {
		self.apply(Op::SetPortItem { facility, port, item });
	}

	/// Sets what a machine holds when a fresh run starts; a new prime starts the run over.
	pub fn set_prime(&mut self, facility: FacilityId, prime: Option<protogrid_core::sim::Prime>) {
		if self.apply(Op::SetPrime { facility, prime }).is_some() {
			self.command(Command::TickReset);
		}
	}

	pub(super) fn command(&mut self, command: Command) -> Effect {
		match command {
			Command::Undo => self.step_history(Session::undo),
			Command::Redo => self.step_history(Session::redo),
			Command::Copy => {
				self.copy_selection();
			}
			Command::Cut => {
				if self.copy_selection() {
					self.delete_selection();
				}
			}
			Command::Paste => self.arm_paste(),
			Command::Duplicate => {
				if let Some(clip) = self.selection_clip() {
					self.arm(Tool::Paste { clip, turns: 0 });
				}
			}
			Command::SelectAll => {
				let ids: Vec<FacilityId> = self.scene.facilities().iter().map(|f| f.id).collect();
				self.selection.apply(&facility_items(&ids), SelectMode::Replace);
			}
			Command::Delete => self.delete_selection(),
			Command::Rotate => self.rotate(),
			Command::Cancel => self.cancel(),
			Command::Pipette => self.pipette(),
			Command::Toggle(overlay) => {
				if !self.shown.remove(&overlay) {
					self.shown.insert(overlay);
				}
			}
			Command::Reveal { facilities, tile } => self.reveal(&facilities, tile),
			Command::ToggleFollow => self.follow = !self.follow,
			Command::ResetView => {
				self.zoom = None;
				self.camera = Camera::fitted_to(self.sheet_world(), self.viewport);
			}
			Command::FitContent => self.fit_content(),
			Command::OpenRecipePicker => self.picker = Some(Picker::Recipe { extra: false }),
			Command::OpenExtraRecipePicker => self.picker = Some(Picker::Recipe { extra: true }),
			Command::AddRecipe { facility, recipe } => {
				self.picker = None;
				let recipes = self
					.session()
					.blueprint()
					.facility(facility)
					.map(|(_, placed)| {
						let mut recipes: Vec<RecipeId> = placed.recipes().cloned().collect();
						if !recipes.contains(&recipe) {
							recipes.push(recipe.clone());
						}
						recipes
					})
					.unwrap_or_else(|| vec![recipe]);
				self.apply(Op::SetRecipes { facility, recipes });
			}
			Command::OpenItemPicker => {
				if let Some(facility) = self.single_facility() {
					self.picker = Some(Picker::Item { facility });
				}
			}
			Command::OpenPortItemPicker { facility, port } => {
				self.picker = Some(Picker::PortItem { facility, port });
			}
			Command::OpenPrimePicker { facility } => {
				self.picker = Some(Picker::Prime { facility });
			}
			Command::OpenEnvironmentPicker { facility } => {
				self.picker = Some(Picker::Environment { facility });
			}
			Command::OpenFormationPicker { facility, slot } => {
				self.picker = Some(Picker::Formation { facility, slot });
			}
			Command::SetFormationKind { facility, slot, kind } => {
				self.picker = None;
				self.apply(Op::SetFormationKind { facility, slot, kind });
			}
			Command::ChoosePickerItem { item } => self.choose_picker_item(item),
			Command::ToggleSimulate => {
				self.ticks = match self.ticks {
					Some(_) => None,
					None => Some(TickRun::new(self.tick_sim_now())),
				};
			}
			Command::TickPlay => {
				if let Some(run) = &mut self.ticks {
					run.toggle_playing();
				}
			}
			Command::TickStep(ticks) => {
				if let Some(run) = &mut self.ticks {
					run.run(ticks);
				}
			}
			Command::TickSkip(ticks) => {
				if let Some(run) = &mut self.ticks {
					run.start_skip(ticks);
				}
			}
			Command::TickSkipCancel => {
				if let Some(run) = &mut self.ticks {
					run.cancel_skip();
				}
			}
			Command::TickSpeed(speed) => {
				if let Some(run) = &mut self.ticks {
					run.set_speed(speed);
				}
			}
			Command::TickFaster => {
				if let Some(run) = &mut self.ticks {
					run.set_speed(run.speed().next());
				}
			}
			Command::TickSlower => {
				if let Some(run) = &mut self.ticks {
					run.set_speed(run.speed().previous());
				}
			}
			Command::TickSetSeed(seed) => {
				self.tick_seed = seed;
				self.command(Command::TickReset);
			}
			Command::TickReset => {
				if self.ticks.is_some() {
					let sim = self.tick_sim_now();
					if let Some(run) = &mut self.ticks {
						run.reset(sim);
					}
				}
			}
			Command::SetSourceRate { facility, rate } => {
				self.apply(Op::SetSourceRate { facility, rate });
			}
			Command::SetRecipe { facility, recipe } => {
				self.picker = None;
				self.apply(Op::SetRecipe { facility, recipe });
			}
			Command::SetStorageMode { facility, mode } => self.set_storage_mode(facility, mode),
			Command::SetVariant { facility, building } => {
				self.apply(Op::SetVariant { facility, building });
			}
			Command::Configure { facility, settings } => {
				self.picker = None;
				self.apply(Op::Configure { facility, settings });
			}
			Command::New
			| Command::Open
			| Command::Save
			| Command::SaveAs
			| Command::Settings
			| Command::TogglePanel(_) => {
				return Effect::Ignored;
			}
			Command::ArmSlot(slot) => match palette::hotkey_building(slot) {
				Some(building) => return self.command(Command::Arm(building)),
				None => return Effect::Ignored,
			},
			Command::Arm(building) => self.arm(Tool::Place {
				building,
				rotation: Rotation::Deg0,
				recipe: None,
			}),
			Command::ArmComment => self.arm(Tool::Comment),
			Command::ArmFocus => self.arm_focus(),
			Command::ClearFocus => self.clear_focus(),
			Command::ArmPair => {
				self.shown.insert(Overlay::Underground);
				self.arm(Tool::Pair);
			}
			Command::ArmDraw(layer) => {
				self.medium = layer;
				self.arm(Tool::Draw(layer));
			}
			Command::SetMedium(layer) => self.medium = layer,
			Command::EditComment => self.edit_selected_comment(),
		}
		Effect::Redraw
	}

	/// Applies the item the open picker chose: a control/source item, a primed start or a simulated
	/// environment. A primed start or environment resets the run, as both are start settings.
	fn choose_picker_item(&mut self, item: Option<ItemId>) {
		match self.picker.take() {
			Some(Picker::Item { facility }) => {
				let settings = self
					.shared
					.lock()
					.blueprint()
					.facility(facility)
					.map(|(_, placed)| Settings {
						item: item.clone(),
						..placed.settings.clone()
					});
				if let Some(settings) = settings {
					self.apply(Op::Configure { facility, settings });
				}
			}
			Some(Picker::PortItem { facility, port }) => {
				self.set_port_item(facility, port, item);
			}
			Some(Picker::Prime { facility }) => {
				let prime = item.map(|item| protogrid_core::sim::Prime {
					item,
					count: protogrid_core::sim::STACK_SIZE / 2,
				});
				if self.apply(Op::SetPrime { facility, prime }).is_some() {
					self.command(Command::TickReset);
				}
			}
			Some(Picker::Environment { facility }) => {
				let settings = self
					.shared
					.lock()
					.blueprint()
					.facility(facility)
					.map(|(_, placed)| Settings {
						environment: item.clone(),
						..placed.settings.clone()
					});
				if let Some(settings) = settings
					&& self.apply(Op::Configure { facility, settings }).is_some()
				{
					self.command(Command::TickReset);
				}
			}
			Some(Picker::Recipe { .. }) | Some(Picker::Formation { .. }) | None => {}
		}
	}

	/// Arms the place tool with the facility under the pointer, and its recipe when one is set.
	fn pipette(&mut self) {
		let Some(placed) = self.hovered_facility().and_then(|id| self.scene.get(id)) else {
			return;
		};
		self.arm(Tool::Place {
			building: BuildingId(placed.building.clone()),
			rotation: Rotation::Deg0,
			recipe: placed.recipe.clone(),
		});
	}

	/// Selects `ids` and centres the camera on the box around them; ids off the sheet are skipped.
	/// A warning that names no facility centres on its `tile` instead, such as a dangling end.
	fn reveal(&mut self, ids: &[FacilityId], tile: Option<Tile>) {
		let (found, shown): (Vec<FacilityId>, Vec<WorldRect>) = ids
			.iter()
			.filter_map(|&id| Some((id, rect_world(self.scene.get(id)?.rect))))
			.unzip();
		self.selection.apply(&facility_items(&found), SelectMode::Replace);
		let centre = camera::bounds(shown)
			.map(|[x, y, w, h]| [x + w / 2.0, y + h / 2.0])
			.or_else(|| tile.map(centre_of_tile));
		let Some(centre) = centre else {
			return;
		};
		self.zoom = None;
		self.camera = self.camera.centered_on(centre, self.viewport);
	}

	/// Esc backs out one level: an open comment, a running gesture, then the armed tool, then the selection.
	fn cancel(&mut self) {
		self.error = None;
		if self.comment.take().is_some() {
			self.refresh_ghost();
			return;
		}
		if matches!(self.tool, Tool::Focus) || matches!(self.gesture, Gesture::Focus { .. }) {
			self.tool = Tool::None;
			self.gesture = Gesture::Idle;
		} else {
			self.back_out();
		}
		self.refresh_ghost();
	}

	fn back_out(&mut self) {
		if !matches!(self.gesture, Gesture::Idle) {
			self.gesture = Gesture::Idle;
		} else if !matches!(self.tool, Tool::None) {
			self.tool = Tool::None;
		} else if self.picker.is_some() {
			self.picker = None;
		} else {
			self.selection.apply(&[], SelectMode::Replace);
		}
	}

	fn arm_focus(&mut self) {
		if matches!(self.tool, Tool::Focus) {
			self.tool = Tool::None;
		} else {
			self.tool = Tool::Focus;
		}
		self.refresh_ghost();
	}

	fn clear_focus(&mut self) {
		self.shared.lock().clear_focus();
		if matches!(self.tool, Tool::Focus) {
			self.tool = Tool::None;
		}
		self.refresh_ghost();
	}

	/// Sets the session's temporary focus on the current sheet; a refusal is the status error.
	pub(super) fn set_focus_area(&mut self, area: Rect) {
		if let Err(error) = self.shared.lock().set_focus(self.sheet, area) {
			self.error = Some(error.info());
		}
	}

	/// Clears the temporary focus without touching the blueprint or its history.
	pub(super) fn clear_focus_area(&mut self) {
		self.shared.lock().clear_focus();
	}

	/// Resizes the current sheet; a refusal leaves it as it was and reports why.
	pub fn resize_sheet(&mut self, w: u16, h: u16, margin: u16) -> Result<(), ErrorInfo> {
		let called = self.shared.lock().call(
			Origin::User,
			Op::ResizeSheet {
				sheet: self.sheet,
				w,
				h,
				margin,
			},
		);
		match called {
			Ok(_) => {
				self.clear_focus_area();
				self.changed();
				Ok(())
			}
			Err(error) => {
				let info = error.info();
				self.error = Some(info.clone());
				Err(info)
			}
		}
	}

	fn step_history(&mut self, step: fn(&mut Session) -> Result<(), Error>) {
		let stepped = step(&mut self.shared.lock());
		match stepped {
			Ok(()) => self.changed(),
			Err(error) => self.error = Some(error.info()),
		}
	}

	/// Disconnects the selected conduits, removes the selected comments and deletes the selected facilities as one undo step. The
	/// conduits go first: deleting a facility also removes the conduits attached to it, and a
	/// disconnect of one of those would then fail.
	fn delete_selection(&mut self) {
		let mut ops = removal_ops(&self.selection.parts());
		ops.extend(
			self.selection
				.comments()
				.map(|comment| Op::RemoveComment { comment }),
		);
		let facilities = self.selection.ids();
		if !facilities.is_empty() {
			ops.push(Op::Delete {
				facilities,
				conduits: Vec::new(),
			});
		}
		if let Some(op) = batch(ops) {
			self.apply(op);
		}
	}

	/// Turns the ghost's building, or each selected facility, a quarter turn clockwise.
	fn rotate(&mut self) {
		if let Gesture::Drag(drag) = &mut self.gesture {
			// A copy being dropped keeps the rotation it was copied with.
			if !drag.duplicate {
				drag.turns = (drag.turns + 1) % 4;
			}
			self.refresh_ghost();
			return;
		}
		if let Tool::Paste { turns, .. } = &mut self.tool {
			*turns = turns.wrapping_add(1) % 4;
			self.refresh_ghost();
			return;
		}
		if let Tool::Place { rotation, .. } = &mut self.tool {
			*rotation = turned(*rotation, 1);
			self.refresh_ghost();
			return;
		}
		let ops: Vec<Op> = {
			let session = self.shared.lock();
			let blueprint = session.blueprint();
			self.selection
				.iter()
				.filter_map(|id| {
					let (_, facility) = blueprint.facility(id)?;
					Some(Op::Rotate {
						facility: id,
						rotation: turned(facility.rotation, 1),
					})
				})
				.collect()
		};
		if let Some(op) = batch(ops) {
			self.apply(op);
		}
	}

	/// Turns on the layer of every facility and conduit an op placed, so the result is never hidden.
	pub(super) fn show_layers_of(&mut self, outcome: &Outcome) {
		let facilities = outcome
			.facilities
			.iter()
			.filter_map(|&id| self.scene.get(id))
			.map(layer_of);
		let conduits = outcome
			.conduits
			.iter()
			.filter_map(|&id| self.scene.conduit(id))
			.map(|run| Overlay::from(run.layer));
		let layers: Vec<Overlay> = facilities.chain(conduits).collect();
		self.shown.extend(layers);
	}

	/// Calls the session; a rejection becomes the status error and leaves everything as it was.
	pub(super) fn apply(&mut self, op: Op) -> Option<Outcome> {
		let called = self.shared.lock().call(Origin::User, op);
		match called {
			Ok(outcome) => {
				self.changed();
				if !outcome.facilities.is_empty() {
					self.mark_connections(&outcome.facilities);
				}
				Some(outcome)
			}
			Err(error) => {
				self.error = Some(error.info());
				None
			}
		}
	}

	/// Shows the first sheet when the current one is gone, which an agent or a removal can cause.
	fn fall_back_to_first_sheet(&mut self) {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		if blueprint.sheet(self.sheet).is_none() {
			self.sheet = blueprint.sheets().keys().next().copied().unwrap_or(self.sheet);
		}
	}

	fn changed(&mut self) {
		self.revision += 1;
		self.fall_back_to_first_sheet();
		// Ids captured by a running box or drag may be gone or moved.
		if !matches!(self.gesture, Gesture::Idle | Gesture::Pan { .. }) {
			self.gesture = Gesture::Idle;
		}
		let (scene, error) = {
			let session = self.shared.lock();
			(
				Rc::new(Scene::build(session.blueprint(), &self.catalog, self.sheet)),
				session.validation_error().map(|error| error.info()),
			)
		};
		self.scene = scene;
		self.error = error;
		let scene = Rc::clone(&self.scene);
		self.selection.retain(|item| match item {
			Item::Facility(id) => scene.get(id).is_some(),
			Item::Conduit(id) => scene.conduit(id).is_some(),
			Item::Segment(id, tile) => scene.conduit(id).is_some_and(|run| run.tiles.contains(&tile)),
			Item::Comment(id) => scene.note(id).is_some(),
		});
		self.comment = self
			.comment
			.filter(|target| !matches!(target, CommentTarget::Existing(id) if scene.note(*id).is_none()));
		if self.ticks.is_some() {
			let session = self.shared.lock();
			let blueprint = session.blueprint();
			let scenario = blueprint.scenario();
			if let Some(run) = &mut self.ticks {
				run.update(blueprint, &self.catalog, scenario);
			}
		}
		self.refresh_ghost();
	}

	/// Recomputes the ghost and the conduit preview, which follow the gesture and the pointer.
	pub(super) fn refresh_ghost(&mut self) {
		match self.conduit_preview() {
			Some((preview, points)) => {
				self.preview = Some(preview);
				self.preview_points = points;
			}
			None => {
				self.preview = None;
				self.preview_points.clear();
			}
		}
		self.pair = self.pair_preview();
		self.ghost = self.pending().map(|pending| Ghost {
			valid: self.shared.lock().check(&pending.op).is_ok(),
			shown: pending.shown,
			conduits: pending.conduits,
			connections: pending.connections,
		});
	}
}

fn centre_of_tile(tile: Tile) -> [f32; 2] {
	let [x, y, w, h] = camera::tile_rect(tile);
	[x + w / 2.0, y + h / 2.0]
}
