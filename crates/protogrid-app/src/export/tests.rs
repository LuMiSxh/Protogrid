// SPDX-License-Identifier: MPL-2.0

use protogrid_core::calc::Rates;
use protogrid_core::catalog::ItemId;

use super::flow_rows;
use crate::editor::bundled_session;

#[test]
fn export_rows_carry_the_minute_rate_and_its_one_hour_total() {
	let (session, _) = bundled_session().expect("the bundled catalog opens a blank sheet");
	let mut rates = Rates::new();
	rates.insert(ItemId("ferrium_ore".into()), 30.0);
	rates.insert(ItemId("water".into()), 7.5);
	let rows = flow_rows(session.catalog(), &rates);
	assert_eq!(rows.iter().map(|row| row.rate).collect::<Vec<_>>(), [30.0, 7.5]);
	assert_eq!(rows[0].hour, 1800.0);
	assert_eq!(rows[1].hour, 450.0);
}

#[test]
fn export_rows_leave_out_items_the_sheet_does_not_touch() {
	let (session, _) = bundled_session().expect("the bundled catalog opens a blank sheet");
	let mut rates = Rates::new();
	rates.insert(ItemId("ferrium_ore".into()), 0.0);
	rates.insert(ItemId("water".into()), 12.0);
	let rows = flow_rows(session.catalog(), &rates);
	assert_eq!(rows.len(), 1);
	assert_eq!(rows[0].rate, 12.0);
	assert_eq!(rows[0].hour, 720.0);
}
