// SPDX-License-Identifier: MPL-2.0
//! Share codes: the dialog that shows the blueprint's Protogrid code with a copy button, and the one
//! that reads a pasted code in as the blueprint.

use std::sync::Arc;

use protogrid_core::Blueprint;
use protogrid_core::catalog::Catalog;
use protogrid_core::codec::{self, APP_VERSION, CodecError, SHARE_VERSION};
use protogrid_core::{Session, SheetId};
use rune::{El, TextEdit, Tx, col, el, row, text};

use crate::app::State;
use crate::persist;
use crate::ui::{self, colors};

/// The dialog open over the editor, if any.
pub enum Dialog {
	/// The whole blueprint as a share code, or why it has none.
	Share {
		code: Result<String, CodecError>,
		summary: Summary,
	},
	/// The code field, and why the last import failed.
	Import { error: Option<String> },
	/// The window is closing with changes that were never saved.
	Unsaved,
}

/// What the code carries, shown above it so the user knows nothing is dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
	pub(crate) sheets: usize,
	pub(crate) facilities: usize,
	pub(crate) spawners: usize,
	pub(crate) conduits: usize,
	pub(crate) comments: usize,
	pub(crate) sources: usize,
	pub(crate) primes: usize,
	pub(crate) catalog: String,
}

impl Summary {
	fn of(blueprint: &Blueprint, catalog: &Catalog) -> Self {
		let mut summary = Self {
			catalog: catalog.version.clone(),
			sources: blueprint.scenario().sources.len(),
			primes: blueprint.scenario().primes.len(),
			..Self::default()
		};
		for sheet in blueprint.sheets().values() {
			summary.sheets += 1;
			summary.facilities += sheet.facilities.len();
			summary.conduits += sheet.conduits.len();
			summary.comments += sheet.comments.len();
			summary.spawners += sheet
				.facilities
				.values()
				.filter(|facility| {
					catalog
						.building(&facility.building)
						.is_some_and(|def| def.sim_only)
				})
				.count();
		}
		summary
	}
}

const DIALOG_W: f32 = 440.0;
/// Where a dialog sits: a little down from the top bar, at the left.
const DIALOG_LEFT: f32 = 300.0;
const DIALOG_TOP: f32 = 64.0;
/// Tall enough for a few lines of code, short enough to leave the canvas visible.
const CODE_HEIGHT: f32 = 116.0;

impl State {
	/// Opens the share dialog with the code of the whole blueprint.
	pub(crate) fn open_share(&mut self) {
		let session = self.editor.session();
		let code = codec::encode(&session.document());
		let summary = Summary::of(session.blueprint(), self.editor.catalog());
		self.dialog = Some(Dialog::Share { code, summary });
	}

	/// Opens the import dialog with an empty code field.
	pub(crate) fn open_import(&mut self) {
		self.code = TextEdit::new("");
		self.dialog = Some(Dialog::Import { error: None });
	}

	/// Opens the pasted code as the blueprint, as File > Open does. Unsaved changes block it, and the
	/// dialog then stays up with the status bar saying why.
	pub(crate) fn import_code(&mut self) {
		if !self.may_replace() {
			return;
		}
		let catalog = self.editor.session().shared_catalog();
		match import(&self.code.text, catalog) {
			Ok((session, sheet)) => {
				self.dialog = None;
				self.show(session, sheet, None);
			}
			Err(error) => {
				self.dialog = Some(Dialog::Import {
					error: Some(error.to_string()),
				})
			}
		}
	}
}

/// Reads the share code `code` as a blueprint on `catalog`, and the sheet to show: its first.
pub fn import(code: &str, catalog: Arc<Catalog>) -> Result<(Session, SheetId), persist::Error> {
	let document = codec::decode(code)?;
	persist::open(document, catalog)
}

/// The open dialog, or an empty element while none is open.
pub fn dialog(s: &State) -> El {
	match &s.dialog {
		None => el(),
		Some(Dialog::Share { code, summary }) => share_card(code, summary),
		Some(Dialog::Import { error }) => import_card(s, error.as_deref()),
		Some(Dialog::Unsaved) => unsaved_card(),
	}
}

fn share_card(code: &Result<String, CodecError>, summary: &Summary) -> El {
	let body = match code {
		Ok(code) => ui::matte(ui::radius::SM).padding(8.0).child(ui::scroll_list(
			col().w_full().min_h(0.0).child(
				text(code.clone())
					.font(ui::LABEL)
					.color(colors().text)
					.selectable(true)
					.wrap_anywhere(),
			),
			CODE_HEIGHT,
		)),
		Err(error) => error_text(error.to_string()),
	};
	let copy = code
		.is_ok()
		.then(|| ui::button("share-copy", "Copy code").on_press_tx(copy_share));
	card("share-dialog", "Share blueprint")
		.child(
			ui::label(
				"A Protogrid code carries the whole blueprint: every sheet, facility, belt and pipe, Spawner, source rate and primed start. Only Protogrid can open it.",
			)
			.w_full()
			.wrap_anywhere(),
		)
		.child(version_line(summary))
		.child(summary_line(summary))
		.child(body)
		.child(row().gap(8.0).child(ui::spacer()).children(copy).child(close()))
}

