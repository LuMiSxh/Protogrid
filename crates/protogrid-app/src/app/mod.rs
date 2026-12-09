// SPDX-License-Identifier: MPL-2.0
//! The Rune shell: it turns Rune events into [`Event`]s for the [`Editor`] and draws what the
//! editor holds. No editing decision is made here.

mod files;

pub(crate) use files::discard_and_quit;
use files::restore_autosave;
pub use files::{close_request, quit_request};

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rune::{
	Cx, Drag, El, Key as RuneKey, KeyEvent, Live, LiveText, MagnifyEvent, Mods as RuneMods, Phase,
	PointerButton, PointerEvent, PopupItem, PopupMenu, TextEdit, Tx, Waker, WheelEvent, el, row,
};

use protogrid_core::catalog::{BuildingId, Catalog, ItemStack};
use protogrid_core::sim::DEFAULT_SEED;
use protogrid_core::{ErrorInfo, FacilityId, Outcome, Session, SheetId, Tile};
use protogrid_mcp::{Change, SharedSession};

use crate::camera::WORLD;
use crate::editor::{CommentTarget, Editor, Pointer, bundled_session};
use crate::flash::Flash;
use crate::input::{Button, Command, Effect, Event, Key, Mods, Panel};
#[cfg(not(target_arch = "wasm32"))]
use crate::mcp;
use crate::persist::{self, Autosaver, Filing};
use crate::recent::{self, Recent};
use crate::share::{self, Dialog};
use crate::shell::Shell;
use crate::sprites::Sprites;
use crate::ticks::TickRun;
use crate::ui::{self, colors};
use crate::{
	area, comments, export, layers, palette, recipes, review, settings, shell, sim_controls, stats, toolbar,
	topbar,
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
/// The wake between the chunks of a time skip: just long enough for input and redraws to run.
const SKIP_WAKE: Duration = Duration::from_millis(1);
/// The hover card's width and the height it keeps off the pane's bottom edge, in points.
const HOVER_CARD: (f32, f32) = (240.0, 140.0);

/// What one animation moved on a frame: whether the view must be rebuilt, and whether it needs another.
#[derive(Default)]
struct Step {
	redraw: bool,
	again: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeLevel {
	Warning,
	Error,
}

/// A file, settings or window message. Edits use [`ErrorInfo`] instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
	pub level: NoticeLevel,
	pub message: String,
	pub hint: Option<String>,
}

impl Notice {
	fn new(level: NoticeLevel, message: impl Into<String>) -> Self {
		Self {
			level,
			message: message.into(),
			hint: None,
		}
	}

	fn warning(message: impl Into<String>) -> Self {
		Self::new(NoticeLevel::Warning, message)
	}

	fn error(message: impl Into<String>) -> Self {
		Self::new(NoticeLevel::Error, message)
	}

	pub(crate) fn with_hint(mut self, hint: impl Into<String>) -> Self {
		self.hint = Some(hint.into());
		self
	}
}

/// A notice about a command that failed, for the status bar.
pub(crate) fn notice_error(message: impl Into<String>) -> Notice {
	Notice::error(message)
}

/// What the status bar shows: an edit rejection takes precedence over a file notice.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Problem<'a> {
	Error(&'a ErrorInfo),
	Notice(&'a Notice),
}

impl Problem<'_> {
	pub(crate) fn message(&self) -> &str {
		match self {
			Self::Error(error) => &error.message,
			Self::Notice(notice) => &notice.message,
		}
	}

	pub(crate) fn hint(&self) -> Option<&str> {
		match self {
			Self::Error(error) => error.hint,
			Self::Notice(notice) => notice.hint.as_deref(),
		}
	}

	pub(crate) fn level(&self) -> NoticeLevel {
		match self {
			Self::Error(_) => NoticeLevel::Error,
			Self::Notice(notice) => notice.level,
		}
	}

	/// The one status-bar line: the message, then its hint when there is one.
	pub(crate) fn line(&self) -> String {
		match self.hint() {
			Some(hint) => format!("{} — {hint}", self.message()),
			None => self.message().to_owned(),
		}
	}
}

pub struct State {
	pub(crate) editor: Editor,
	/// Where the settings and autosave live; `None` keeps both in memory only.
	pub(crate) config_dir: Option<PathBuf>,
	/// The settings window: whether it is open, its page and the chord capture in flight.
	pub(crate) settings: settings::Window,
	/// The game's images, decoding in the background.
	pub(crate) sprites: Rc<Sprites>,
	/// The camera's pan as a live value, so a pan moves the world without building the view.
	pan_live: Live<[f32; 2]>,
	/// The camera's scale as a live value, which a zoom eases without building the view.
	scale_live: Live<f32>,
	/// The zoom percentage under a live text binding, so easing updates the status bar without a view.
	pub(crate) zoom_live: LiveText,
	/// The cursor tile under a live text binding, so a hover that stays live-only still updates it.
	pub(crate) tile_live: LiveText,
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
	/// The simulation's run seed field of the transport bar.
	pub(crate) seed_edit: TextEdit,
	/// Draws the seed of the bar's new-seed chip; the shell's only source of randomness.
	pub(crate) seed_source: fn() -> u64,
	/// Edits agents made through the shared session, announced by the MCP side.
	changes: Receiver<Change>,
	/// Filled by [`setup`]; the session's wake callback reads it from any thread.
	waker: Arc<OnceLock<Waker>>,
	/// Held for its drop, which stops the server; `None` when it could not start.
	#[cfg(not(target_arch = "wasm32"))]
	mcp: Option<mcp::Server>,
	/// The file behind the blueprint: its path, and whether the session differs from what was saved.
	file: Filing,
	/// Writes the autosave off the frame thread; `None` keeps the blueprint in memory only.
	autosave: Option<Autosaver>,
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
	pub(crate) notice: Option<Notice>,
	/// The sheet whose tab is being renamed, and the field holding its new name.
	pub(crate) renaming: Option<SheetId>,
	pub(crate) sheet_name: TextEdit,
	/// The share or import dialog open over the editor.
	pub(crate) dialog: Option<Dialog>,
	/// The export dialog's options while it is open.
	pub(crate) export: Option<export::Options>,
	/// The export capture in flight: the framed sheet is on screen until it is saved or cancelled.
	pub(crate) exporting: Option<export::Run>,
	/// The share code the import dialog holds.
	pub(crate) code: TextEdit,
	/// The sheet area dialog's draft, while it is open.
	pub(crate) area: Option<area::Draft>,
	pub(crate) area_width: TextEdit,
	pub(crate) area_height: TextEdit,
	/// The docked shell: which docks are expanded, the active tab, and the forms in them.
	pub(crate) shell: Shell,
	/// The Sheet tab's report, rebuilt on an edit instead of on every frame it is open.
	pub(crate) review: review::Cache,
	/// The Stats tab's full-run history of the tick simulation.
	pub(crate) stats: stats::Cache,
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
		let config_dir = config_dir.map(Path::to_path_buf);
		let (keymap, notices) = settings::load(config_dir.as_deref());
		let autosave_path = config_dir.as_deref().map(persist::autosave_path);
		let recent_file = config_dir.as_deref().map(recent::file);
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
			None => restore_autosave(session, sheet, autosave_path.as_deref()),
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
		let autosave = autosave_path.map(|path| {
			Autosaver::open(path, {
				let wake = Arc::clone(&wake);
				move || wake()
			})
		});
		let shown_title = file.title();
		State {
			waker,
			config_dir,
			settings: settings::Window::default(),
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
			config_dir: None,
			settings: settings::Window::default(),
			pan_live: Live::new(editor.camera().pan),
			scale_live: Live::new(editor.camera().scale),
			zoom_live: LiveText::new(zoom_text(editor.camera().scale)),
			tile_live: LiveText::new(tile_text(editor.hover())),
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
			export: None,
			exporting: None,
			code: TextEdit::new(""),
			area: None,
			area_width: TextEdit::new(""),
			area_height: TextEdit::new(""),
			shell: Shell::default(),
			review: review::Cache::default(),
			stats: stats::Cache::default(),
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
			seed_edit: TextEdit::new(DEFAULT_SEED.to_string()),
			seed_source: sim_controls::os_seed,
			changes,
			waker: Arc::default(),
			#[cfg(not(target_arch = "wasm32"))]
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

	/// Selects `facilities` and brings them to the middle of the canvas; a warning with no facility
	/// brings its `tile` there instead.
	pub(crate) fn reveal(&mut self, facilities: Vec<FacilityId>, tile: Option<Tile>) {
		self.editor
			.handle(Event::Command(Command::Reveal { facilities, tile }));
		self.show_camera();
	}

	/// Points the world's live bindings at the editor's camera.
	pub(crate) fn show_camera(&self) {
		let camera = self.editor.camera();
		self.pan_live.set(camera.pan);
		self.scale_live.set(camera.scale);
		self.zoom_live.set(zoom_text(camera.scale));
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
			let skipping = self.editor.ticks().is_some_and(|run| run.skip().is_some());
			tx.wake_after(if skipping { SKIP_WAKE } else { ANIMATION_WAKE });
		}
		steps.iter().any(|step| step.redraw)
	}

	/// Plays the tick simulation on to `seconds`; paused, it asks for no further frame.
	fn step_ticks(&mut self, seconds: f64) -> Step {
		if !self.editor.ticks().is_some_and(TickRun::moving) {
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

	/// Where the autosave is written, for the settings page; `None` keeps the blueprint in memory.
	pub(crate) fn autosave_path(&self) -> Option<&Path> {
		self.autosave.as_ref().map(Autosaver::path)
	}

	/// Feeds events to the editor; unless the view must be rebuilt, the handler goes live-only.
	fn feed(&mut self, events: impl IntoIterator<Item = Event>, tx: &mut Tx) -> Effect {
		let effect = events
			.into_iter()
			.map(|event| self.editor.handle(event))
			.fold(Effect::Ignored, Effect::max);
		// The status bar's cursor tile is live text, so a hover that ends in only live values still
		// shows where the pointer now is.
		self.tile_live.set(tile_text(self.editor.hover()));
		if effect >= Effect::Pan {
			self.show_camera();
		}
		if self.editor.zooming() {
			tx.wake_after(ZOOM_WAKE);
		}
		self.sync_comment(tx);
		// The facility card and the hover card are laid out from the camera or the hovered
		// facility, so a camera move must rebuild them rather than leave them behind a live-only
		// update.
		let hover_card = self.over_canvas()
			&& !self.editor.armed()
			&& !self.editor.gesture_running()
			&& self.editor.hovered_facility().is_some();
		if effect != Effect::Redraw && self.editor.single_facility().is_none() && !hover_card {
			tx.live_only();
		}
		effect
	}

	fn drag(&mut self, d: &Drag, tx: &mut Tx) {
		if self.exporting.is_some() {
			return;
		}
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
			Phase::Up
				if !d.cancelled()
					&& self.editor.armed()
					&& !self.shell.covers(at, self.editor.viewport()) =>
			{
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

	/// Ctrl or Cmd + wheel and a notched wheel zoom; a precise (trackpad) wheel pans. A browser
	/// cannot tell a wheel from a trackpad, so the web build zooms on every plain wheel. Over an
	/// overlay it declines, so a list in it scrolls.
	fn wheel(&mut self, e: WheelEvent, tx: &mut Tx) -> bool {
		if self.exporting.is_some() || !self.over_canvas() {
			return false;
		}
		// Browsers report every wheel as pixel-precise, so the web canvas gets no notched signal to
		// pan on; keep the desktop gesture there and zoom on a plain wheel.
		#[cfg(target_arch = "wasm32")]
		let precise = false;
		#[cfg(not(target_arch = "wasm32"))]
		let precise = e.precise;
		let event = Event::Wheel {
			at: [e.x, e.y],
			delta: [e.dx, e.dy],
			precise,
			zoom: e.mods.cmd || e.mods.ctrl,
		};
		self.feed([event], tx);
		true
	}

	fn magnify(&mut self, e: MagnifyEvent, tx: &mut Tx) -> bool {
		if self.exporting.is_some() || !self.over_canvas() {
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
		if self.exporting.is_some() {
			if down && matches!(ev.key, RuneKey::Escape) {
				self.end_export();
			}
			return true;
		}
		if self.settings.open {
			if down && self.capture_key(ev) {
				return true;
			}
			if down && matches!(ev.key, RuneKey::Escape) {
				self.close_settings();
			}
			return true;
		}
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

/// The status bar's zoom text; shared by the live binding and the view's initial text.
pub(crate) fn zoom_text(scale: f32) -> String {
	format!("{:.0}%", scale * 100.0)
}

/// The status bar's cursor tile text; shared by the live binding and the view's initial text.
pub(crate) fn tile_text(tile: Option<Tile>) -> String {
	tile.map_or_else(|| "–".to_owned(), |tile| format!("{}, {}", tile.x, tile.y))
}

/// Rune's one-time hook: hands the waker to the session and starts the MCP server. A server that
/// cannot start leaves the editor working on its own.
pub fn setup(s: &mut State, waker: Waker) {
	// Setup runs once, so the cell is empty.
	let _ = s.waker.set(waker);
	#[cfg(not(target_arch = "wasm32"))]
	{
		s.mcp = mcp::Server::start(s.editor.shared().clone())
			.inspect_err(|error| eprintln!("protogrid: MCP server not started: {error}"))
			.ok();
	}
}

/// Rune's per-frame hook: a wake from an agent edit lands here, and so does a change that needs
/// autosaving or a new window title.
pub fn poll(s: &mut State, seconds: f64, tx: &mut Tx) -> bool {
	let zoom = s.step_zoom(seconds, tx);
	let animated = s.animate(seconds, tx);
	let agents = s.follow_agents();
	// Only the Sheet tab reads the report, so the heavy analysis waits until it opens.
	let review = s.shell.is_open(Panel::Sheet) && s.review.refresh(&s.editor);
	// The capture waits until the editor's chrome has faded out of the export frame.
	let export = s.advance_export(seconds, tx);
	// The cache tracks the run even while the Stats tab is closed, but only a visible Stats tab
	// needs a view commit for a new sample.
	let stats = match s.editor.ticks() {
		Some(run) => s.stats.observe(run.state()) && s.shell.is_open(Panel::Stats),
		None => false,
	};
	let file = s.sync_file();
	zoom || animated || agents || review || stats || file || export
}

/// The app-wide key hook, for the keys that arrive while nothing has focus.
pub fn global_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
	if s.exporting.is_some() {
		if matches!(ev.key, RuneKey::Escape) {
			s.end_export();
		}
		return true;
	}
	if s.settings.open {
		if s.capture_key(ev) {
			return true;
		}
		if matches!(ev.key, RuneKey::Escape) {
			s.close_settings();
		}
		return true;
	}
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
		"new" | "open" | "save" | "save_as" | "settings" => "File",
		"comment" | "pair_underground" | "draw_belt" | "draw_pipe" | "focus_area" => "Draw",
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
pub(crate) fn key_of(ev: &KeyEvent) -> Option<(Key, Mods)> {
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

/// The app the desktop binary and the browser entrypoint both run.
pub fn application() -> rune::App<State> {
	rune::App::new(rune::AppSpec {
		on_key: Some(global_key),
		setup: Some(setup),
		poll: Some(poll),
		// The config dir is resolved here, at the edge; State takes it as an input.
		..rune::AppSpec::new(
			"Protogrid",
			WINDOW,
			|| State::new(settings::dir().as_deref()),
			view,
		)
	})
	.on_close_request(close_request)
	.on_quit_request(quit_request)
}

pub fn view(s: &State, _: &mut Cx<State>) -> El {
	let canvas = sheet(s);
	if s.exporting.is_some() {
		return export::frame(s, canvas);
	}
	let root = el().key("root").w_full().h_full().fill(colors().bg).child(canvas);
	let root = root.children(sim_controls::view(s));
	let root = root.children(shell::view(s));
	let root = root.children(hover_card(s));
	root.child(topbar::view(s))
		.child(recipes::pins(s))
		.child(share::dialog(s))
		.child(area::dialog(s))
		.child(export::dialog(s))
		.child(settings::view(s))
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
	let tint = editor.ticks().filter(|_| s.exporting.is_none()).map(|run| {
		layers::tick_tint(editor.scene(), &s.sprites, run.state(), |overlay| {
			editor.shows(overlay)
		})
	});
	let flow = editor.ticks().filter(|_| s.exporting.is_none()).map(|run| {
		layers::tick_flow(
			editor.scene(),
			run.state(),
			editor.catalog(),
			&s.sprites,
			|overlay| editor.shows(overlay),
		)
	});
	let overlay = s.exporting.is_none().then(|| layers::overlay(editor, &s.sprites));
	let flash = if s.exporting.is_some() {
		None
	} else {
		layers::flash(editor.scene(), &s.flash)
	};
	let input = if s.exporting.is_some() {
		None
	} else {
		comments::input(s)
	};
	let world = layers::stack(
		editor.scene(),
		&s.sprites,
		revision,
		layers::small_tiles(camera.scale),
		if s.exporting.is_some() {
			None
		} else {
			editor.ticks().map(|run| run.state())
		},
		|overlay| editor.shows(overlay),
	)
	.into_iter()
	.fold(base, |world, layer| world.child(layer))
	.children(layers::port_arrows(editor, &s.sprites))
	.children(tint)
	.children(flow)
	.child(layers::notes(editor.scene(), comments::editing(editor)))
	.children(overlay)
	.children(flash)
	.children(input);
	let world = if s.exporting.is_some() {
		world
	} else {
		match toolbar::toolbar(editor) {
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
		}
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

#[cfg(test)]
mod tests;
