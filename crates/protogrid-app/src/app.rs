// SPDX-License-Identifier: MPL-2.0
//! The Rune shell: it turns Rune events into [`Event`]s for the [`Editor`] and draws what the
//! editor holds. No editing decision is made here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rune::{
	CloseResponse, Cx, Drag, El, FileDialogOptions, FileDialogResult, Key as RuneKey, KeyEvent, Live,
	MagnifyEvent, Mods as RuneMods, Phase, PointerButton, PointerEvent, PopupItem, PopupMenu, QuitResponse,
	TextEdit, Tx, Waker, WheelEvent, el, row,
};

use protogrid_core::catalog::{BuildingId, Catalog, ItemStack};
use protogrid_core::{FacilityId, Outcome, Session, SheetId, Tile};
use protogrid_mcp::{Change, SharedSession};

use crate::camera::WORLD;
use crate::editor::{CommentTarget, Editor, Pointer, blank_session, bundled_session};
use crate::flash::Flash;
use crate::input::{Button, Command, Effect, Event, Key, Mods, Panel};
use crate::persist::{self, Filing};
use crate::recent::{self, Recent};
use crate::share::{self, Dialog};
use crate::shell::Shell;
use crate::sprites::Sprites;
use crate::ticks::TickRun;
use crate::ui::{self, colors};
use crate::{
	comments, layers, mcp, palette, recipes, review, settings, shell, sim_controls, toolbar, topbar,
};

pub const WINDOW: (f32, f32) = (1280.0, 800.0);
/// The sheet pane's size in the initial window, used to fit the first camera: the canvas fills it.
pub const PANE_SIZE: [f32; 2] = [WINDOW.0, WINDOW.1];
pub(crate) const PANE: &str = "sheet";
/// The first step of a zoom, before the app clock has a previous frame to measure from.
const ZOOM_FRAME: f32 = 1.0 / 60.0;
/// How soon an easing zoom asks to be stepped again: every frame.
const ZOOM_WAKE: Duration = Duration::from_millis(1);
/// How soon the tick simulation and the flash are stepped again, about 30 times a second.
const ANIMATION_WAKE: Duration = Duration::from_millis(33);
/// The hover card's width and the height it keeps off the pane's bottom edge, in points.
const HOVER_CARD: (f32, f32) = (240.0, 140.0);

/// What one animation moved on a frame: whether the view must be rebuilt, and whether it needs another.
#[derive(Default)]
struct Step {
	redraw: bool,
	again: bool,
}

pub struct State {
	pub(crate) editor: Editor,
	/// The game's images, decoding in the background.
	pub(crate) sprites: Rc<Sprites>,
	/// The camera's pan as a live value, so a pan moves the world without building the view.
	pan_live: Live<[f32; 2]>,
	/// The camera's scale as a live value, which a zoom eases without building the view.
	scale_live: Live<f32>,
	/// The app clock at the last zoom step, while one is easing.
	zoom_clock: Option<f64>,
	/// The app clock at the last tick-simulation step, while it plays.
	tick_clock: Option<f64>,
	/// The app clock at the last connection-flash step, while it runs.
	connection_clock: Option<f64>,
	/// What the agent's last edits flash.
	flash: Flash,
	pub(crate) search: TextEdit,
	/// The search field of the toolbar's item list.
	pub(crate) item_query: TextEdit,
	/// Edits agents made through the shared session, announced by the MCP side.
	changes: Receiver<Change>,
	/// Filled by [`setup`]; the session's wake callback reads it from any thread.
	waker: Arc<OnceLock<Waker>>,
	/// Held for its drop, which stops the server; `None` when it could not start.
	mcp: Option<mcp::Server>,
	/// The file behind the blueprint: its path, and whether the session differs from what was saved.
	file: Filing,
	/// Where the autosave is written and read; `None` keeps the blueprint in memory only.
	autosave: Option<PathBuf>,
	/// The revision the autosave last caught up with.
	persisted: u64,
	/// The files opened or saved lately; with a file to keep them in, they outlive the session.
	recent: Recent,
	recent_file: Option<PathBuf>,
	/// The list as last written to its file.
	recent_saved: Recent,
	/// The title the view was last built with, so a change to it rebuilds the view.
	shown_title: String,
	/// What the last file command could not do, until the next one that works.
	notice: Option<String>,
	/// The sheet whose tab is being renamed, and the field holding its new name.
	pub(crate) renaming: Option<SheetId>,
	pub(crate) sheet_name: TextEdit,
	/// The share or import dialog open over the editor.
	pub(crate) dialog: Option<Dialog>,
	/// The share code the import dialog holds.
	pub(crate) code: TextEdit,
	/// The docked shell: which docks are expanded, the active tab, and the forms in them.
	pub(crate) shell: Shell,
	/// The Sheet tab's report, rebuilt on an edit instead of on every frame it is open.
	pub(crate) review: review::Cache,
	/// Whether the facility toolbar shows its details.
	pub(crate) expanded: bool,
	/// Whether the pointer is over the sheet pane, and whether over the toolbar card inside it.
	pub(crate) over_pane: bool,
	pub(crate) over_card: bool,
	/// The last point the pointer was seen at over the pane.
	pointer: [f32; 2],
	/// The field of the comment being edited, and the edit it was last opened for.
	pub(crate) comment_text: TextEdit,
	pub(crate) commenting: Option<CommentTarget>,
}

