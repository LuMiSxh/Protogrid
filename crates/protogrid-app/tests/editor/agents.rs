// SPDX-License-Identifier: MPL-2.0
//! Agent edits announced through the shared session and followed by the app.

use super::*;

#[test]
fn ui_edits_are_silent_to_agents_while_agent_edits_are_announced() {
	let (mut ed, changes) = editor_with_changes();
	let agent = AgentTools::new(ed.shared().clone());
	let revision = || agent.call("get_journal", json!({"since": 0})).expect("journal")["revision"].clone();

	place_unit(&mut ed, 10, 10);
	click(&mut ed, 10, 10, NONE);
	command(&mut ed, Command::Delete);
	assert_eq!(facility_count(&ed), 0);
	assert_eq!(journal_len(&ed), 2);
	assert!(changes.try_recv().is_err());
	assert_eq!(revision(), 0);

	let place =
		json!({"ops": [{"op": "place", "sheet": 1, "building": "refining_unit", "at": {"x": 30, "y": 30}}]});
	agent.call("apply_ops", place).expect("agent applies");
	assert!(matches!(changes.try_recv(), Ok(Change::Applied(_))));
	assert_eq!(revision(), 1);
}

#[test]
fn state_follows_agent_edits_without_the_editor_being_asked() {
	let (mut ed, changes) = editor_with_changes();
	place_unit(&mut ed, 10, 10);
	click(&mut ed, 10, 10, NONE);
	assert_eq!(selected(&ed), vec![A]);
	let agent = AgentTools::new(ed.shared().clone());
	let mut state = State::with_editor(ed, changes);
	assert!(!state.follow_agents());

	let ops = json!({"ops": [
		{"op": "delete", "facilities": [2]},
		{"op": "place", "sheet": 1, "building": "refining_unit", "at": {"x": 30, "y": 30}},
	]});
	agent.call("apply_ops", ops).expect("agent applies");

	assert!(state.follow_agents());
	let ed = state.editor();
	assert!(ed.scene().get(A).is_none());
	assert_eq!(facility_count(ed), 1);
	assert!(selected(ed).is_empty());
	assert!(!state.follow_agents());
}
