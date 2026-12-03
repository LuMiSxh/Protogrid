// SPDX-License-Identifier: MPL-2.0
use super::*;

fn ids(raw: &[u32]) -> Vec<FacilityId> {
	raw.iter().map(|&id| FacilityId(id)).collect()
}

fn items(raw: &[u32]) -> Vec<Item> {
	ids(raw).into_iter().map(Item::Facility).collect()
}

#[test]
fn modes_replace_add_and_subtract() {
	let mut selection = Selection::default();
	selection.apply(&items(&[1, 2, 3]), SelectMode::Replace);
	selection.apply(&items(&[3, 4]), SelectMode::Add);
	selection.apply(&items(&[1, 9]), SelectMode::Subtract);
	assert_eq!(selection.ids(), ids(&[2, 3, 4]));
	selection.apply(&items(&[7]), SelectMode::Replace);
	assert_eq!(selection.ids(), ids(&[7]));
}