impl State {
	/// A state whose settings and autosave live in `config_dir`; with none, it reads and writes nothing.
	pub fn new(config_dir: Option<&Path>) -> State {
		let (keymap, notices) = settings::load(config_dir);
		let autosave = config_dir.map(persist::autosave_path);
		let recent_file = config_dir.map(recent::file);
		let recent = recent::load(recent_file.as_deref());
		let waker: Arc<OnceLock<Waker>> = Arc::default();
		let wake: Waker = {
			let waker = Arc::clone(&waker);
			Arc::new(move || {
				if let Some(wake) = waker.get() {
					wake();
				}
			})
		};
		let (session, sheet, failure) = match bundled_session() {
			Ok((session, sheet)) => (session, sheet, None),
			Err(error) => (
				Session::new(Arc::new(Catalog::default())),
				SheetId(0),
				Some(error),
			),
		};
		let mut file = Filing::untitled(session.document());
		let (session, sheet) = match failure {
			None => restore_autosave(session, sheet, autosave.as_deref()),
			Some(_) => (session, sheet),
		};
		file.observe(&session.document());
		let (shared, changes) = SharedSession::new(session, {
			let wake = Arc::clone(&wake);
			move || wake()
		});
		let editor = match failure {
			None => Editor::new(shared, sheet, PANE_SIZE),
			Some(error) => Editor::failed(&error, shared, PANE_SIZE),
		};
		let shown_title = file.title();
		State {
			waker,
			sprites: Rc::new(Sprites::new(wake, editor.catalog())),
			file,
			shown_title,
			autosave,
			recent_saved: recent.clone(),
			recent,
			recent_file,
			..State::with_editor(editor.configured(keymap, &notices), changes)
		}
	}

	/// A state whose editor shares its session with whoever sends on `changes`.
	pub fn with_editor(editor: Editor, changes: Receiver<Change>) -> State {
		let file = Filing::untitled(editor.session().document());
		State {
			pan_live: Live::new(editor.camera().pan),
			scale_live: Live::new(editor.camera().scale),
			zoom_clock: None,
			tick_clock: None,
			connection_clock: None,
			flash: Flash::default(),
			shown_title: file.title(),
			file,
			autosave: None,
			persisted: editor.revision(),
			recent: Recent::default(),
			recent_file: None,
			recent_saved: Recent::default(),
			notice: None,
			renaming: None,
			sheet_name: TextEdit::new(""),
			dialog: None,
			code: TextEdit::new(""),
			shell: Shell::default(),
			review: review::Cache::default(),
			expanded: false,
			over_pane: false,
			over_card: false,
			pointer: [0.0; 2],
			comment_text: TextEdit::new(""),
			commenting: None,
			sprites: Rc::new(Sprites::silent(editor.catalog())),
			editor,
			search: TextEdit::new(""),
			item_query: TextEdit::new(""),
			changes,
			waker: Arc::default(),
			mcp: None,
		}
	}

	/// Applies what agents did since the last call; true when the view must rebuild.
	pub fn follow_agents(&mut self) -> bool {
		let changes: Vec<Change> = self.changes.try_iter().collect();
		let placed: Vec<Outcome> = changes
			.iter()
			.filter_map(|change| match change {
				Change::Applied(outcome) => Some(outcome.clone()),
				Change::Undone | Change::Redone => None,
			})
			.collect();
		if !changes.is_empty() {
			self.editor.follow_agent(&placed);
			self.flash.absorb(&placed);
			self.show_camera();
		}
		!changes.is_empty()
	}

	/// Autosaves a change made since the last frame, then reports whether the title the view shows moved.
	fn sync_file(&mut self) -> bool {
		self.autosave();
		self.persist_recent();
		let title = self.file.title();
		let moved = title != self.shown_title;
		self.shown_title = title;
		moved
	}

	/// Writes the blueprint to the autosave once a frame, when a change landed since the last write.
	fn autosave(&mut self) {
		let revision = self.editor.revision();
		if revision == self.persisted {
			return;
		}
		self.persisted = revision;
		let document = self.editor.session().document();
		self.file.observe(&document);
		if let Some(path) = &self.autosave {
			persist::autosave(path, &document);
		}
	}

	/// Writes the recent files once a frame, when the list changed since the last write.
	fn persist_recent(&mut self) {
		if self.recent == self.recent_saved {
			return;
		}
		self.recent_saved = self.recent.clone();
		if let Some(path) = &self.recent_file
			&& let Err(error) = recent::save(path, &self.recent)
		{
			eprintln!("protogrid: recent files not saved: {error}");
		}
	}