/// The versions a code was checked against, so a user can see an import mismatch coming.
fn version_line(summary: &Summary) -> El {
	text(format!(
		"Protogrid {APP_VERSION} · share format {SHARE_VERSION} · catalog {}",
		summary.catalog
	))
	.font(ui::LABEL)
	.color(colors().dim)
}

/// What the code carries, in one quiet line.
fn summary_line(summary: &Summary) -> El {
	let mut parts = vec![
		plural(summary.sheets, "sheet", "sheets"),
		plural(summary.facilities, "facility", "facilities"),
		plural(summary.conduits, "belt or pipe run", "belt and pipe runs"),
	];
	if summary.spawners > 0 {
		parts.push(plural(summary.spawners, "Spawner", "Spawners"));
	}
	if summary.sources > 0 {
		parts.push(plural(summary.sources, "source rate", "source rates"));
	}
	if summary.primes > 0 {
		parts.push(plural(summary.primes, "primed start", "primed starts"));
	}
	if summary.comments > 0 {
		parts.push(plural(summary.comments, "note", "notes"));
	}
	text(parts.join(" · "))
		.font(ui::LABEL)
		.color(colors().dim)
		.wrap_anywhere()
}

fn plural(count: usize, one: &str, many: &str) -> String {
	match count {
		1 => format!("1 {one}"),
		count => format!("{count} {many}"),
	}
}

/// Asks what to do with the changes before the window closes, centred over the app with the accent
/// border. A click outside or Escape keeps the window.
fn unsaved_card() -> El {
	let c = colors();
	el().key("unsaved-overlay")
		.absolute(0.0, 0.0)
		.w_full()
		.h_full()
		.center()
		.child(
			ui::glass(ui::radius::LG)
				.key("unsaved-dialog")
				.role("dialog")
				.label("Unsaved changes")
				.w(DIALOG_W)
				.padding(12.0)
				.gap(8.0)
				.border_gradient(1.0, c.accent, c.accent.alpha(0.35))
				.modal(true, |s: &mut State| s.dialog = None)
				.child(ui::heading("Unsaved changes"))
				.child(ui::label("The blueprint has changes that were never saved."))
				.child(
					row()
						.gap(8.0)
						.child(ui::button("unsaved-save", "Save").on_press_tx(
							|s: &mut State, tx: &mut Tx| {
								s.save_and_quit(tx);
							},
						))
						.child(ui::button_danger("unsaved-discard", "Discard").on_press_tx(
							|_: &mut State, tx: &mut Tx| {
								tx.quit();
							},
						))
						.child(
							ui::button("unsaved-cancel", "Cancel").on_press(|s: &mut State| s.dialog = None),
						),
				),
		)
}

fn import_card(s: &State, error: Option<&str>) -> El {
	let field = ui::framed(
		ui::input(
			&s.code,
			"import-code",
			"Share code",
			"Paste a Protogrid share code",
		)
		.on_edit(|s: &mut State| &mut s.code),
	);
	let card = card("import-dialog", "Import blueprint")
		.child(
			ui::label(
				"Paste a Protogrid share code. The blueprint replaces the open one, as File > Open does.",
			)
			.w_full()
			.wrap_anywhere(),
		)
		.child(field)
		.child(ui::button("import-confirm", "Import").on_press(|s: &mut State| s.import_code()))
		.child(close());
	match error {
		Some(error) => card.child(error_text(error.to_owned())),
		None => card,
	}
}

/// Copies the share code to the clipboard.
fn copy_share(s: &mut State, tx: &mut Tx) {
	if let Some(Dialog::Share { code: Ok(code), .. }) = &s.dialog {
		tx.copy(code.as_str());
	}
}

/// A dialog box that a click outside or Escape closes.
fn card(key: &str, label: &str) -> El {
	ui::glass(ui::radius::LG)
		.key(key)
		.role("dialog")
		.label(label)
		.absolute(DIALOG_LEFT, DIALOG_TOP)
		.w(DIALOG_W)
		.padding(12.0)
		.gap(8.0)
		.modal(true, |s: &mut State| s.dialog = None)
}

fn close() -> El {
	ui::button("dialog-close", "Close").on_press(|s: &mut State| s.dialog = None)
}

fn error_text(message: String) -> El {
	text(message)
		.font(ui::LABEL)
		.color(colors().danger)
		.wrap_anywhere()
}
