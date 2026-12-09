// SPDX-License-Identifier: MPL-2.0
//! Serde shapes of the AKEData tables, reduced to the fields the catalog needs.

use std::fmt;

use serde::Deserialize;
use serde::de::{self, Deserializer, Visitor};

/// A 64-bit localization key. AKEData writes it as a bare JSON number, so it is kept as the
/// decimal string the i18n table uses as its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextId(pub String);

impl<'de> Deserialize<'de> for TextId {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		struct IdVisitor;

		impl Visitor<'_> for IdVisitor {
			type Value = TextId;

			fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
				f.write_str("a 64-bit integer")
			}

			fn visit_i64<E: de::Error>(self, v: i64) -> Result<TextId, E> {
				Ok(TextId(v.to_string()))
			}

			fn visit_u64<E: de::Error>(self, v: u64) -> Result<TextId, E> {
				Ok(TextId(v.to_string()))
			}
		}

		deserializer.deserialize_any(IdVisitor)
	}
}

#[derive(Debug, Deserialize)]
pub struct Text {
	pub id: TextId,
}

#[derive(Debug, Deserialize)]
pub struct Vec3 {
	pub x: i32,
	pub y: i32,
	pub z: i32,
}

#[derive(Debug, Deserialize)]
pub struct Transform {
	pub position: Vec3,
	pub rotation: Vec3,
}

/// `FactoryBuildingTable` port: the transform is nested.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildingPort {
	pub is_pipe: bool,
	pub trans: Transform,
}

/// Footprint of a `FactoryBuildingTable` entry; `height` is vertical and unused.
#[derive(Debug, Deserialize)]
pub struct BuildingRange {
	pub width: i32,
	pub depth: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Building {
	pub name: Text,
	pub power_consume: u32,
	pub range: BuildingRange,
	pub input_ports: Vec<BuildingPort>,
	pub output_ports: Vec<BuildingPort>,
	/// The group the game's quick bar lists the building under, such as `source_machine`; empty for the
	/// variants without a bar slot.
	#[serde(default)]
	pub quick_bar_type: String,
}

/// FactoryPowerPoleTable entry: coverage added on each side of the footprint, on the ground plane.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerPole {
	pub range_extend: UnitRange,
}

/// FactoryPowerStationTable entry.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerStation {
	pub power_provide: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildingItem {
	pub building_id: String,
	pub item_id: String,
}

/// Footprint of a logistics unit: `y` is vertical, so the ground plane is `x` by `z`.
#[derive(Debug, Deserialize)]
pub struct UnitRange {
	pub x: i32,
	pub z: i32,
}

#[derive(Debug, Deserialize)]
pub struct UnitData {
	pub name: Text,
}

/// Port of a router, valve or connector; the layer comes from the table, not the port.
#[derive(Debug, Deserialize)]
pub struct UnitPort {
	pub position: Vec3,
	pub rotation: Vec3,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unit {
	#[serde(alias = "liquidUnitData")]
	pub grid_unit_data: UnitData,
	pub range: UnitRange,
	pub input_ports: Vec<UnitPort>,
	pub output_ports: Vec<UnitPort>,
}

/// FactoryMinerTable or FactoryGasMinerTable entry: what the extractor can take from the ground.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Miner {
	pub mineable: Vec<Mineable>,
	/// Milliseconds one mining round takes.
	pub ms_per_round: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mineable {
	pub mining_item_id: String,
	/// Items a round yields.
	pub produce_rate: u32,
}

/// FactoryItemTable entry: phaseType is 1 solid, 2 liquid or 4 gas.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FactoryItem {
	pub phase_type: u8,
}

/// ItemTable entry: the name reference, the icon key and the rarity tier.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
	pub name: Text,
	pub icon_id: String,
	/// Quality tier, `1` to `5`.
	pub rarity: u8,
	/// Inventory category; `17` marks an item that places a building.
	pub showing_type: u32,
}

#[derive(Debug, Deserialize)]
pub struct ItemCount {
	pub id: String,
	pub count: u32,
}

/// Items of one ingredient or outcome group. The game consumes or produces the group whole.
#[derive(Debug, Deserialize)]
pub struct ItemGroup {
	#[serde(rename = "group")]
	pub items: Vec<ItemCount>,
}

/// FactoryMachineCraftTable entry; totalProgress counts progress units, see convert.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Craft {
	pub machine_id: String,
	pub ingredients: Vec<ItemGroup>,
	pub outcomes: Vec<ItemGroup>,
	pub byproduct: ByProduct,
	pub total_progress: u32,
}

/// The chance-based alternative outcome of a craft, made instead of its outcomes; `id` is empty when there is none.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ByProduct {
	pub id: String,
	pub count: u32,
	/// Percent chance that a run makes the byproduct instead of the outcomes.
	pub prob: u32,
}