	/// What the last file command could not do, if it has not worked since.
	pub(crate) fn problem(&self) -> Option<&str> {
		self.notice.as_deref().or(self.editor.error())
	}

	/// The title of the file with a dirty marker.
	pub(crate) fn title(&self) -> String {
		self.file.title()
	}

	/// Whether the MCP server an agent connects to is running.
	pub(crate) fn agent_server(&self) -> bool {
		self.mcp.is_some()
	}

	/// Runs a file or window command from the keymap; true when the chord was one.
	fn file_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
		let Some((key, mods)) = key_of(ev) else {
			return false;
		};
		match self.editor.command_for(key, mods) {
			Some(Command::New) => self.new_blueprint(),
			Some(Command::Open) => self.open_blueprint(tx),
			Some(Command::Save) => self.save_blueprint(tx),
			Some(Command::SaveAs) => self.save_blueprint_as(tx),
			Some(Command::TogglePanel(panel)) => self.shell.toggle(panel),
			_ => return false,
		}
		true
	}

	/// Whether the session may be replaced. Unsaved changes block it, and the notice says so.
	pub(crate) fn may_replace(&mut self) -> bool {
		let dirty = self.file.is_dirty();
		if dirty {
			self.notice = Some("Unsaved changes: save first".to_owned());
		}
		!dirty
	}

	fn new_blueprint(&mut self) {
		if !self.may_replace() {
			return;
		}
		let catalog = self.editor.session().shared_catalog();
		match blank_session(catalog) {
			Ok((session, sheet)) => self.show(session, sheet, None),
			Err(error) => self.notice = Some(error.to_string()),
		}
	}

	/// Shows `session` in place of the current one, which `path` holds (`None` when untitled).
	pub(crate) fn show(&mut self, session: Session, sheet: SheetId, path: Option<PathBuf>) {
		let document = session.document();
		if let Some(path) = &path {
			self.recent.touch(path.clone());
		}
		self.editor.replace_session(session, sheet);
		self.file.settle(path, document);
		self.notice = None;
	}

	fn open_blueprint(&mut self, tx: &mut Tx) {
		if !self.may_replace() {
			return;
		}
		let options = FileDialogOptions {
			title: "Open blueprint".into(),
			..FileDialogOptions::default()
		}
		.filter("protogrid blueprint", &["json"]);
		tx.open_file(
			options,
			|s: &mut State, result: FileDialogResult, _: &mut Tx| match result {
				Ok(Some(path)) => s.load(path),
				Ok(None) => {}
				Err(error) => s.notice = Some(error.to_string()),
			},
		);
	}

	/// Opens a file from the recent list, as File > Open does.
	fn open_recent(&mut self, path: PathBuf) {
		if self.may_replace() {
			self.load(path);
		}
	}

	/// The Open button's menu: the file dialog, then the recent files.
	pub(crate) fn open_menu(&self, tx: &mut Tx) {
		let recent = self
			.recent
			.paths()
			.iter()
			.enumerate()
			.map(|(at, path)| PopupItem::new(format!("recent-{at}"), recent_title(path)));
		let menu = PopupMenu::new().items(std::iter::once(PopupItem::new("open", "Open…")).chain(recent));
		tx.popup_menu(
			menu,
			"open-menu",
			|s: &mut State, picked: Option<&str>, tx: &mut Tx| match picked {
				Some("open") => s.open_blueprint(tx),
				Some(id) => {
					let path = id
						.strip_prefix("recent-")
						.and_then(|at| at.parse::<usize>().ok())
						.and_then(|at| s.recent.paths().get(at).cloned());
					if let Some(path) = path {
						s.open_recent(path);
					}
				}
				None => {}
			},
		);
	}

	/// Opens the help menu: every shortcut with its chord, and the simulation commands.
	pub(crate) fn open_help(&self, tx: &mut Tx) {
		let mut commands: BTreeMap<String, Command> = BTreeMap::new();
		let mut groups: BTreeMap<&'static str, PopupMenu> = BTreeMap::new();
		for row in self.editor.keymap().shortcuts() {
			let id = format!("help-{}", row.action);
			let item = PopupItem::new(id.clone(), row.title);
			let item = match row.chord.parse::<rune::Shortcut>() {
				Ok(shortcut) => item.key_equivalent(shortcut),
				Err(_) => item,
			};
			let group = shortcut_group(row.action);
			let mut menu = groups.remove(group).unwrap_or_default();
			menu = menu.item(item);
			groups.insert(group, menu);
			commands.insert(id, row.command);
		}
		let mut simulation = groups.remove("Simulation").unwrap_or_default();
		for (id, title, command) in [
			("help-play", "Play / Pause", Command::TickPlay),
			("help-step", "Step one tick", Command::TickStep(1)),
			(
				"help-step-1s",
				"Advance one second",
				Command::TickStep(u64::from(protogrid_core::sim::TICKS_PER_SECOND)),
			),
			("help-reset", "Reset the simulation", Command::TickReset),
		] {
			simulation = simulation.item(PopupItem::new(id, title));
			commands.insert(id.to_owned(), command);
		}
		let mut menu = PopupMenu::new();
		for group in ["File", "Edit", "Draw", "View"] {
			if let Some(submenu) = groups.remove(group) {
				menu = menu.submenu(group, submenu);
			}
		}
		menu = menu.submenu("Simulation", simulation);
		if let Some(submenu) = groups.remove("Palette slots") {
			menu = menu.submenu("Palette slots", submenu);
		}
		tx.popup_menu(
			menu,
			"tool-help",
			move |s: &mut State, picked: Option<&str>, _: &mut Tx| {
				if let Some(command) = picked.and_then(|id| commands.get(id)) {
					s.editor.handle(Event::Command(command.clone()));
				}
			},
		);
	}

	/// Whether the window may close now. Unsaved changes ask first, in the dialog that comes up.
	fn may_leave(&mut self) -> bool {
		let dirty = self.file.is_dirty();
		if dirty {
			self.dialog = Some(Dialog::Unsaved);
		}
		!dirty
	}

	/// Saves the blueprint, asking for a file when it has none, then quits; a failed save stays open.
	pub(crate) fn save_and_quit(&mut self, tx: &mut Tx) {
		match self.file.path().map(Path::to_path_buf) {
			Some(path) => {
				self.write(path);
				quit_when_saved(self, tx);
			}
			None => self.save_blueprint_as_then(tx, quit_when_saved),
		}
	}

	fn load(&mut self, path: PathBuf) {
		let catalog = self.editor.session().shared_catalog();
		match persist::load(&path, catalog) {
			Ok((session, sheet)) => self.show(session, sheet, Some(path)),
			Err(error) => self.notice = Some(format!("cannot open {}: {error}", path.display())),
		}
	}

	fn save_blueprint(&mut self, tx: &mut Tx) {
		match self.file.path().map(Path::to_path_buf) {
			Some(path) => self.write(path),
			None => self.save_blueprint_as(tx),
		}
	}

	fn save_blueprint_as(&mut self, tx: &mut Tx) {
		self.save_blueprint_as_then(tx, |_, _| {});
	}

	/// Asks where to save, writes the blueprint there, and then runs `after`.
	fn save_blueprint_as_then(&mut self, tx: &mut Tx, after: fn(&mut State, &mut Tx)) {
		let options = FileDialogOptions {
			title: "Save blueprint".into(),
			file_name: Some("blueprint.json".into()),
			..FileDialogOptions::default()
		}
		.filter("protogrid blueprint", &["json"]);
		tx.save_file(
			options,
			move |s: &mut State, result: FileDialogResult, tx: &mut Tx| match result {
				Ok(Some(path)) => {
					s.write(path);
					after(s, tx);
				}
				Ok(None) => {}
				Err(error) => s.notice = Some(error.to_string()),
			},
		);
	}

	fn write(&mut self, path: PathBuf) {
		let document = self.editor.session().document();
		match persist::save(&path, &document) {
			Ok(()) => {
				self.recent.touch(path.clone());
				self.file.settle(Some(path), document);
				self.notice = None;
			}
			Err(error) => self.notice = Some(format!("cannot save {}: {error}", path.display())),
		}
	}

	/// Selects `facilities` and brings them to the middle of the canvas; a warning with no facility
	/// brings its `tile` there instead.
	pub(crate) fn reveal(&mut self, facilities: Vec<FacilityId>, tile: Option<Tile>) {
		self.editor
			.handle(Event::Command(Command::Reveal { facilities, tile }));
		self.show_camera();
	}

	/// Points the world's live bindings at the editor's camera.
	fn show_camera(&self) {
		let camera = self.editor.camera();
		self.pan_live.set(camera.pan);
		self.scale_live.set(camera.scale);
	}

	/// Moves an easing zoom on to the app clock `seconds`; true when it landed and the view must be
	/// rebuilt for the new scale.
	fn step_zoom(&mut self, seconds: f64, tx: &mut Tx) -> bool {
		if !self.editor.zooming() {
			self.zoom_clock = None;
			return false;
		}
		let dt = self
			.zoom_clock
			.map_or(ZOOM_FRAME, |last| (seconds - last).clamp(0.0, 0.1) as f32);
		self.zoom_clock = Some(seconds);
		let effect = self.editor.advance(dt);
		self.show_camera();
		if self.editor.zooming() {
			tx.wake_after(ZOOM_WAKE);
		}
		effect == Effect::Redraw
	}

	/// Moves everything that animates on its own on to the app clock `seconds`: the tick simulation
	/// and the agent-edit flash. True when the view must be rebuilt; one wake keeps the frames coming
	/// for as long as any of them still moves.
	fn animate(&mut self, seconds: f64, tx: &mut Tx) -> bool {
		let steps = [
			self.step_ticks(seconds),
			self.step_flash(seconds),
			self.step_connections(seconds),
		];
		if steps.iter().any(|step| step.again) {
			tx.wake_after(ANIMATION_WAKE);
		}
		steps.iter().any(|step| step.redraw)
	}

	/// Plays the tick simulation on to `seconds`; paused, it asks for no further frame.
	fn step_ticks(&mut self, seconds: f64) -> Step {
		if !self.editor.ticks().is_some_and(TickRun::playing) {
			self.tick_clock = None;
			return Step::default();
		}
		let elapsed = self.tick_clock.map_or(0.0, |last| seconds - last);
		self.tick_clock = Some(seconds);
		Step {
			redraw: self.editor.advance_ticks(elapsed),
			again: true,
		}
	}

	/// Moves the agent-edit flash on; the frame it ends on still redraws, to clear it.
	fn step_flash(&mut self, seconds: f64) -> Step {
		if !self.flash.active() {
			return Step::default();
		}
		self.flash.advance(seconds);
		Step {
			redraw: true,
			again: self.flash.active(),
		}
	}

	/// Runs the green port tiles of a fresh connection down; the frame it ends on still redraws.
	fn step_connections(&mut self, seconds: f64) -> Step {
		if !self.editor.connection_flash_active() {
			self.connection_clock = None;
			return Step::default();
		}
		let dt = self
			.connection_clock
			.map_or(0.0, |last| (seconds - last).clamp(0.0, 0.1) as f32);
		self.connection_clock = Some(seconds);
		self.editor.advance_connections(dt);
		Step {
			redraw: true,
			again: self.editor.connection_flash_active(),
		}
	}

	pub fn editor(&self) -> &Editor {
		&self.editor
	}

	/// Feeds events to the editor; unless the view must be rebuilt, the handler goes live-only.
	fn feed(&mut self, events: impl IntoIterator<Item = Event>, tx: &mut Tx) -> Effect {
		let effect = events
			.into_iter()
			.map(|event| self.editor.handle(event))
			.fold(Effect::Ignored, Effect::max);
		if effect >= Effect::Pan {
			self.show_camera();
		}
		if self.editor.zooming() {
			tx.wake_after(ZOOM_WAKE);
		}
		self.sync_comment(tx);
		if effect != Effect::Redraw {
			tx.live_only();
		}
		effect
	}

	fn drag(&mut self, d: &Drag, tx: &mut Tx) {
		let at = [d.x, d.y];
		// A right-click pins the run being drawn; its release must not end the left-button drag.
		if tx.button() == PointerButton::Secondary && d.phase == Phase::Up && self.editor.drawing() {
			return;
		}
		let event = match d.phase {
			Phase::Down => {
				if self.editor.comment_target().is_some() {
					self.commit_comment();
				}
				tx.focus(PANE, false);
				Event::Press {
					at,
					button: button(tx.button()),
					mods: mods(tx.mods()),
					time: Duration::from_secs_f64(tx.clock()),
				}
			}
			Phase::Move => Event::Move { at },
			Phase::Up => Event::Release {
				cancelled: d.cancelled(),
			},
		};
		self.feed([event], tx);
	}

	/// Translates a palette row's drag into the editor's own events: the press arms the building and
	/// starts the ghost, the travel moves it, and a release over the bare canvas commits the
	/// placement as a click would. Any other release disarms, so a click still just arms through
	/// `on_press`.
	pub(crate) fn drag_from_palette(&mut self, id: BuildingId, d: &Drag, tx: &mut Tx) {
		let at = d.window_point();
		self.pointer = at;
		match d.phase {
			Phase::Down => {
				tx.focus(PANE, false);
				self.feed([Event::Command(Command::Arm(id)), Event::Move { at }], tx);
			}
			Phase::Move => {
				self.feed([Event::Move { at }], tx);
			}
			Phase::Up if !d.cancelled() && self.editor.armed() && self.over_canvas() => {
				self.feed(
					[
						Event::Move { at },
						Event::Press {
							at,
							button: Button::Primary,
							mods: mods(tx.mods()),
							time: Duration::from_secs_f64(tx.clock()),
						},
						Event::Release { cancelled: false },
					],
					tx,
				);
			}
			Phase::Up => {
				self.feed([Event::Command(Command::Cancel)], tx);
			}
		}
	}

	/// Whether the pointer is over the bare canvas: not under a window or the toolbar card. What lies over
	/// the canvas takes the pointer, so hover, ghost, wheel and pinch are the canvas's only there.
	fn over_canvas(&self) -> bool {
		self.over_pane
			&& !self.shell.over_shell()
			&& !(self.over_card && self.editor.single_facility().is_some())
	}

	/// Ctrl or Cmd + wheel and a notched wheel zoom; a precise (trackpad) wheel pans. Over an overlay it
	/// declines, so a list in it scrolls.
	fn wheel(&mut self, e: WheelEvent, tx: &mut Tx) -> bool {
		if !self.over_canvas() {
			return false;
		}
		let event = Event::Wheel {
			at: [e.x, e.y],
			delta: [e.dx, e.dy],
			precise: e.precise,
			zoom: e.mods.cmd || e.mods.ctrl,
		};
		self.feed([event], tx);
		true
	}

	fn magnify(&mut self, e: MagnifyEvent, tx: &mut Tx) -> bool {
		if !self.over_canvas() {
			return false;
		}
		self.feed(
			[Event::Magnify {
				at: [e.x, e.y],
				delta: e.delta,
			}],
			tx,
		);
		true
	}

	fn hover(&mut self, p: PointerEvent, tx: &mut Tx) {
		self.pointer = [p.x, p.y];
		self.feed([Event::Resize([p.w, p.h]), self.pointer_event()], tx);
	}

	/// Notes that the pointer entered or left the toolbar card, which covers the canvas.
	pub(crate) fn hover_card(&mut self, hovered: bool, tx: &mut Tx) {
		self.over_card = hovered;
		self.feed([self.pointer_event()], tx);
	}

	/// Where the pointer is on the canvas, or that an overlay covers it.
	fn pointer_event(&self) -> Event {
		if self.over_canvas() {
			Event::Move { at: self.pointer }
		} else {
			Event::PointerCovered
		}
	}

	fn key(&mut self, ev: &KeyEvent, down: bool, tx: &mut Tx) -> bool {
		if down && (self.focus_search(ev, tx) || self.file_shortcut(ev, tx)) {
			return true;
		}
		let Some((key, mods)) = key_of(ev) else {
			return false;
		};
		let event = if down {
			Event::Key { key, mods }
		} else {
			Event::KeyUp(key)
		};
		self.feed([event], tx) != Effect::Ignored
	}

	fn context_menu(&mut self, p: PointerEvent, tx: &mut Tx) {
		if !self.editor.secondary_click([p.x, p.y]) {
			return;
		}
		let enabled = self.editor.has_selection();
		let comment_selected = self.editor.single_comment().is_some();
		let menu = PopupMenu::new().items(
			MENU.iter()
				.filter(|&&(id, ..)| id != "comment" || comment_selected)
				.map(|&(id, title, _)| PopupItem::new(id, title).enabled(enabled)),
		);
		tx.popup_menu(
			menu,
			p.window(),
			|s: &mut State, picked: Option<&str>, tx: &mut Tx| {
				let command = MENU
					.iter()
					.find(|&&(id, ..)| Some(id) == picked)
					.map(|(.., command)| command.clone());
				if let Some(command) = command {
					s.editor.handle(Event::Command(command));
					s.sync_comment(tx);
				}
			},
		);
	}

	/// Cmd+K moves focus to the palette search, away from the canvas.
	fn focus_search(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
		let chord = matches!(ev.key, RuneKey::Command('k'));
		if chord {
			self.open_search(tx);
		}
		chord
	}

	/// Expands the palette and moves focus to its search field, away from the canvas.
	pub(crate) fn open_search(&mut self, tx: &mut Tx) {
		if !self.shell.is_open(Panel::Palette) {
			self.shell.toggle(Panel::Palette);
		}
		self.editor.handle(Event::FocusLost);
		tx.focus(palette::SEARCH, true);
	}

	/// Escape in the palette search hands focus back to the canvas.
	pub(crate) fn leave_search(&mut self, tx: &mut Tx) {
		tx.focus(PANE, false);
	}

	pub(crate) fn arm_first_match(&mut self, tx: &mut Tx) {
		let first = palette::first_match(self.editor.catalog(), &self.search.text).map(|def| def.id.clone());
		if let Some(id) = first {
			self.editor.handle(Event::Command(Command::Arm(id)));
			tx.focus(PANE, false);
		}
	}
}

