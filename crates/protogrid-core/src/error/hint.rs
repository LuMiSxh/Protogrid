// SPDX-License-Identifier: MPL-2.0
//! The next useful action for each error, shown beside its message.

use super::Error;

impl Error {
	/// The next useful action, when there is a clear one.
	pub fn hint(&self) -> Option<&'static str> {
		match self {
			Self::UnknownSheet(_)
			| Self::UnknownFacility(_)
			| Self::UnknownConduit(_)
			| Self::UnknownComment(_)
			| Self::UnknownBuilding(_)
			| Self::UnknownRecipe(_)
			| Self::UnknownItem(_) => Some("Search the catalog and the current blueprint for a current id."),
			Self::LastSheet => Some("Add another sheet before removing this one."),
			Self::InvalidSheetSize { .. } => {
				Some("Choose a positive size with a margin smaller than half the shorter side.")
			}
			Self::InvalidFocus { .. } => Some("Give a non-empty area inside the sheet."),
			Self::RecipeNotForBuilding { .. }
			| Self::TooManyRecipes { .. }
			| Self::DuplicateRecipe { .. }
			| Self::NotAVariant { .. }
			| Self::VariantLacksPorts { .. }
			| Self::VariantLosesPort { .. } => Some("Choose a recipe and variant this facility supports."),
			Self::InvalidRate { .. }
			| Self::InvalidPrime { .. }
			| Self::RateAboveLane { .. }
			| Self::RateFromData(_)
			| Self::IllegalLimit { .. } => Some("Check the rate against the source's item and lane limit."),
			Self::InvalidSupply { .. } => Some("Check the item and give a finite rate of zero or more."),
			Self::InvalidStorageMode { .. } => Some("Only a Protocol Stash can hold its contents locally."),
			Self::InvalidPortItem { .. } => {
				Some("Choose an output belt port of a Depot Store or Depot Unloader and a solid item.")
			}
			Self::NotAGas(_) | Self::EnvironmentNotForFacility { .. } => {
				Some("Choose a gas this unit can disperse.")
			}
			Self::NotASource(_)
			| Self::NotConfigurable(_)
			| Self::ItemNotExtractable { .. }
			| Self::ItemNotForLayer { .. } => Some("Check the building's ports and settings."),
			Self::UnknownPort { .. }
			| Self::UnknownClipFacility(_)
			| Self::OutOfSheet { .. }
			| Self::MixedSheets => Some("Check the target sheet and the building's ports."),
			Self::NotAFormationForge(_)
			| Self::UnknownFormationSlot { .. }
			| Self::EquilibriumNotSettable { .. } => {
				Some("Pick a forge of luminance, one of its slots, and the Luminous or Turbid kind.")
			}
			Self::ArrayOutOfBounds { .. } => Some("Move the forge so its array lies inside the AIC area."),
			Self::ArrayBlocked { .. } => {
				Some("Move the forge or the facility in between; an array covers only clear ground.")
			}
			Self::ArrayOverlap { .. } => {
				Some("Line the forges up so their arrays share every tile or none at all.")
			}
			Self::Overlap { .. }
			| Self::BlockedByFacility { .. }
			| Self::TileOccupied { .. }
			| Self::BridgeBend { .. }
			| Self::BridgeAxisTaken { .. } => Some("Move one of them or route around the tile."),
			Self::PortsTouch { .. } => Some(
				"Add a belt or pipe tile between the production ports, or use a splitter, converger, bridge or control port.",
			),
			Self::DepotNeedsBus { .. } | Self::DepotFacesBus { .. } => {
				Some("Place the depot part beside a Depot Bus with its belt port clear of the bus.")
			}
			Self::DepotSectionNeedsLink { .. } => {
				Some("Touch a Depot Bus Port, or a Depot Bus Section that chains back to one.")
			}
			Self::WrongFlow { .. }
			| Self::WrongLayer { .. }
			| Self::PortBusy { .. }
			| Self::EndpointMismatch { .. }
			| Self::EndOccupied { .. }
			| Self::NotInsertable { .. }
			| Self::SelfJoin(_)
			| Self::JoinLayers { .. }
			| Self::NotOnConduit { .. }
			| Self::PortOccupied { .. }
			| Self::SameFlow { .. }
			| Self::LayerMismatch { .. } => Some("Connect an output to an input on the same layer."),
			Self::NoRoute { .. } => Some("Add a bridge at the crossing or choose another path."),
			Self::RepeatedWaypoint { .. } => {
				Some("List each waypoint once, and keep it off the start and end tiles of the route.")
			}
			Self::RouteTooLong { .. } => {
				Some("Raise max_length, drop a waypoint, or move the ports closer together.")
			}
			Self::UnknownUnderground { .. }
			| Self::PortPaired { .. }
			| Self::FacilityPaired { .. }
			| Self::NotUndergroundRole { .. }
			| Self::UndergroundTier { .. }
			| Self::UndergroundLanes { .. }
			| Self::UndergroundTooLong { .. } => {
				Some("Link an inlet to an outlet of the same tier and within the length limit.")
			}
			Self::UnsupportedVersion { .. }
			| Self::CatalogMismatch { .. }
			| Self::Path(_)
			| Self::Json(_) => Some("Check the file and the catalog version."),
			Self::InBatch { source, .. } => source.hint(),
			Self::NothingToUndo | Self::NothingToRedo => None,
		}
	}
}
