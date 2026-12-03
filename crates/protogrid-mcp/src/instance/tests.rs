// SPDX-License-Identifier: MPL-2.0

use super::*;

fn instance(token: &str) -> InstanceFile {
	InstanceFile {
		url: "http://127.0.0.1:1/mcp".to_owned(),
		token: token.to_owned(),
		version: "0.1.0".to_owned(),
	}
}

#[cfg(unix)]
#[test]
fn the_file_is_private_and_round_trips() {
	use std::os::unix::fs::PermissionsExt;
	let dir = tempfile::tempdir().expect("tempdir");
	let path = dir.path().join("protogrid").join("instance.json");
	instance("a").write_at(&path).expect("write");
	let mode = std::fs::metadata(&path).expect("metadata").permissions().mode();
	assert_eq!(mode & 0o777, 0o600);
	assert_eq!(InstanceFile::read_at(&path).expect("read"), instance("a"));
}

#[test]
fn remove_leaves_a_file_another_instance_replaced() {
	let dir = tempfile::tempdir().expect("tempdir");
	let path = dir.path().join("instance.json");
	instance("mine").write_at(&path).expect("write");
	instance("theirs").write_at(&path).expect("replace");

	instance("mine").remove_at(&path);
	assert_eq!(InstanceFile::read_at(&path).expect("kept"), instance("theirs"));
	instance("theirs").remove_at(&path);
	assert!(!path.exists());
}