/// How a recent file is named in the Open menu: its name and the folder it is in.
fn recent_title(path: &Path) -> String {
	let name = path
		.file_name()
		.map_or_else(String::new, |name| name.to_string_lossy().into_owned());
	match path.parent().and_then(Path::file_name) {
		Some(folder) => format!("{name} — {}", folder.to_string_lossy()),
		None => name,
	}
}

fn quit_when_saved(s: &mut State, tx: &mut Tx) {
	if !s.file.is_dirty() {
		tx.quit();
	}
}

/// Rune's hook for the window's close button: unsaved changes keep it open behind a dialog.
pub fn close_request(s: &mut State, _: &mut Tx) -> CloseResponse {
	if s.may_leave() {
		CloseResponse::Close
	} else {
		CloseResponse::Defer
	}
}

/// Rune's hook for the application's Quit (macOS), asked like [`close_request`].
pub fn quit_request(s: &mut State, _: &mut Tx) -> QuitResponse {
	if s.may_leave() {
		QuitResponse::Quit
	} else {
		QuitResponse::Defer
	}
}

/// The autosaved blueprint in place of the blank one, when there is an autosave that reads back.
fn restore_autosave(blank: Session, sheet: SheetId, autosave: Option<&Path>) -> (Session, SheetId) {
	let catalog = blank.shared_catalog();
	let restored = autosave.and_then(|path| persist::restore(path, catalog));
	restored.unwrap_or((blank, sheet))
}

