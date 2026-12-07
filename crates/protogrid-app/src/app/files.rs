// SPDX-License-Identifier: MPL-2.0
//! File and window actions for the Rune shell.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rune::{CloseResponse, KeyEvent, PopupItem, PopupMenu, QuitResponse, Tx};
#[cfg(not(target_arch = "wasm32"))]
use rune::{FileDialogOptions, FileDialogResult};

use protogrid_core::{Session, SheetId};

use super::{Notice, Problem, State, key_of, shortcut_group};
use crate::editor::blank_session;
use crate::input::{Command, Event};
use crate::persist;
use crate::recent;
use crate::share::Dialog;

impl State {
	/// Autosaves a change made since the last frame, then reports whether the title the view shows moved.
	pub(super) fn sync_file(&mut self) -> bool {
		self.autosave();
		self.report_autosave_failure();
		self.persist_recent();
		let title = self.file.title();
		let moved = title != self.shown_title;
		self.shown_title = title;
		moved
	}

	/// Queues the blueprint for the autosave writer once a frame, when a change landed since the last
	/// one, and reports a write that failed.
	fn autosave(&mut self) {
		let revision = self.editor.revision();
		if revision == self.persisted {
			return;
		}
		self.persisted = revision;
		let document = self.editor.session().document();
		#[cfg(target_arch = "wasm32")]
		crate::web::save(&document);
		self.file.observe(&document);
		if let Some(autosave) = &self.autosave {
			autosave.submit(document);
		}
	}

	/// Reports an autosave write that failed since the last frame.
	fn report_autosave_failure(&mut self) {
		let Some(autosave) = &self.autosave else {
			return;
		};
		if let Some(error) = autosave.take_failure() {
			self.notice = Some(
				Notice::error(format!("cannot autosave {}: {error}", autosave.path().display()))
					.with_hint("Save the blueprint to a file of your own."),
			);
		}
	}

	/// Queues the latest change and waits for the autosave to reach the disk, before the app ends.
	fn flush_autosave(&mut self) {
		self.autosave();
		if let Some(autosave) = &self.autosave {
			autosave.flush();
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
	pub(crate) fn problem(&self) -> Option<Problem<'_>> {
		if let Some(notice) = &self.notice {
			return Some(Problem::Notice(notice));
		}
		self.editor.error_info().map(Problem::Error)
	}

	/// The title of the file with a dirty marker.
	pub(crate) fn title(&self) -> String {
		self.file.title()
	}

	/// Whether the MCP server an agent connects to is running.
	pub(crate) fn agent_server(&self) -> bool {
		#[cfg(not(target_arch = "wasm32"))]
		{
			self.mcp.is_some()
		}
		#[cfg(target_arch = "wasm32")]
		{
			false
		}
	}

	/// Runs a file or window command from the keymap; true when the chord was one.
	pub(super) fn file_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
		let Some((key, mods)) = key_of(ev) else {
			return false;
		};
		match self.editor.command_for(key, mods) {
			Some(Command::New) => self.new_blueprint(),
			Some(Command::Open) => self.open_blueprint(tx),
			Some(Command::Save) => self.save_blueprint(tx),
			Some(Command::SaveAs) => self.save_blueprint_as(tx),
			Some(Command::Settings) => self.open_settings(),
			Some(Command::TogglePanel(panel)) => self.shell.toggle(panel),
			_ => return false,
		}
		true
	}

