// SPDX-License-Identifier: MPL-2.0
use super::*;

fn ids(query: &str) -> Vec<String> {
	let catalog = Catalog::bundled().expect("bundled catalog parses");
	search(&catalog, query)
		.iter()
		.map(|def| def.id.0.clone())
		.collect()
}

#[test]
fn matches_names_and_ids_case_insensitively() {
	assert_eq!(ids("REFINING"), ["furnance_nop_1"]);
	assert_eq!(ids("furnance_1"), ["furnance_nop_1"]);
	assert_eq!(ids("pylon xir"), ["power_diffuser_2"]);
	assert_eq!(ids("log_pipe_conn"), ["log_pipe_connector"]);
}

#[test]
fn an_empty_query_lists_every_building_and_a_miss_none() {
	assert_eq!(ids("").len(), 57);
	assert!(ids("zzz").is_empty());
}
