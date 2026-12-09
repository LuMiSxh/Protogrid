// SPDX-License-Identifier: MPL-2.0
//! Read-only views of the editor: what the canvas, controls and status line ask it for.

use super::*;

impl Editor {
	/// The editor with `keymap` in place of the defaults; `notices` (what the settings could not
	/// apply) show in the status bar until the first click.
	pub fn configured(mut self, keymap: Keymap, notices: &[String]) -> Editor {
		self.keymap = keymap;
		if !notices.is_empty() {
			self.error = Some(
				ErrorInfo::new("Settings", notices.join("; "))
					.with_hint("Check settings.toml and fix the listed keys."),
			);
		}
		self
	}

	/// An editor over `shared` (a session on an empty catalog) that only shows why it could not
	/// start.
	pub fn failed(error: &StartError, shared: SharedSession, viewport: [f32; 2]) -> Editor {
		let mut editor = Editor::new(shared, SheetId(0), viewport);
		editor.error = Some(
			ErrorInfo::new("Startup", format!("Could not start: {error}"))
				.with_hint("Check the catalog and the data files."),
		);
		editor
	}

	/// The session handle the UI shares with MCP agents.
	pub fn shared(&self) -> &SharedSession {
		&self.shared
	}

	/// Whether the session has an edit to undo.
	pub fn can_undo(&self) -> bool {
		self.shared.lock().can_undo()
	}

	/// Whether the session has an undone edit to redo.
	pub fn can_redo(&self) -> bool {
		self.shared.lock().can_redo()
	}

