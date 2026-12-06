// SPDX-License-Identifier: MPL-2.0
//! The session's revision: what a holder of a copy of the blueprint compares to know it is stale.

use std::sync::Arc;

use protogrid_core::catalog::Catalog;
use protogrid_core::{Op, Origin, Session};

fn add_sheet(name: &str) -> Op {
	Op::AddSheet {
		name: name.to_owned(),
		w: 8,
		h: 8,
		margin: None,
	}
}

#[test]
fn the_revision_counts_applied_calls_undo_and_redo_but_not_refused_ones() {
	let mut session = Session::new(Arc::new(Catalog::bundled().expect("bundled catalog")));
	assert_eq!(session.revision(), 0);

	session.call(Origin::User, add_sheet("a")).expect("add");
	assert_eq!(session.revision(), 1);
	session.call(Origin::Agent, add_sheet("b")).expect("add");
	assert_eq!(session.revision(), 2);

	let refused = Op::RenameSheet {
		sheet: protogrid_core::SheetId(99),
		name: "x".to_owned(),
	};
	session.call(Origin::User, refused).expect_err("no such sheet");
	assert_eq!(session.revision(), 2);

	session.undo().expect("undo");
	assert_eq!(session.revision(), 3);
	session.redo().expect("redo");
	assert_eq!(session.revision(), 4);
	session.redo().expect_err("nothing to redo");
	assert_eq!(session.revision(), 4);
}

#[test]
fn a_succeeding_session_never_reuses_a_revision_of_the_one_it_replaces() {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let mut old = Session::new(Arc::clone(&catalog));
	old.call(Origin::User, add_sheet("a")).expect("add");
	let mut new = Session::new(catalog);
	new.succeed(&old);
	assert_eq!(new.revision(), 2);
}