/// Rune's one-time hook: hands the waker to the session and starts the MCP server. A server that
/// cannot start leaves the editor working on its own.
pub fn setup(s: &mut State, waker: Waker) {
	// Setup runs once, so the cell is empty.
	let _ = s.waker.set(waker);
	s.mcp = mcp::Server::start(s.editor.shared().clone())
		.inspect_err(|error| eprintln!("protogrid: MCP server not started: {error}"))
		.ok();
}

/// Rune's per-frame hook: a wake from an agent edit lands here, and so does a change that needs
/// autosaving or a new window title.
pub fn poll(s: &mut State, seconds: f64, tx: &mut Tx) -> bool {
	let zoom = s.step_zoom(seconds, tx);
	let animated = s.animate(seconds, tx);
	let agents = s.follow_agents();
	// Only the Sheet tab reads the report, so the heavy analysis waits until it opens.
	let review = s.shell.is_open(Panel::Sheet) && s.review.refresh(&s.editor);
	let file = s.sync_file();
	zoom || animated || agents || review || file
}

/// The app-wide key hook, for the keys that arrive while nothing has focus.
pub fn global_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
	s.focus_search(ev, tx) || s.file_shortcut(ev, tx)
}

impl Default for State {
	fn default() -> State {
		State::new(None)
	}
}

