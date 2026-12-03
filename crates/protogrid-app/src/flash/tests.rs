// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn the_pulse_is_lit_dark_lit_dark_then_over() {
	let at = |t: f64| pulse_at(t);
	assert_eq!(at(0.0), Some(Pulse::Lit));
	assert_eq!(at(0.149), Some(Pulse::Lit));
	assert_eq!(at(0.15), Some(Pulse::Dark));
	assert_eq!(at(0.31), Some(Pulse::Lit));
	assert_eq!(at(0.59), Some(Pulse::Dark));
	assert_eq!(at(0.6), None);
	assert_eq!(at(-0.1), None);
}

#[test]
fn a_flash_starts_on_its_first_frame_and_clears_when_over() {
	let mut flash = Flash::default();
	flash.absorb(&[Outcome {
		facilities: vec![FacilityId(2)],
		..Outcome::default()
	}]);
	assert!(flash.active());
	flash.advance(100.0);
	assert_eq!(flash.pulse(), Some(Pulse::Lit));
	flash.advance(100.2);
	assert_eq!(flash.pulse(), Some(Pulse::Dark));
	flash.advance(100.61);
	assert!(!flash.active());
	assert_eq!(flash.pulse(), None);
}
