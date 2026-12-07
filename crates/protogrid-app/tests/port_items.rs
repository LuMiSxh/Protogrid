// SPDX-License-Identifier: MPL-2.0
//! A PAC's output ports are each set to an item from its toolbar card, outside the simulation.

mod support;

use std::collections::BTreeMap;

use protogrid_core::catalog::ItemId;
use rune::PointerButton;
use support::*;

const FIRST: &str = "ferrium_powder";
const SECOND: &str = "ferrium";

fn press(rt: &mut rune::Runtime<protogrid_app::app::State>, key: &str) {
	let [x, y, w, h] = rect_of(rt, key);
	click_at(rt, (x + w / 2.0, y + h / 2.0), PointerButton::Primary);
}

fn port_items(rt: &rune::Runtime<protogrid_app::app::State>) -> BTreeMap<usize, ItemId> {
	let editor = rt.state.editor();
	let id = editor.scene().facilities()[0].id;
	let session = editor.session();
	let blueprint = session.blueprint();
	let (_, placed) = blueprint.facility(id).expect("the PAC is placed");
	placed.settings.port_items.clone()
}

#[test]
fn two_output_ports_of_a_pac_take_different_items_from_the_card_and_undo_one_at_a_time() {
	let mut rt = plain_runtime();
	command_key(&mut rt, 'k', cmd());
	rt.paste("automation_core");
	rt.frame(DT);
	rt.pointer_leave();
	rt.frame(DT);
	rt.pointer_move(700.0, 400.0);
	rt.frame(DT);
	place(&mut rt, "automation_core", 12, 12);

	press(&mut rt, "toolbar-outlet-14-open");
	rt.paste("Ferrium Powder");
	rt.frame(DT);
	press(&mut rt, &format!("toolbar-item-{FIRST}"));
	press(&mut rt, "toolbar-outlet-17-open");
	rt.paste("Ferrium");
	rt.frame(DT);
	press(&mut rt, &format!("toolbar-item-{SECOND}"));
	assert_eq!(
		port_items(&rt),
		BTreeMap::from([(14, ItemId(FIRST.into())), (17, ItemId(SECOND.into()))])
	);

	command_key(&mut rt, 'z', cmd());
	assert_eq!(port_items(&rt), BTreeMap::from([(14, ItemId(FIRST.into()))]));
}