/// The help menu's submenu for a shortcut action.
fn shortcut_group(action: &str) -> &'static str {
	match action {
		"new" | "open" | "save" | "save_as" => "File",
		"comment" | "pair_underground" | "draw_belt" | "draw_pipe" => "Draw",
		_ if action.starts_with("palette_") => "Palette slots",
		_ if action.starts_with("sim_") || action == "toggle_simulate" => "Simulation",
		_ if action.starts_with("toggle_") || matches!(action, "reset_view" | "fit_content") => "View",
		_ => "Edit",
	}
}

/// The context menu: item id, title, command.
const MENU: [(&str, &str, Command); 6] = [
	("rotate", "Rotate", Command::Rotate),
	("delete", "Delete", Command::Delete),
	("copy", "Copy", Command::Copy),
	("duplicate", "Duplicate", Command::Duplicate),
	("recipe", "Recipe…", Command::OpenRecipePicker),
	("comment", "Edit comment…", Command::EditComment),
];

fn button(button: PointerButton) -> Button {
	match button {
		PointerButton::Primary => Button::Primary,
		PointerButton::Secondary => Button::Secondary,
		_ => Button::Middle,
	}
}

fn mods(mods: RuneMods) -> Mods {
	Mods {
		shift: mods.shift,
		alt: mods.alt,
		cmd: mods.cmd,
		ctrl: mods.ctrl,
	}
}

