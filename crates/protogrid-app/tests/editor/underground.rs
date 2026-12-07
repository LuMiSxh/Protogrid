// SPDX-License-Identifier: MPL-2.0
//! Pairing underground inlets and outlets.

use super::*;

#[test]
fn dragging_between_underground_units_with_the_pair_tool_issues_one_pairing() {
	let mut ed = underground_row();
	command(&mut ed, Command::ArmPair);
	drag(&mut ed, (5, 5), (20, 5), NONE);
	assert_eq!(
		last_op(&ed),
		Some(Op::PairUnderground {
			inlet: LOADER,
			outlet: UNLOADER
		})
	);
	assert!(ed.pair_armed(), "the tool stays armed for the next link");
	assert_eq!(ed.scene().undergrounds().len(), 1);
}

#[test]
fn pairing_from_the_outlet_end_links_the_same_way() {
	let mut ed = underground_row();
	command(&mut ed, Command::ArmPair);
	drag(&mut ed, (20, 5), (5, 5), NONE);
	assert_eq!(
		last_op(&ed),
		Some(Op::PairUnderground {
			inlet: LOADER,
			outlet: UNLOADER
		})
	);
}

#[test]
fn the_pair_drag_marks_the_units_the_core_would_refuse_and_says_why() {
	let mut ed = underground_row();
	command(&mut ed, Command::ArmPair);
	hover(&mut ed, 5, 5);
	press(&mut ed, px(5, 5), Button::Primary, NONE);
	hover(&mut ed, 30, 5);
	let pair = ed.pair().expect("a pair drag");
	let rejected: Vec<(FacilityId, bool)> = pair
		.targets
		.iter()
		.map(|target| (target.facility, target.rejected.is_some()))
		.collect();
	assert_eq!(rejected, [(UNLOADER, false), (UNLOADER_T2, true)]);
	assert_eq!(
		pair.verdict,
		Verdict::Invalid(
			"underground inlet FacilityId(2) and outlet FacilityId(4) must be the same tier".to_owned()
		)
	);

	let steps = journal_len(&ed);
	release(&mut ed);
	assert_eq!(journal_len(&ed), steps);
	assert_eq!(
		ed.error(),
		Some("underground inlet FacilityId(2) and outlet FacilityId(4) must be the same tier")
	);
}

#[test]
fn the_pair_tool_ignores_other_buildings_and_releasing_on_open_ground() {
	let mut ed = underground_row();
	place_building(&mut ed, "fluid_pump", 40, 20);
	command(&mut ed, Command::ArmPair);
	click(&mut ed, 40, 20, NONE);
	assert!(ed.error().is_some_and(|error| error.contains("underground")));
	let steps = journal_len(&ed);
	drag(&mut ed, (5, 5), (12, 12), NONE);
	assert_eq!(journal_len(&ed), steps);
}
