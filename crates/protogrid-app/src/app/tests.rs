// SPDX-License-Identifier: MPL-2.0
//! The quit and close paths must flush the last edit to the autosave before the app ends.

use std::fs;
use std::path::Path;

use rune::{CloseResponse, QuitResponse, Tx};
use tempfile::tempdir;

use protogrid_core::{Document, SheetId};

use super::{State, close_request, discard_and_quit, quit_request};
use crate::editor::bundled_session;
use crate::persist::autosave_path;

/// Renames `sheet` through the editor, the way a user's edit lands, and returns the blueprint after
/// it. No frame runs before the quit path, so the autosave has not been queued the rename yet.
fn rename(state: &mut State, sheet: SheetId) -> Document {
	state.editor.rename_sheet(sheet, "Edited".to_owned());
	state.editor().session().document()
}

/// The blueprint the autosave in `config_dir` holds.
fn autosaved(config_dir: &Path) -> Document {
	let json = fs::read_to_string(autosave_path(config_dir)).expect("the autosave is on disk");
	Document::from_json(&json).expect("the autosave reads back")
}

#[test]
fn closing_the_window_flushes_the_last_edit_to_the_autosave() {
	let dir = tempdir().expect("a temp dir");
	let mut state = State::new(Some(dir.path()));
	let edited = rename(&mut state, SheetId(1));

	assert!(matches!(
		close_request(&mut state, &mut Tx::default()),
		CloseResponse::Close
	));
	assert_eq!(autosaved(dir.path()), edited);
}

#[test]
fn quitting_the_app_flushes_the_last_edit_to_the_autosave() {
	let dir = tempdir().expect("a temp dir");
	let mut state = State::new(Some(dir.path()));
	let edited = rename(&mut state, SheetId(1));

	assert!(matches!(
		quit_request(&mut state, &mut Tx::default()),
		QuitResponse::Quit
	));
	assert_eq!(autosaved(dir.path()), edited);
}

#[test]
fn discarding_unsaved_changes_flushes_the_last_edit_to_the_autosave() {
	let dir = tempdir().expect("a temp dir");
	let mut state = State::new(Some(dir.path()));
	let edited = rename(&mut state, SheetId(1));

	discard_and_quit(&mut state, &mut Tx::default());
	assert_eq!(autosaved(dir.path()), edited);
}

#[test]
fn saving_then_quitting_flushes_the_last_edit_to_the_autosave() {
	let dir = tempdir().expect("a temp dir");
	let mut state = State::new(Some(dir.path()));
	let (session, sheet) = bundled_session().expect("the bundled catalog loads");
	state.show(session, sheet, Some(dir.path().join("blueprint.json")));
	let edited = rename(&mut state, sheet);

	state.save_and_quit(&mut Tx::default());
	assert_eq!(autosaved(dir.path()), edited);
}
