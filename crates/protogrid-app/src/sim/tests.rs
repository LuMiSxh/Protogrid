// SPDX-License-Identifier: MPL-2.0
use super::*;

#[test]
fn a_tick_conduit_line_lists_rates_or_what_a_stalled_lane_holds() {
	let catalog = Catalog::default();
	let carried = ConduitTick {
		items: Vec::new(),
		entered: BTreeMap::new().into(),
	};
	let rates = [("item_carbon", 7.56), ("item_iron_ore", 12.0)]
		.into_iter()
		.map(|(item, rate)| (ItemId(item.to_owned()), rate))
		.collect::<Vec<_>>();
	assert_eq!(
		tick_conduit_line(&catalog, Layer::Belt, &carried, &rates),
		"Belt at 65% of its lane: item_carbon 7.6, item_iron_ore 12.0 per minute"
	);
	assert_eq!(
		tick_conduit_line(&catalog, Layer::Pipe, &carried, &[]),
		"Pipe carries nothing"
	);

	let held = ConduitTick {
		items: vec![
			protogrid_core::sim::CarriedItem {
				item: ItemId("item_iron_ore".to_owned()),
				position: 0.0,
			},
			protogrid_core::sim::CarriedItem {
				item: ItemId("item_iron_ore".to_owned()),
				position: 1.0,
			},
		],
		entered: BTreeMap::new().into(),
	};
	assert_eq!(
		tick_conduit_line(&catalog, Layer::Belt, &held, &[]),
		"Belt holds item_iron_ore 2"
	);
}

#[test]
fn tick_markers_put_each_item_at_its_position() {
	let run = [[8.0, 8.0], [72.0, 8.0]];
	let conduit = ConduitTick {
		items: vec![
			protogrid_core::sim::CarriedItem {
				item: ItemId("b".to_owned()),
				position: 2.0,
			},
			protogrid_core::sim::CarriedItem {
				item: ItemId("a".to_owned()),
				position: 0.5,
			},
		],
		entered: BTreeMap::new().into(),
	};
	let found = tick_markers(&run, 4, &conduit);
	assert_eq!(
		found
			.iter()
			.map(|(marker, item)| (marker.at[0], item.0.as_str()))
			.collect::<Vec<_>>(),
		[(16.0, "a"), (40.0, "b")]
	);
}

#[test]
fn tick_markers_follow_a_corner_that_turns_into_the_facility() {
	// A source port below the first path tile, a run east, and a sink port below the last path tile:
	// the drawn polyline turns south at that corner tile, as a belt into a machine does.
	let run = [[8.0, 24.0], [8.0, 8.0], [24.0, 8.0], [40.0, 8.0], [40.0, 24.0]];
	let carried = |item: &str, position: f64| protogrid_core::sim::CarriedItem {
		item: ItemId(item.to_owned()),
		position,
	};
	let conduit = ConduitTick {
		items: vec![
			carried("a", 3.0),
			carried("b", 2.5),
			carried("c", 2.0),
			carried("d", 1.0),
			carried("e", 0.0),
		],
		entered: BTreeMap::new().into(),
	};
	let found = tick_markers(&run, 3, &conduit);
	let round = |at: [f32; 2]| [(at[0] * 100.0).round() / 100.0, (at[1] * 100.0).round() / 100.0];
	assert_eq!(
		found
			.iter()
			.map(|(marker, item)| (round(marker.at), item.0.as_str()))
			.collect::<Vec<_>>(),
		[
			([8.0, 24.0], "e"),
			([14.49, 8.15], "d"),
			([33.51, 8.15], "c"),
			([39.85, 14.49], "b"),
			([40.0, 24.0], "a"),
		]
	);
}
