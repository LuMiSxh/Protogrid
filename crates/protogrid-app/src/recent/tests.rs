// SPDX-License-Identifier: MPL-2.0
use super::*;

fn recent(names: &[&str]) -> Recent {
	Recent(names.iter().map(PathBuf::from).collect())
}

#[test]
fn touching_moves_a_known_file_to_the_front_without_repeating_it() {
	let mut list = recent(&["/a", "/b", "/c"]);
	list.touch("/c".into());
	assert_eq!(list, recent(&["/c", "/a", "/b"]));
	list.touch("/d".into());
	assert_eq!(list, recent(&["/d", "/c", "/a", "/b"]));
}

#[test]
fn the_ninth_file_pushes_out_the_oldest() {
	let mut list = Recent::default();
	for n in 1..=9 {
		list.touch(format!("/f{n}").into());
	}
	assert_eq!(
		list,
		recent(&["/f9", "/f8", "/f7", "/f6", "/f5", "/f4", "/f3", "/f2"])
	);
}

#[test]
fn the_file_text_reads_back_and_a_hand_edited_one_is_cleaned() {
	let list = recent(&["/a b/c.json", "/d.json"]);
	assert_eq!(list.text(), "/a b/c.json\n/d.json\n");
	assert_eq!(Recent::parse(&list.text()), list);
	assert_eq!(Recent::parse("/x\n\n/y\n/x\n"), recent(&["/x", "/y"]));
}
