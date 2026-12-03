// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn abnormal_statuses_take_the_one_warning_amber_and_unpowered_the_danger_red() {
	let amber = shade("#d9a13c");
	let red = shade("#ff5d5d");
	assert_eq!(tone_color(Tone::Starved), Some(amber));
	assert_eq!(tone_color(Tone::Overfed), Some(amber));
	assert_eq!(tone_color(Tone::BackedUp), Some(amber));
	assert_eq!(tone_color(Tone::Clogged), Some(amber));
	assert_eq!(tone_color(Tone::Refusing), Some(amber));
	assert_eq!(tone_color(Tone::Unpowered), Some(red));
}

#[test]
fn running_and_idle_have_no_tint() {
	assert_eq!(tone_color(Tone::Running), None);
	assert_eq!(tone_color(Tone::Idle), None);
}
