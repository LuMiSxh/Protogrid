// SPDX-License-Identifier: MPL-2.0
use std::sync::mpsc::{Receiver, Sender, channel};

use super::*;
use crate::editor::bundled_session;
use crate::persist::load;
use protogrid_core::{Op, Origin};
use tempfile::tempdir;

/// A document whose only sheet is named `name`, so two of them differ.
fn named(name: &str) -> Document {
	let (mut session, sheet) = bundled_session().expect("the bundled catalog loads");
	session
		.call(
			Origin::User,
			Op::RenameSheet {
				sheet,
				name: name.to_owned(),
			},
		)
		.expect("the sheet renames");
	session.document()
}

/// A writer that reports each write it starts, waits for a permit, then records the snapshot.
struct Gated {
	started: Receiver<()>,
	permit: Sender<()>,
	written: Receiver<Document>,
	autosaver: Autosaver,
}

fn gated() -> Gated {
	let (started_tx, started) = channel();
	let (permit, permit_rx) = channel::<()>();
	let (written_tx, written) = channel();
	let autosaver = Autosaver::with_writer(
		"unused".into(),
		|| {},
		move |document| {
			started_tx.send(()).expect("the test is listening");
			permit_rx.recv().expect("the test grants a permit");
			written_tx.send(document.clone()).expect("the test is listening");
			Ok(())
		},
	);
	Gated {
		started,
		permit,
		written,
		autosaver,
	}
}

#[test]
fn snapshots_queued_during_a_write_collapse_into_the_newest() {
	let g = gated();
	g.autosaver.submit(named("one"));
	g.started.recv().expect("the first write starts");
	g.autosaver.submit(named("two"));
	g.autosaver.submit(named("three"));
	g.permit.send(()).expect("the writer waits");
	g.permit.send(()).expect("the writer waits");
	g.autosaver.flush();
	let written: Vec<_> = g.written.try_iter().collect();
	assert_eq!(written, [named("one"), named("three")]);
}

#[test]
fn dropping_the_writer_writes_the_pending_snapshot() {
	let g = gated();
	g.autosaver.submit(named("one"));
	g.started.recv().expect("the first write starts");
	g.autosaver.submit(named("two"));
	g.permit.send(()).expect("the writer waits");
	g.permit.send(()).expect("the writer waits");
	let Gated {
		autosaver, written, ..
	} = g;
	drop(autosaver);
	let written: Vec<_> = written.try_iter().collect();
	assert_eq!(written, [named("one"), named("two")]);
}

#[test]
fn a_failed_write_is_reported_once() {
	let autosaver = Autosaver::with_writer("unused".into(), || {}, |_| Err(Error::NoSheet));
	autosaver.submit(named("one"));
	autosaver.flush();
	assert_eq!(
		autosaver.take_failure().as_deref(),
		Some("the blueprint has no sheet")
	);
	assert_eq!(autosaver.take_failure(), None);
}

#[test]
fn the_writer_puts_the_latest_snapshot_in_the_file() {
	let dir = tempdir().expect("a temp dir");
	let path = dir.path().join("nested").join("autosave.json");
	let autosaver = Autosaver::open(path.clone(), || {});
	autosaver.submit(named("one"));
	autosaver.submit(named("two"));
	autosaver.flush();
	let (session, _) = load(
		&path,
		Arc::new(protogrid_core::catalog::Catalog::bundled().expect("catalog")),
	)
	.expect("the autosave reads back");
	assert_eq!(session.document(), named("two"));
}

#[test]
fn a_failure_is_stored_before_the_wake_runs() {
	let (woken_tx, woken) = channel();
	let (looked_tx, looked) = channel();
	let autosaver = Autosaver::with_writer(
		"unused".into(),
		move || {
			woken_tx.send(()).expect("the test is listening");
			looked.recv().expect("the test looks");
		},
		|_| Err(Error::NoSheet),
	);
	autosaver.submit(named("one"));
	woken.recv().expect("the writer wakes after the failure");
	let failure = autosaver.take_failure();
	looked_tx.send(()).expect("the writer waits");
	assert_eq!(failure.as_deref(), Some("the blueprint has no sheet"));
}
