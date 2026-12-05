// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn the_docks_start_expanded_and_toggle_closed_and_open() {
	let mut shell = Shell::default();
	assert!(shell.is_open(Panel::Palette));
	assert!(shell.is_open(Panel::Plan));
	assert!(shell.is_open(Panel::Controls));

	shell.toggle(Panel::Palette);
	assert!(!shell.is_open(Panel::Palette));
	assert!(shell.is_open(Panel::Plan));

	shell.toggle(Panel::Palette);
	assert!(shell.is_open(Panel::Palette));
}

#[test]
fn a_right_tab_switches_in_place_or_collapses_when_it_is_already_active() {
	let mut shell = Shell::default();
	shell.toggle(Panel::Sheet);
	assert_eq!(shell.tab(), Panel::Sheet);
	assert!(shell.is_open(Panel::Sheet));
	assert!(!shell.is_open(Panel::Plan));

	shell.toggle(Panel::Sheet);
	assert!(!shell.is_open(Panel::Sheet));
	assert_eq!(shell.tab(), Panel::Sheet);

	shell.toggle(Panel::Recipes);
	assert!(shell.is_open(Panel::Recipes));
	assert_eq!(shell.tab(), Panel::Recipes);

	shell.toggle(Panel::Supply);
	assert!(shell.is_open(Panel::Supply));
	assert_eq!(shell.tab(), Panel::Supply);
	assert!(!shell.is_open(Panel::Recipes));

	shell.toggle(Panel::Stats);
	assert!(shell.is_open(Panel::Stats));
	assert_eq!(shell.tab(), Panel::Stats);
	assert!(!shell.is_open(Panel::Supply));
}

#[test]
fn the_right_tabs_sit_supply_between_recipes_and_sheet() {
	assert_eq!(
		RIGHT_TABS,
		[
			Panel::Plan,
			Panel::Recipes,
			Panel::Supply,
			Panel::Stats,
			Panel::Sheet,
			Panel::Layers,
		]
	);
	assert_eq!(title(Panel::Supply), "Supply");
	assert_eq!(key(Panel::Supply), "supply");
	assert_eq!(title(Panel::Stats), "Stats");
	assert_eq!(key(Panel::Stats), "stats");
}

#[test]
fn the_status_bar_toggles_on_its_own() {
	let mut shell = Shell::default();
	shell.toggle(Panel::Controls);
	assert!(!shell.is_open(Panel::Controls));
	assert!(shell.is_open(Panel::Palette));
	assert!(shell.is_open(Panel::Plan));
}