/// The editor key and modifiers a Rune key event stands for, if it stands for one.
fn key_of(ev: &KeyEvent) -> Option<(Key, Mods)> {
	let held = mods(ev.mods);
	match &ev.key {
		RuneKey::Escape => Some((Key::Escape, held)),
		RuneKey::Delete | RuneKey::Backspace => Some((Key::Delete, held)),
		RuneKey::Command(c) => Some((Key::Char(c.to_ascii_lowercase()), held)),
		RuneKey::Text(t) if t == " " => Some((Key::Space, held)),
		RuneKey::Text(t) => {
			let mut chars = t.chars();
			let c = chars.next().filter(|_| chars.next().is_none())?;
			// `>` and `<` arrive as their own characters; the speed chords bind the keys beneath them.
			let key = match c {
				'>' => '.',
				'<' => ',',
				c => c.to_ascii_lowercase(),
			};
			Some((Key::Char(key), held))
		}
		_ => None,
	}
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
	let root = el()
		.key("root")
		.w_full()
		.h_full()
		.fill(colors().bg)
		.child(sheet(s));
	let root = root.children(sim_controls::view(s));
	let root = root.children(shell::view(s));
	let root = root.children(hover_card(s));
	root.child(topbar::view(s))
		.child(recipes::pins(s))
		.child(share::dialog(s))
}