	/// Locks the session; hold the guard for one call and drop it before touching the editor again.
	pub fn session(&self) -> MutexGuard<'_, Session> {
		self.shared.lock()
	}

	pub fn catalog(&self) -> &Catalog {
		&self.catalog
	}

	/// Whether the camera moves to the agent's edits.
	pub fn following(&self) -> bool {
		self.follow
	}

	/// The sheet the canvas shows.
	pub fn sheet(&self) -> SheetId {
		self.sheet
	}

	/// The command the keymap binds to a chord, for the shell to act on before the editor sees the key.
	pub fn command_for(&self, key: Key, mods: Mods) -> Option<Command> {
		self.keymap.command(key, mods)
	}

	/// The first chord bound to `command`, spelled for a label.
	pub fn chord_label(&self, command: &Command) -> Option<String> {
		self.keymap.chord_label(command)
	}

	pub fn scene(&self) -> &Rc<Scene> {
		&self.scene
	}

	pub fn revision(&self) -> u64 {
		self.revision
	}

	pub fn camera(&self) -> Camera {
		self.camera
	}

	pub fn viewport(&self) -> [f32; 2] {
		self.viewport
	}

	pub fn hover(&self) -> Option<Tile> {
		self.hover
	}

	/// The placed facility under the pointer, when its layer is shown.
	pub fn hovered_facility(&self) -> Option<FacilityId> {
		self.facility_at(self.hover?)
	}

	/// Whether a pointer gesture is running, which hides the hover card.
	pub fn gesture_running(&self) -> bool {
		!matches!(self.gesture, Gesture::Idle)
	}

	/// Whether a tool is armed: the hover card stands aside for the ghost that follows the pointer.
	pub fn armed(&self) -> bool {
		!matches!(self.tool, Tool::None)
	}

	pub fn selection(&self) -> &Selection {
		&self.selection
	}

	pub fn sheet_id(&self) -> SheetId {
		self.sheet
	}

	pub fn shows(&self, overlay: Overlay) -> bool {
		self.shown.contains(&overlay)
	}

	pub fn keymap(&self) -> &Keymap {
		&self.keymap
	}

	/// The keymap, for the settings window to rebind and reset.
	pub fn keymap_mut(&mut self) -> &mut Keymap {
		&mut self.keymap
	}

	/// Whether the facility is on a shown layer; a hidden one cannot be picked.
	pub(super) fn is_visible(&self, id: FacilityId) -> bool {
		self.scene
			.get(id)
			.is_some_and(|placed| self.shows(layer_of(placed)))
	}

	pub(super) fn facility_at(&self, tile: Tile) -> Option<FacilityId> {
		self.scene.facility_at(tile).filter(|&id| self.is_visible(id))
	}

	/// The port under the point; where one tile side carries both flows, the one of `prefer`.
	pub(super) fn port_at(&self, world: [f32; 2], reach: f32, prefer: Flow) -> Option<PortRef> {
		let port = self
			.scene
			.port_at(world, reach)
			.filter(|port| self.is_visible(port.facility))?;
		let ports = &self.scene.get(port.facility)?.ports;
		let found = &ports[port.port];
		let same_side = |other: &PortPlacement| {
			(other.tile, other.side, other.layer) == (found.tile, found.side, found.layer)
		};
		let index = ports
			.iter()
			.position(|other| same_side(other) && other.flow == prefer)
			.unwrap_or(port.port);
		Some(PortRef { port: index, ..port })
	}

	pub(super) fn conduit_at(&self, tile: Tile) -> Option<ConduitId> {
		self.scene
			.conduits_on(tile)
			.find(|run| self.shows(run.layer.into()))
			.map(|run| run.id)
	}

	pub fn recipe_picker_open(&self) -> bool {
		matches!(self.picker, Some(Picker::Recipe { .. }))
	}

	/// Whether the recipe picker adds a cache-slot recipe rather than replacing the primary one.
	pub fn recipe_picker_extra(&self) -> bool {
		matches!(self.picker, Some(Picker::Recipe { extra: true }))
	}

	pub fn item_picker_open(&self) -> bool {
		matches!(self.picker, Some(Picker::Item { .. }))
	}

	/// The facility and output port whose delivered item the open picker sets, if any.
	pub fn port_item_picker(&self) -> Option<(FacilityId, usize)> {
		match self.picker {
			Some(Picker::PortItem { facility, port }) => Some((facility, port)),
			_ => None,
		}
	}

	/// The facility whose primed start the open picker sets, if any.
	pub fn prime_picker(&self) -> Option<FacilityId> {
		match self.picker {
			Some(Picker::Prime { facility }) => Some(facility),
			_ => None,
		}
	}

	/// The facility whose simulated environment the open picker sets, if any.
	pub fn environment_picker(&self) -> Option<FacilityId> {
		match self.picker {
			Some(Picker::Environment { facility }) => Some(facility),
			_ => None,
		}
	}

	/// The facility and slot whose array kind the open picker sets, if any.
	pub fn formation_picker(&self) -> Option<(FacilityId, u8)> {
		match self.picker {
			Some(Picker::Formation { facility, slot }) => Some((facility, slot)),
			_ => None,
		}
	}

	/// The tick simulation, while Simulate mode is on.
	pub fn ticks(&self) -> Option<&TickRun> {
		self.ticks.as_ref()
	}

	/// Plays what `elapsed` seconds owe to a playing tick simulation; true when the view must be rebuilt.
	pub fn advance_ticks(&mut self, elapsed: f64) -> bool {
		self.ticks.as_mut().is_some_and(|run| run.advance(elapsed))
	}

	/// The run seed the simulation rolls from.
	pub fn tick_seed(&self) -> u64 {
		self.tick_seed
	}

	pub(super) fn tick_sim_now(&self) -> TickSim {
		let session = self.shared.lock();
		let blueprint = session.blueprint();
		TickSim::seeded(blueprint, &self.catalog, blueprint.scenario(), self.tick_seed)
	}

	/// What the status line says about the hovered facility or conduit in Simulate mode.
	fn sim_hover(&self) -> Option<String> {
		let run = self.ticks.as_ref()?;
		self.tick_hover(run, self.hover?)
	}

	fn tick_hover(&self, run: &TickRun, tile: Tile) -> Option<String> {
		let state = run.state();
		if let Some(placed) = self.facility_at(tile).and_then(|id| self.scene.get(id)) {
			let facility = state.facilities.get(&placed.id)?;
			return Some(format!(
				"{}: {}",
				placed.name,
				sim::tick_facility_line(&self.catalog, facility, &run.measured(placed.id), &|id| {
					self.facility_name(id)
				})
			));
		}
		let conduit = self.conduit_at(tile).and_then(|id| self.scene.conduit(id))?;
		let ticks = state.conduits.get(&conduit.id)?;
		Some(sim::tick_conduit_line(
			&self.catalog,
			conduit.layer,
			ticks,
			&run.measured_conduit(conduit.id),
		))
	}

	/// The name of the building of `facility`, for a status line.
	pub fn facility_name(&self, facility: FacilityId) -> String {
		self.scene
			.get(facility)
			.map_or_else(|| "another unit".to_owned(), |placed| placed.name.clone())
	}

	/// The facility selected, when exactly one facility is selected; conduits do not count.
	pub fn single_facility(&self) -> Option<FacilityId> {
		let mut facilities = self.selection.iter();
		match (facilities.next(), facilities.next()) {
			(Some(facility), None) => Some(facility),
			_ => None,
		}
	}

	pub fn ghost(&self) -> Option<&Ghost> {
		self.ghost.as_ref()
	}

	pub fn preview(&self) -> Option<&Preview> {
		self.preview.as_ref()
	}

	/// The drafted ghost's polyline: the draft's path through tile centres, reaching into each port.
	pub fn preview_points(&self) -> &[[f32; 2]] {
		&self.preview_points
	}

	/// The link being dragged out of an underground unit, with the units it could end at.
	pub fn pair(&self) -> Option<&PairPreview> {
		self.pair.as_ref()
	}

	pub fn comment_armed(&self) -> bool {
		matches!(self.tool, Tool::Comment)
	}

	pub fn pair_armed(&self) -> bool {
		matches!(self.tool, Tool::Pair)
	}

	pub fn focus_armed(&self) -> bool {
		matches!(self.tool, Tool::Focus)
	}

	/// Whether a belt or pipe is being drawn with the Belt or Pipe tool, so a right-click pins it.
	pub fn drawing(&self) -> bool {
		matches!(
			(&self.gesture, &self.tool),
			(Gesture::Conduit { .. }, Tool::Draw(_))
		)
	}

	pub fn draw_armed(&self, layer: Layer) -> bool {
		matches!(self.tool, Tool::Draw(armed) if armed == layer)
	}

	/// Whether Route is armed on either medium.
	pub fn route_armed(&self) -> bool {
		matches!(self.tool, Tool::Draw(_))
	}

	/// The layer Route arms on next: the armed one while it is latched, else the remembered medium.
	pub fn medium(&self) -> Layer {
		match self.tool {
			Tool::Draw(layer) => layer,
			_ => self.medium,
		}
	}

	/// The armed tool as the status bar names it, with the medium it draws or places: a draw
	/// layer's colour marks a belt or pipe, and a building's name marks a placement.
	pub fn active_tool(&self) -> ActiveTool {
		match &self.tool {
			Tool::None => ActiveTool {
				name: "Select",
				medium: None,
			},
			Tool::Place { building, .. } => ActiveTool {
				name: "Place",
				medium: Some((
					self.catalog
						.building(building)
						.map_or_else(|| building.0.clone(), |def| def.name.clone()),
					None,
				)),
			},
			Tool::Paste { .. } => ActiveTool {
				name: "Paste",
				medium: None,
			},
			Tool::Comment => ActiveTool {
				name: "Comment",
				medium: None,
			},
			Tool::Pair => ActiveTool {
				name: "Pair",
				medium: None,
			},
			Tool::Focus => ActiveTool {
				name: "Focus",
				medium: None,
			},
			Tool::Draw(layer) => ActiveTool {
				name: "Route",
				medium: Some((
					match layer {
						Layer::Belt => "Belt".to_owned(),
						Layer::Pipe => "Pipe".to_owned(),
					},
					Some(*layer),
				)),
			},
		}
	}

	/// Every port to mark with an arrow: those of the selected facilities, and those of the dragged
	/// facilities where the drag would put them, which follow their ghost rather than the bodies they
	/// leave behind. A facility on a hidden layer is skipped. The flag says whether a conduit or a
	/// facing port already wires it.
	pub fn port_arrows(&self) -> Vec<(FacilityId, PortPlacement, bool)> {
		let wire = self.connected_ports();
		let dragged = self.dragged_ports();
		let moving: BTreeSet<FacilityId> = dragged.iter().map(|(id, _)| *id).collect();
		let dragged = dragged
			.into_iter()
			.map(|(facility, port)| (facility, port, false));
		let wire = &wire;
		let selected = self
			.selection
			.iter()
			.filter(|id| !moving.contains(id) && self.is_visible(*id))
			.filter_map(|id| self.scene.get(id))
			.flat_map(|placed| {
				placed.ports.iter().enumerate().map(move |(port, &placement)| {
					let port_ref = PortRef {
						facility: placed.id,
						port,
					};
					(placed.id, placement, wire.contains(&port_ref))
				})
			});
		dragged.chain(selected).collect()
	}

	/// Every port a conduit ends on or a facing port wires, so the arrows can show it connected.
	pub fn connected_ports(&self) -> BTreeSet<PortRef> {
		let session = self.shared.lock();
		let Some(sheet) = session.blueprint().sheet(self.sheet) else {
			return BTreeSet::new();
		};
		let mut ports: BTreeSet<PortRef> = sheet.conduits.values().flat_map(Conduit::ports).collect();
		ports.extend(protogrid_core::analysis::touching_ports(sheet, &self.catalog));
		ports
	}

	/// The ports of the placement or paste ghost, where a click would drop it; a drag's ports come
	/// from [`Self::port_arrows`], which already follows the pointer.
	pub fn ghost_ports(&self) -> Vec<PortPlacement> {
		if !matches!(self.gesture, Gesture::Idle)
			|| !matches!(self.tool, Tool::Place { .. } | Tool::Paste { .. })
		{
			return Vec::new();
		}
		self.ghost
			.as_ref()
			.map(|ghost| {
				ghost
					.shown
					.iter()
					.flat_map(|shown| self.shown_ports(shown))
					.collect()
			})
			.unwrap_or_default()
	}

	pub fn selected_rects(&self) -> impl Iterator<Item = Rect> + '_ {
		self.selection
			.iter()
			.filter_map(|id| self.scene.get(id).map(|placed| placed.rect))
	}

	/// The text boxes of the selected comments, in world units.
	pub fn selected_notes(&self) -> impl Iterator<Item = WorldRect> + '_ {
		self.selection
			.comments()
			.filter_map(|id| self.scene.note(id).map(|note| note.rect))
	}

	/// The routed runs of the selected conduits, which the overlay highlights.
	pub fn selected_conduits(&self) -> impl Iterator<Item = &Run> + '_ {
		self.selection.conduits().filter_map(|id| self.scene.conduit(id))
	}

	/// The selection box in world units, while one is being dragged.
	pub fn box_rect(&self) -> Option<WorldRect> {
		match self.gesture {
			Gesture::Box { from, to, .. } => Some(spanning(from, to)),
			_ => None,
		}
	}

	pub fn pointer(&self) -> Pointer {
		match (&self.gesture, self.space) {
			(Gesture::Pan { .. }, _) => Pointer::Grabbing,
			(_, true) => Pointer::Grab,
			_ if self.route_armed() || self.focus_armed() => Pointer::Crosshair,
			_ => Pointer::Default,
		}
	}

	pub fn error(&self) -> Option<&str> {
		self.error.as_ref().map(|error| error.message.as_str())
	}

	/// The structured form for the status bar and any detail view.
	pub fn error_info(&self) -> Option<&ErrorInfo> {
		self.error.as_ref()
	}

	/// The controls of the current gesture or armed tool: at most [`MAX_CUES`] key and verb pairs.
	pub fn cues(&self) -> Vec<Cue> {
		match (&self.gesture, &self.tool) {
			(Gesture::Pan { .. }, _) => vec![Cue::new(&["Release"], "stop panning")],
			(Gesture::Box { .. }, _) => vec![
				Cue::new(&["Release"], "select"),
				Cue::new(&["Shift"], "add"),
				Cue::new(&["Alt"], "remove"),
				Cue::new(&["Esc"], "cancel"),
			],
			(Gesture::Conduit { .. }, _) => vec![
				Cue::new(&["Right-click"], "pin the path"),
				Cue::new(&["Release"], "connect on a port"),
				Cue::new(&["Esc"], "cancel"),
			],
			(Gesture::Note { .. }, _) => {
				vec![
					Cue::new(&["Release"], "move the comment"),
					Cue::new(&["Esc"], "cancel"),
				]
			}
			(Gesture::Pair { .. }, _) => {
				vec![
					Cue::new(&["Release"], "link on a green unit"),
					Cue::new(&["Esc"], "cancel"),
				]
			}
			(_, _) if self.comment.is_some() => {
				vec![Cue::new(&["Enter"], "save"), Cue::new(&["Esc"], "cancel")]
			}
			(Gesture::Drag(drag), _) => vec![
				Cue::new(
					&["Release"],
					if drag.duplicate { "duplicate here" } else { "move" },
				),
				Cue::new(&["Esc"], "cancel"),
			],
			(_, Tool::Place { building, .. }) => vec![
				Cue::new(
					&["Click"],
					format!(
						"place {}",
						self.catalog()
							.building(building)
							.map_or(building.0.as_str(), |def| def.name.as_str())
					),
				),
				Cue::new(&["R"], "rotate"),
				Cue::new(&["Shift"], "keep placing"),
				Cue::new(&["Esc"], "stop"),
			],
			(_, Tool::Paste { .. }) => vec![
				Cue::new(&["Click"], "paste"),
				Cue::new(&["Shift"], "paste again"),
				Cue::new(&["Esc"], "cancel"),
			],
			(_, Tool::Comment) => vec![
				Cue::new(&["Click"], "place or edit a comment"),
				Cue::new(&["Esc"], "stop"),
			],
			(_, Tool::Pair) => vec![
				Cue::new(&["Drag"], "inlet to outlet to link"),
				Cue::new(&["Esc"], "stop"),
			],
			(_, Tool::Focus) => vec![
				Cue::new(&["Drag"], "mark a focus area"),
				Cue::new(&["Click"], "clear the focus"),
				Cue::new(&["Esc"], "stop"),
			],
			(_, Tool::Draw(layer)) => vec![
				Cue::new(
					&["Drag"],
					match layer {
						Layer::Belt => "draw a belt",
						Layer::Pipe => "draw a pipe",
					},
				),
				Cue::new(&["Release"], "connect on a port"),
				Cue::new(&["Esc"], "stop"),
			],
			_ if !self.selection.is_empty() => vec![
				Cue::new(&["Drag"], "move"),
				Cue::new(&["Alt", "Drag"], "duplicate"),
				Cue::new(&["R"], "rotate"),
				Cue::new(&["Delete"], "remove"),
				Cue::new(&["Cmd", "C"], "copy"),
			],
			_ => vec![
				Cue::new(&["Drag"], "box-select"),
				Cue::new(&["Right-drag"], "pan"),
				Cue::new(&["Cmd", "K"], "search buildings"),
			],
		}
	}

	/// What the pointer is over, for the line above the controls: why a conduit or link cannot end here, or
	/// in Simulate mode the rates and status of the facility or conduit under it.
	pub fn readout(&self) -> Option<String> {
		let reason = |verdict: Option<&Verdict>| match verdict {
			Some(Verdict::Invalid(reason)) => Some(reason.to_string()),
			_ => None,
		};
		match (&self.gesture, &self.tool) {
			(Gesture::Conduit { .. }, _) => reason(self.preview.as_ref().map(|p| &p.verdict)),
			(Gesture::Pair { .. }, _) => reason(self.pair.as_ref().map(|p| &p.verdict)),
			(Gesture::Idle, Tool::None) if self.comment.is_none() => self.sim_hover(),
			_ => None,
		}
	}

	pub fn has_selection(&self) -> bool {
		!self.selection.is_empty()
	}

	/// Whether a zoom is still easing, so the shell must keep calling [`Editor::advance`].
	pub fn zooming(&self) -> bool {
		self.zoom.is_some()
	}
}
