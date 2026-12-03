// SPDX-License-Identifier: MPL-2.0
//! The AKEData TableCfg tables the catalog is built from.

/// One raw table. Variants are ordered as they are fetched and locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Table {
	Building,
	BuildingItem,
	GridRouter,
	LiquidRouter,
	BoxValve,
	FluidValve,
	GridConnector,
	LiquidConnector,
	I18nEn,
	FactoryItem,
	Item,
	MachineCraft,
	PowerPole,
	PowerStation,
	Miner,
	GasMiner,
}

impl Table {
	pub const ALL: [Self; 16] = [
		Self::Building,
		Self::BuildingItem,
		Self::GridRouter,
		Self::LiquidRouter,
		Self::BoxValve,
		Self::FluidValve,
		Self::GridConnector,
		Self::LiquidConnector,
		Self::I18nEn,
		Self::FactoryItem,
		Self::Item,
		Self::MachineCraft,
		Self::PowerPole,
		Self::PowerStation,
		Self::Miner,
		Self::GasMiner,
	];

	/// File stem on the AKEData server, which spells "connector" both ways.
	pub const fn name(self) -> &'static str {
		match self {
			Self::Building => "FactoryBuildingTable",
			Self::BuildingItem => "FactoryBuildingItemTable",
			Self::GridRouter => "FactoryGridRouterTable",
			Self::LiquidRouter => "FactoryLiquidRouterTable",
			Self::BoxValve => "FactoryBoxValveTable",
			Self::FluidValve => "FactoryFluidValveTable",
			Self::GridConnector => "FactoryGridConnecterTable",
			Self::LiquidConnector => "FactoryLiquidConnectorTable",
			Self::I18nEn => "I18nTextTable_EN",
			Self::FactoryItem => "FactoryItemTable",
			Self::Item => "ItemTable",
			Self::MachineCraft => "FactoryMachineCraftTable",
			Self::PowerPole => "FactoryPowerPoleTable",
			Self::PowerStation => "FactoryPowerStationTable",
			Self::Miner => "FactoryMinerTable",
			Self::GasMiner => "FactoryGasMinerTable",
		}
	}
}