/// The card beside the pointer for the facility under it, while no tool is armed and no gesture
/// runs; `None` otherwise.
fn hover_card(s: &State) -> Option<El> {
	if !s.over_canvas() || s.editor.armed() || s.editor.gesture_running() {
		return None;
	}
	let placed = s.editor.scene().get(s.editor.hovered_facility()?)?;
	let catalog = s.editor.catalog();
	let def = catalog.building(&BuildingId(placed.building.clone()))?;
	let facts = row()
		.gap(8.0)
		.center_y()
		.child(ui::dim(format!("{}x{}", placed.rect.w, placed.rect.h)))
		.children(power_text(def.power_supply, def.power_draw));
	let card = ui::tooltip("hover-card", HOVER_CARD.0)
		.child(ui::label(placed.name.clone()))
		.child(facts);
	let card = match placed.recipe.as_ref().and_then(|id| catalog.recipe(id)) {
		Some(recipe) => card
			.children(flow_text(catalog, "In", &recipe.inputs, recipe.duration_seconds))
			.children(flow_text(
				catalog,
				"Out",
				&recipe.outputs,
				recipe.duration_seconds,
			)),
		None => card,
	};
	let pane = s.editor.viewport();
	let x = (s.pointer[0] + 14.0).min((pane[0] - HOVER_CARD.0 - 8.0).max(0.0));
	let y = (s.pointer[1] + 14.0).min((pane[1] - HOVER_CARD.1 - 8.0).max(0.0));
	Some(card.pin(Some(x), Some(y), None, None))
}

/// What the building draws or generates, when it does either.
fn power_text(supply: u32, draw: u32) -> Option<El> {
	let text = match (supply, draw) {
		(0, 0) => return None,
		(0, draw) => format!("{draw} power"),
		(supply, _) => format!("+{supply} power"),
	};
	Some(ui::number(text))
}

/// One side of the recipe at its rate per minute: "2.0 Carbon + 1.0 Water".
fn flow_text(catalog: &Catalog, label: &str, stacks: &[ItemStack], seconds: f64) -> Option<El> {
	if stacks.is_empty() || seconds <= 0.0 {
		return None;
	}
	let rate = |stack: &ItemStack| {
		let per_minute = f64::from(stack.count) * 60.0 / seconds;
		format!("{per_minute:.1} {}", recipes::item_name(catalog, &stack.item))
	};
	Some(row().gap(6.0).center_y().child(ui::dim(label)).child(ui::number(
		stacks.iter().map(rate).collect::<Vec<_>>().join(" + "),
	)))
}

fn sheet(s: &State) -> El {
	let editor = &s.editor;
	let camera = editor.camera();
	let revision = editor.revision();
	let base = el()
		.key("world")
		.absolute(0.0, 0.0)
		.size(WORLD, WORLD)
		.origin(0.0, 0.0)
		.live_scale(&s.scale_live)
		.live_offset(&s.pan_live);
	let world = layers::stack(
		editor.scene(),
		&s.sprites,
		revision,
		layers::small_tiles(camera.scale),
		editor.ticks().map(|run| run.state()),
		|overlay| editor.shows(overlay),
	)
	.into_iter()
	.fold(base, |world, layer| world.child(layer))
	.children(layers::port_arrows(editor, &s.sprites))
	.children(editor.ticks().map(|run| {
		layers::tick_tint(editor.scene(), &s.sprites, run.state(), |overlay| {
			editor.shows(overlay)
		})
	}))
	.children(editor.ticks().map(|run| {
		layers::tick_flow(editor.scene(), run.state(), editor.catalog(), |overlay| {
			editor.shows(overlay)
		})
	}))
	.child(layers::notes(editor.scene(), comments::editing(editor)))
	.child(layers::overlay(editor, &s.sprites))
	.children(layers::flash(editor.scene(), &s.flash))
	.children(comments::input(s));
	let world = match toolbar::toolbar(editor) {
		Some(bar) => world.child(toolbar::view(
			&bar,
			editor.catalog(),
			&s.sprites,
			camera,
			s.expanded,
			&s.item_query,
			topbar::HEIGHT,
		)),
		None => world,
	};
	el().key(PANE)
		.role("group")
		.label("Sheet")
		.w_full()
		.grow(1.0)
		.min_h(0.0)
		.clip_soft(0.0)
		.focusable(true)
		.cursor(match editor.pointer() {
			Pointer::Default => rune::Cursor::Default,
			Pointer::Grab => rune::Cursor::Grab,
			Pointer::Grabbing => rune::Cursor::Grabbing,
			Pointer::Crosshair => rune::Cursor::Crosshair,
		})
		.pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
		.on_drag(|s: &mut State, d: &mut Drag, tx: &mut Tx| s.drag(d, tx))
		.on_wheel(|s: &mut State, e, tx| s.wheel(e, tx))
		.on_magnify(|s: &mut State, e, tx| s.magnify(e, tx))
		.on_pointer_move_local(|s: &mut State, p, tx| s.hover(p, tx))
		.on_hover_change(|s: &mut State, hovered, tx| {
			s.over_pane = hovered;
			if hovered {
				tx.focus(PANE, false);
			} else {
				s.feed([Event::FocusLost], tx);
			}
			s.feed([s.pointer_event()], tx);
		})
		.on_secondary_press_local(|s: &mut State, p, tx| s.context_menu(p, tx))
		.on_key(|s: &mut State, ev: &KeyEvent, tx| s.key(ev, true, tx))
		.on_key_up(|s: &mut State, ev: &KeyEvent, tx| s.key(ev, false, tx))
		.child(world)
}
