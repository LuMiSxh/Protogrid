// SPDX-License-Identifier: MPL-2.0
//! Which environment providers cover which facilities.

use std::collections::{BTreeMap, BTreeSet};

use protogrid_core::catalog::ItemId;
use protogrid_core::topology::Topology;
use protogrid_core::{Op, Origin, Settings, SheetId};

mod support;

const SHEET: SheetId = SheetId(1);

fn gas(id: &str) -> ItemId {
	ItemId(id.to_owned())
}

#[test]
fn a_provider_covers_only_the_gas_chosen_in_its_settings() {
	let mut session = support::blank(60, 60);
	let oven = support::place(&mut session, SHEET, "xiranite_oven_1", (10, 10));
	let disperser = support::place(&mut session, SHEET, "vaporizer_1", (15, 7));

	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let open = Topology::new(sheet, session.catalog()).environment_cover();
	assert_eq!(
		open[&oven].keys().cloned().collect::<Vec<_>>(),
		[
			"item_gas_acid",
			"item_gas_inert",
			"item_gas_water",
			"item_gas_xiranite",
			"item_gas_xiranite_enr",
		]
		.map(gas)
	);

	session
		.call(
			Origin::User,
			Op::Configure {
				facility: disperser,
				settings: Settings {
					environment: Some(gas("item_gas_acid")),
					..Settings::default()
				},
			},
		)
		.expect("the disperser takes the environment");
	let sheet = session.blueprint().sheet(SHEET).expect("sheet");
	let chosen = Topology::new(sheet, session.catalog()).environment_cover();
	assert_eq!(
		chosen[&oven],
		BTreeMap::from([(gas("item_gas_acid"), BTreeSet::from([disperser]))])
	);
}