	/// Whether the session may be replaced. Unsaved changes block it, and the notice says so.
	pub(crate) fn may_replace(&mut self) -> bool {
		let dirty = self.file.is_dirty();
		if dirty {
			self.notice = Some(
				Notice::warning("Unsaved changes: save first")
					.with_hint("Save before opening another blueprint."),
			);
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
			Err(error) => self.notice = Some(Notice::error(error.to_string())),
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
		#[cfg(target_arch = "wasm32")]
		{
			let _ = tx;
			self.notice = Some(
				Notice::warning("The browser keeps the blueprint in this tab")
					.with_hint("Reload the page to get it back, or paste a Share code to replace it."),
			);
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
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
					Err(error) => s.notice = Some(Notice::error(error.to_string())),
				},
			);
		}
	}

	/// Opens a file from the recent list, as File > Open does.
	#[cfg(not(target_arch = "wasm32"))]
	fn open_recent(&mut self, path: PathBuf) {
		if self.may_replace() {
			self.load(path);
		}
	}

	/// The Open button's menu: the file dialog, then the recent files.
	#[cfg(not(target_arch = "wasm32"))]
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
			(
				"help-step-10s",
				"Advance ten seconds",
				Command::TickStep(10 * u64::from(protogrid_core::sim::TICKS_PER_SECOND)),
			),
			(
				"help-step-1m",
				"Advance one minute",
				Command::TickStep(60 * u64::from(protogrid_core::sim::TICKS_PER_SECOND)),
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
					if matches!(command, Command::Settings) {
						s.open_settings();
					} else {
						s.editor.handle(Event::Command(command.clone()));
					}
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
		#[cfg(target_arch = "wasm32")]
		{
			self.download_blueprint();
			quit_when_saved(self, tx);
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			match self.file.path().map(Path::to_path_buf) {
				Some(path) => {
					self.write(path);
					quit_when_saved(self, tx);
				}
				None => self.save_blueprint_as_then(tx, quit_when_saved),
			}
		}
	}

	#[cfg(not(target_arch = "wasm32"))]
	fn load(&mut self, path: PathBuf) {
		let catalog = self.editor.session().shared_catalog();
		match persist::load(&path, catalog) {
			Ok((session, sheet)) => self.show(session, sheet, Some(path)),
			Err(error) => {
				self.notice = Some(
					Notice::error(format!("cannot open {}: {error}", path.display()))
						.with_hint("Check the path and the blueprint version."),
				)
			}
		}
	}

	fn save_blueprint(&mut self, tx: &mut Tx) {
		#[cfg(target_arch = "wasm32")]
		{
			let _ = tx;
			self.download_blueprint();
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			match self.file.path().map(Path::to_path_buf) {
				Some(path) => self.write(path),
				None => self.save_blueprint_as(tx),
			}
		}
	}

	fn save_blueprint_as(&mut self, tx: &mut Tx) {
		#[cfg(target_arch = "wasm32")]
		{
			let _ = tx;
			self.download_blueprint();
		}
		#[cfg(not(target_arch = "wasm32"))]
		{
			self.save_blueprint_as_then(tx, |_, _| {});
		}
	}

	/// Hands the blueprint to the browser as a JSON download, the closest a tab has to Save As.
	#[cfg(target_arch = "wasm32")]
	fn download_blueprint(&mut self) {
		let document = self.editor.session().document();
		match document.to_json() {
			Ok(json) => {
				crate::web::download("blueprint.json", "application/json", json.as_bytes());
				self.notice = Some(
					Notice::warning("Blueprint downloaded")
						.with_hint("The browser also keeps a copy in this tab."),
				);
			}
			Err(error) => self.notice = Some(Notice::error(format!("cannot write the blueprint: {error}"))),
		}
	}

	/// Asks where to save, writes the blueprint there, and then runs `after`.
	#[cfg(not(target_arch = "wasm32"))]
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
				Err(error) => s.notice = Some(Notice::error(error.to_string())),
			},
		);
	}

	#[cfg(not(target_arch = "wasm32"))]
	fn write(&mut self, path: PathBuf) {
		let document = self.editor.session().document();
		match persist::save(&path, &document) {
			Ok(()) => {
				self.recent.touch(path.clone());
				self.file.settle(Some(path), document);
				self.notice = None;
			}
			Err(error) => {
				self.notice = Some(
					Notice::error(format!("cannot save {}: {error}", path.display()))
						.with_hint("Check the path and the blueprint version."),
				)
			}
		}
	}
}

#[cfg(not(target_arch = "wasm32"))]
fn recent_title(path: &Path) -> String {
	let name = path
		.file_name()
		.map_or_else(String::new, |name| name.to_string_lossy().into_owned());
	match path.parent().and_then(Path::file_name) {
		Some(folder) => format!("{name} — {}", folder.to_string_lossy()),
		None => name,
	}
}

/// Quits without saving the file, after the autosave has caught up with the session.
pub(crate) fn discard_and_quit(s: &mut State, tx: &mut Tx) {
	s.flush_autosave();
	tx.quit();
}

fn quit_when_saved(s: &mut State, tx: &mut Tx) {
	if !s.file.is_dirty() {
		s.flush_autosave();
		tx.quit();
	}
}

/// Rune's hook for the window's close button: unsaved changes keep it open behind a dialog.
pub fn close_request(s: &mut State, _: &mut Tx) -> CloseResponse {
	if s.may_leave() {
		s.flush_autosave();
		CloseResponse::Close
	} else {
		CloseResponse::Defer
	}
}

/// Rune's hook for the application's Quit (macOS), asked like [`close_request`].
pub fn quit_request(s: &mut State, _: &mut Tx) -> QuitResponse {
	if s.may_leave() {
		s.flush_autosave();
		QuitResponse::Quit
	} else {
		QuitResponse::Defer
	}
}

/// The autosaved blueprint in place of the blank one, when there is an autosave that reads back.
pub(super) fn restore_autosave(
	blank: Session,
	sheet: SheetId,
	autosave: Option<&Path>,
) -> (Session, SheetId) {
	let catalog = blank.shared_catalog();
	let restored = autosave.and_then(|path| persist::restore(path, catalog));
	restored.unwrap_or((blank, sheet))
}
