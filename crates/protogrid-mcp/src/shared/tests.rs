// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use protogrid_core::catalog::Catalog;

use super::*;

#[test]
fn replacing_the_session_restarts_the_history() {
	let blank = || Session::new(Arc::new(Catalog::default()));
	let (shared, _changes) = SharedSession::new(blank(), || {});
	shared.record(Step::Undone, Change::Undone);
	assert_eq!(shared.steps_since(0), (1, Some(vec![(1, Step::Undone)])));

	shared.replace(blank());
	assert_eq!(shared.steps_since(1), (2, None));
	assert_eq!(shared.steps_since(2), (2, Some(vec![])));
}
