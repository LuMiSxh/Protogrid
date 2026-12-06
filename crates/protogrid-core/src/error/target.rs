// SPDX-License-Identifier: MPL-2.0
//! The diagnostic targets and the small details each error reports.

use std::collections::BTreeMap;

use super::{DiagnosticTarget, Error};
use crate::model::PortRef;

impl Error {
	/// The things an error points at, for selection and highlighting.
	pub fn targets(&self) -> Vec<DiagnosticTarget> {
		let mut targets = Vec::new();
		match self {
			Self::UnknownSheet(sheet) => targets.push(DiagnosticTarget::Sheet(*sheet)),
			Self::InvalidSheetSize { sheet, .. } | Self::InvalidFocus { sheet, .. } => {
				targets.push(DiagnosticTarget::Sheet(*sheet))
			}
			Self::UnknownFacility(facility)
			| Self::InvalidRate { facility, .. }
			| Self::InvalidPrime { facility, .. }
			| Self::NotASource(facility)
			| Self::NotConfigurable(facility)
			| Self::RateFromData(facility)
			| Self::FacilityPaired { facility }
			| Self::UnknownUnderground { facility } => targets.push(DiagnosticTarget::Facility(*facility)),
			Self::UnknownConduit(conduit) | Self::SelfJoin(conduit) | Self::EndOccupied { conduit, .. } => {
				targets.push(DiagnosticTarget::Conduit(*conduit))
			}
			Self::DepotNeedsBus { facility }
			| Self::DepotFacesBus { facility }
			| Self::DepotSectionNeedsLink { facility } => targets.push(DiagnosticTarget::Facility(*facility)),
			Self::UnknownComment(comment) => targets.push(DiagnosticTarget::Comment(*comment)),
			Self::UnknownBuilding(building) => targets.push(DiagnosticTarget::Building(building.clone())),
			Self::UnknownRecipe(recipe) => targets.push(DiagnosticTarget::Recipe(recipe.clone())),
			Self::RecipeNotForBuilding { facility, recipe, .. } => {
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Recipe(recipe.clone()));
			}
			Self::TooManyRecipes { facility, .. } => targets.push(DiagnosticTarget::Facility(*facility)),
			Self::DuplicateRecipe { facility, recipe, .. } => {
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Recipe(recipe.clone()));
			}
			Self::NotAVariant { facility, building }
			| Self::VariantLosesPort {
				facility, building, ..
			} => {
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Building(building.clone()));
			}
			Self::VariantLacksPorts {
				facility,
				building,
				recipe,
			} => {
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Building(building.clone()));
				targets.push(DiagnosticTarget::Recipe(recipe.clone()));
			}
			Self::UnknownItem(item) | Self::NotAGas(item) | Self::InvalidSupply { item, .. } => {
				targets.push(DiagnosticTarget::Item(item.clone()))
			}
			Self::InvalidStorageMode { facility, .. } => targets.push(DiagnosticTarget::Facility(*facility)),
			Self::InvalidPortItem {
				facility, port, item, ..
			} => {
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Port(PortRef {
					facility: *facility,
					port: *port,
				}));
				targets.push(DiagnosticTarget::Item(item.clone()));
			}
			Self::EnvironmentNotForFacility { facility, gas } => {
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Item(gas.clone()));
			}
			Self::ItemNotExtractable { facility, item } | Self::ItemNotForLayer { facility, item, .. } => {
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Item(item.clone()));
			}
			Self::RateAboveLane { facility, .. } | Self::IllegalLimit { facility, .. } => {
				targets.push(DiagnosticTarget::Facility(*facility))
			}
			Self::UnknownPort { facility, port } => {
				targets.push(DiagnosticTarget::Port(PortRef {
					facility: *facility,
					port: *port,
				}));
			}
			Self::OutOfSheet { tile, .. } | Self::NotOnConduit { tile, .. } => {
				targets.push(DiagnosticTarget::Tile(*tile))
			}
			Self::NotAFormationForge(facility)
			| Self::EquilibriumNotSettable { facility, .. }
			| Self::UnknownFormationSlot { facility, .. } => {
				targets.push(DiagnosticTarget::Facility(*facility));
			}
			Self::ArrayOutOfBounds { sheet, facility, .. } => {
				targets.push(DiagnosticTarget::Sheet(*sheet));
				targets.push(DiagnosticTarget::Facility(*facility));
			}
			Self::ArrayBlocked {
				facility, blocker, ..
			} => {
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Facility(*blocker));
			}
			Self::ArrayOverlap { first, second } => {
				targets.push(DiagnosticTarget::Facility(*first));
				targets.push(DiagnosticTarget::Facility(*second));
			}
			Self::BridgeBend { conduit, tile } => {
				targets.push(DiagnosticTarget::Conduit(*conduit));
				targets.push(DiagnosticTarget::Tile(*tile));
			}
			Self::Overlap { first, second, tile } => {
				targets.push(DiagnosticTarget::Facility(*first));
				targets.push(DiagnosticTarget::Facility(*second));
				targets.push(DiagnosticTarget::Tile(*tile));
			}
			Self::PortsTouch { first, second } => {
				targets.push(DiagnosticTarget::Port(*first));
				targets.push(DiagnosticTarget::Port(*second));
			}
			Self::BlockedByFacility {
				conduit,
				facility,
				tile,
			} => {
				targets.push(DiagnosticTarget::Conduit(*conduit));
				targets.push(DiagnosticTarget::Facility(*facility));
				targets.push(DiagnosticTarget::Tile(*tile));
			}
			Self::TileOccupied {
				first, second, tile, ..
			} => {
				targets.push(DiagnosticTarget::Conduit(*first));
				targets.push(DiagnosticTarget::Conduit(*second));
				targets.push(DiagnosticTarget::Tile(*tile));
			}
			Self::BridgeAxisTaken { first, second, tile } => {
				targets.push(DiagnosticTarget::Conduit(*first));
				targets.push(DiagnosticTarget::Conduit(*second));
				targets.push(DiagnosticTarget::Tile(*tile));
			}
			Self::WrongFlow { conduit, port, .. } | Self::WrongLayer { conduit, port, .. } => {
				targets.push(DiagnosticTarget::Conduit(*conduit));
				targets.push(DiagnosticTarget::Port(*port));
			}
			Self::PortBusy {
				port,
				existing,
				conduit,
			} => {
				targets.push(DiagnosticTarget::Port(*port));
				targets.push(DiagnosticTarget::Conduit(*existing));
				targets.push(DiagnosticTarget::Conduit(*conduit));
			}
			Self::EndpointMismatch {
				conduit, expected, ..
			} => {
				targets.push(DiagnosticTarget::Conduit(*conduit));
				targets.push(DiagnosticTarget::Tile(*expected));
			}
			Self::NotInsertable {
				conduit, building, ..
			} => {
				targets.push(DiagnosticTarget::Conduit(*conduit));
				targets.push(DiagnosticTarget::Building(building.clone()));
			}
			Self::JoinLayers { first, second } => {
				targets.push(DiagnosticTarget::Conduit(*first));
				targets.push(DiagnosticTarget::Conduit(*second));
			}
			Self::PortOccupied { port, existing } => {
				targets.push(DiagnosticTarget::Port(*port));
				targets.push(DiagnosticTarget::Conduit(*existing));
			}
			Self::SameFlow { first, second } | Self::LayerMismatch { first, second } => {
				targets.push(DiagnosticTarget::Port(*first));
				targets.push(DiagnosticTarget::Port(*second));
			}
			Self::NoRoute { from, to } | Self::RouteTooLong { from, to, .. } => {
				targets.push(DiagnosticTarget::Tile(*from));
				targets.push(DiagnosticTarget::Tile(*to));
			}
			Self::RepeatedWaypoint { tile } => targets.push(DiagnosticTarget::Tile(*tile)),
			Self::PortPaired { port } => targets.push(DiagnosticTarget::Port(*port)),
			Self::NotUndergroundRole { facility, .. } => targets.push(DiagnosticTarget::Facility(*facility)),
			Self::UndergroundTier { inlet, outlet } | Self::UndergroundLanes { inlet, outlet } => {
				targets.push(DiagnosticTarget::Facility(*inlet));
				targets.push(DiagnosticTarget::Facility(*outlet));
			}
			Self::UndergroundTooLong { inlet, outlet, .. } => {
				targets.push(DiagnosticTarget::Port(*inlet));
				targets.push(DiagnosticTarget::Port(*outlet));
			}
			Self::InBatch { source, .. } => targets = source.targets(),
			Self::UnknownClipFacility(_)
			| Self::MixedSheets
			| Self::Path(_)
			| Self::LastSheet
			| Self::NothingToUndo
			| Self::NothingToRedo
			| Self::UnsupportedVersion { .. }
			| Self::CatalogMismatch { .. }
			| Self::Json(_) => {}
		}
		targets
	}

	/// Small machine-readable extras that are not targets.
	pub fn details(&self) -> BTreeMap<&'static str, String> {
		let mut details = BTreeMap::new();
		match self {
			Self::TooManyRecipes { max, .. } => {
				details.insert("max", max.to_string());
			}
			Self::InvalidRate { rate, .. } | Self::InvalidSupply { rate, .. } => {
				details.insert("rate", rate.to_string());
			}
			Self::InvalidStorageMode { mode, .. } => {
				details.insert("mode", format!("{mode:?}"));
			}
			Self::InvalidPortItem { port, reason, .. } => {
				details.insert("port", port.to_string());
				details.insert("reason", (*reason).to_owned());
			}
			Self::RateAboveLane { rate, max, .. } => {
				details.insert("rate", rate.to_string());
				details.insert("max", max.to_string());
			}
			Self::InvalidPrime { count, max, .. } => {
				details.insert("count", count.to_string());
				details.insert("max", max.to_string());
			}
			Self::IllegalLimit { limit, step, max, .. } => {
				details.insert("limit", limit.to_string());
				details.insert("step", step.to_string());
				details.insert("max", max.to_string());
			}
			Self::ItemNotForLayer { layer, .. } | Self::WrongLayer { layer, .. } => {
				details.insert("layer", format!("{layer:?}"));
			}
			Self::TileOccupied { layer, .. } => {
				details.insert("layer", format!("{layer:?}"));
			}
			Self::NotUndergroundRole { expected, .. } => {
				details.insert("expected", format!("{expected:?}"));
			}
			Self::UndergroundTooLong { max, .. } => {
				details.insert("max", max.to_string());
			}
			Self::UnknownClipFacility(index) => {
				details.insert("index", index.to_string());
			}
			Self::UnknownFormationSlot { slot, .. } => {
				details.insert("slot", slot.to_string());
			}
			Self::ArrayOutOfBounds { slot, .. } | Self::ArrayBlocked { slot, .. } => {
				details.insert("slot", slot.to_string());
			}
			Self::EquilibriumNotSettable { kind, .. } => {
				details.insert("kind", format!("{kind:?}"));
			}
			Self::InvalidSheetSize { w, h, margin, .. } => {
				details.insert("w", w.to_string());
				details.insert("h", h.to_string());
				details.insert("margin", margin.to_string());
			}
			Self::UnsupportedVersion { found, supported } => {
				details.insert("found", found.to_string());
				details.insert("supported", supported.to_string());
			}
			Self::CatalogMismatch { found, expected } => {
				details.insert("found", found.clone());
				details.insert("expected", expected.clone());
			}
			Self::InBatch { source, .. } => details = source.details(),
			_ => {}
		}
		details
	}
}
