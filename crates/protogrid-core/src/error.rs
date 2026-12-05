// SPDX-License-Identifier: MPL-2.0
//! The errors every session call can return.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::catalog::{BuildingId, Flow, FormationKind, ItemId, Layer, Logistics, RecipeId};

use crate::geometry::{Rect, Tile};
use crate::model::{CommentId, ConduitEnd, ConduitId, FacilityId, PortRef, SheetId, StorageMode};
use crate::path::PathError;

/// What a diagnostic points at, so the UI can select, reveal or highlight it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticTarget {
	Sheet(SheetId),
	Facility(FacilityId),
	Conduit(ConduitId),
	Comment(CommentId),
	Port(PortRef),
	Tile(Tile),
	Item(ItemId),
	Building(BuildingId),
	Recipe(RecipeId),
}

/// A rejection in the shape every boundary can present: a stable code, a human sentence, a next
/// action, the things it points at, and small machine-readable extras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorInfo {
	/// Stable machine code, the error variant name.
	pub code: &'static str,
	pub message: String,
	pub hint: Option<&'static str>,
	pub targets: Vec<DiagnosticTarget>,
	pub details: BTreeMap<&'static str, String>,
}

impl ErrorInfo {
	/// An error raised by a boundary that has no [`Error`] variant, such as the app or MCP arguments.
	pub fn new(code: &'static str, message: impl Into<String>) -> Self {
		Self {
			code,
			message: message.into(),
			hint: None,
			targets: Vec::new(),
			details: BTreeMap::new(),
		}
	}

	pub fn with_hint(mut self, hint: &'static str) -> Self {
		self.hint = Some(hint);
		self
	}
}

/// Why an op, a load or an undo was rejected. A rejected op leaves the blueprint untouched.
#[derive(Debug, thiserror::Error)]
pub enum Error {
	#[error("unknown sheet {0:?}")]
	UnknownSheet(SheetId),
	#[error("a blueprint needs at least one sheet")]
	LastSheet,
	#[error(
		"sheet {sheet:?} cannot be {w}x{h} with a {margin}-tile margin; the margin must leave a buildable centre"
	)]
	InvalidSheetSize {
		sheet: SheetId,
		w: u16,
		h: u16,
		margin: u16,
	},
	#[error("the focus area {area:?} is empty or lies outside sheet {sheet:?}")]
	InvalidFocus { sheet: SheetId, area: Rect },
	#[error("unknown facility {0:?}")]
	UnknownFacility(FacilityId),
	#[error("unknown conduit {0:?}")]
	UnknownConduit(ConduitId),
	#[error("unknown comment {0:?}")]
	UnknownComment(CommentId),
	#[error("building {0:?} is not in the catalog")]
	UnknownBuilding(BuildingId),
	#[error("recipe {0:?} is not in the catalog")]
	UnknownRecipe(RecipeId),
	#[error("facility {facility:?} is a {building:?}, which does not run recipe {recipe:?}")]
	RecipeNotForBuilding {
		facility: FacilityId,
		recipe: RecipeId,
		building: BuildingId,
	},
	#[error("facility {facility:?} can host at most {max} recipes")]
	TooManyRecipes { facility: FacilityId, max: u8 },
	#[error("facility {facility:?} lists recipe {recipe:?} more than once")]
	DuplicateRecipe { facility: FacilityId, recipe: RecipeId },
	#[error("{building:?} is not a variant of the facility {facility:?}")]
	NotAVariant {
		facility: FacilityId,
		building: BuildingId,
	},
	#[error("{building:?} has no pipe ports for recipe {recipe:?} of facility {facility:?}")]
	VariantLacksPorts {
		facility: FacilityId,
		building: BuildingId,
		recipe: RecipeId,
	},
	#[error("{building:?} has no port like port {port} of facility {facility:?}, which a conduit uses")]
	VariantLosesPort {
		facility: FacilityId,
		building: BuildingId,
		port: usize,
	},
	#[error("item {0:?} is not in the catalog")]
	UnknownItem(ItemId),
	#[error(
		"item {item:?} cannot be supplied at {rate} per minute; a rate is a finite number of zero or more"
	)]
	InvalidSupply { item: ItemId, rate: f64 },
	#[error("facility {facility:?} cannot use {mode:?} storage; only a Protocol Stash does")]
	InvalidStorageMode { facility: FacilityId, mode: StorageMode },
	#[error("facility {facility:?} cannot put item {item:?} on port {port}: {reason}")]
	InvalidPortItem {
		facility: FacilityId,
		port: usize,
		item: ItemId,
		reason: &'static str,
	},
	#[error(
		"facility {facility:?} cannot deliver {rate} items per minute; a rate is a finite number of zero or more"
	)]
	InvalidRate { facility: FacilityId, rate: f64 },
	#[error("facility {facility:?} cannot start with {count} items; it takes one to {max}")]
	InvalidPrime {
		facility: FacilityId,
		count: u32,
		max: u32,
	},
	#[error("item {0:?} is not a gas, so it cannot be an environment")]
	NotAGas(ItemId),
	#[error("facility {facility:?} cannot disperse a {gas:?} environment")]
	EnvironmentNotForFacility { facility: FacilityId, gas: ItemId },
	#[error(
		"facility {0:?} cannot be a source: it needs an output port and no recipe, and is no logistics unit"
	)]
	NotASource(FacilityId),
	#[error(
		"facility {0:?} has no such setting: a control port takes an item and a limit, a source only an item"
	)]
	NotConfigurable(FacilityId),
	#[error("facility {facility:?} cannot take item {item:?} from the world")]
	ItemNotExtractable { facility: FacilityId, item: ItemId },
	#[error("facility {facility:?} cannot deliver {rate} a minute of its item: its lane carries {max}")]
	RateAboveLane {
		facility: FacilityId,
		rate: f64,
		max: u8,
	},
	#[error("facility {0:?} delivers at the rate of its game data, so the scenario sets none")]
	RateFromData(FacilityId),
	#[error("facility {facility:?} is on the {layer:?} layer, which does not carry item {item:?}")]
	ItemNotForLayer {
		facility: FacilityId,
		item: ItemId,
		layer: Layer,
	},
	#[error(
		"facility {facility:?} cannot be limited to {limit} per minute; it takes multiples of {step} up to {max}"
	)]
	IllegalLimit {
		facility: FacilityId,
		limit: u8,
		step: u8,
		max: u8,
	},
	#[error("facility {facility:?} has no port {port}")]
	UnknownPort { facility: FacilityId, port: usize },
	#[error("facility {0:?} projects no formation array, so it takes no formation kind")]
	NotAFormationForge(FacilityId),
	#[error("facility {facility:?} has no formation slot {slot}")]
	UnknownFormationSlot { facility: FacilityId, slot: usize },
	#[error(
		"facility {facility:?} cannot project {kind:?}: an Equilibrium array only emerges where a Luminous and a Turbid one stack"
	)]
	EquilibriumNotSettable {
		facility: FacilityId,
		kind: FormationKind,
	},
	#[error(
		"the array of facility {facility:?} on slot {slot} falls outside the AIC area of sheet {sheet:?}"
	)]
	ArrayOutOfBounds {
		sheet: SheetId,
		facility: FacilityId,
		slot: u8,
	},
	#[error("the array of facility {facility:?} on slot {slot} covers facility {blocker:?}")]
	ArrayBlocked {
		facility: FacilityId,
		slot: u8,
		blocker: FacilityId,
	},
	#[error(
		"the arrays of facilities {first:?} and {second:?} partly overlap; stacked arrays share every tile or none"
	)]
	ArrayOverlap { first: FacilityId, second: FacilityId },
	#[error("clip refers to facility index {0}, which the clip does not contain")]
	UnknownClipFacility(usize),
	#[error("facilities are on different sheets")]
	MixedSheets,
	#[error("{source}")]
	InBatch {
		index: usize,
		#[source]
		source: Box<Error>,
	},
	#[error(transparent)]
	Path(#[from] PathError),
	#[error("tile {tile:?} is outside sheet {sheet:?}")]
	OutOfSheet { sheet: SheetId, tile: Tile },
	#[error("facilities {first:?} and {second:?} overlap at {tile:?}")]
	Overlap {
		first: FacilityId,
		second: FacilityId,
		tile: Tile,
	},
	#[error("ports {first:?} and {second:?} meet with no belt or pipe between them")]
	PortsTouch { first: PortRef, second: PortRef },
	#[error("depot {facility:?} must sit against a Depot Bus")]
	DepotNeedsBus { facility: FacilityId },
	#[error("depot {facility:?} has a belt port facing into the Depot Bus")]
	DepotFacesBus { facility: FacilityId },
	#[error("Depot Bus Section {facility:?} must touch a Depot Bus Port or another placed section")]
	DepotSectionNeedsLink { facility: FacilityId },
	#[error("conduit {conduit:?} runs through facility {facility:?} at {tile:?}")]
	BlockedByFacility {
		conduit: ConduitId,
		facility: FacilityId,
		tile: Tile,
	},
	#[error("conduits {first:?} and {second:?} both use {tile:?} on the {layer:?} layer")]
	TileOccupied {
		first: ConduitId,
		second: ConduitId,
		layer: Layer,
		tile: Tile,
	},
	#[error("conduit {conduit:?} turns on bridge tile {tile:?}; a bridge only passes straight through")]
	BridgeBend { conduit: ConduitId, tile: Tile },
	#[error("conduits {first:?} and {second:?} both run along the same axis through bridge tile {tile:?}")]
	BridgeAxisTaken {
		first: ConduitId,
		second: ConduitId,
		tile: Tile,
	},
	#[error("conduit {conduit:?} needs an {expected:?} port at {port:?}")]
	WrongFlow {
		conduit: ConduitId,
		port: PortRef,
		expected: Flow,
	},
	#[error("conduit {conduit:?} is on the {layer:?} layer but port {port:?} is not")]
	WrongLayer {
		conduit: ConduitId,
		port: PortRef,
		layer: Layer,
	},
	#[error("port {port:?} already feeds conduit {existing:?}, so conduit {conduit:?} cannot use it")]
	PortBusy {
		port: PortRef,
		existing: ConduitId,
		conduit: ConduitId,
	},
	#[error("conduit {conduit:?} must touch its port at {expected:?}, not {found:?}")]
	EndpointMismatch {
		conduit: ConduitId,
		expected: Tile,
		found: Tile,
	},
	#[error("the {end:?} end of conduit {conduit:?} is already attached to a port")]
	EndOccupied { conduit: ConduitId, end: ConduitEnd },
	#[error("{building:?} has no port on the layer of conduit {conduit:?}")]
	NotInsertable {
		conduit: ConduitId,
		building: BuildingId,
	},
	#[error("conduit {0:?} cannot join itself")]
	SelfJoin(ConduitId),
	#[error("conduits {first:?} and {second:?} are on different layers")]
	JoinLayers { first: ConduitId, second: ConduitId },
	#[error("conduit {conduit:?} does not run through {tile:?}")]
	NotOnConduit { conduit: ConduitId, tile: Tile },
	#[error("port {port:?} already feeds conduit {existing:?}")]
	PortOccupied { port: PortRef, existing: ConduitId },
	#[error("ports {first:?} and {second:?} have the same flow; a conduit joins an output to an input")]
	SameFlow { first: PortRef, second: PortRef },
	#[error("ports {first:?} and {second:?} are on different layers")]
	LayerMismatch { first: PortRef, second: PortRef },
	#[error("no free route from {from:?} to {to:?}")]
	NoRoute { from: Tile, to: Tile },
	#[error("facility {facility:?} is not in an underground link")]
	UnknownUnderground { facility: FacilityId },
	#[error("port {port:?} is already in an underground link")]
	PortPaired { port: PortRef },
	#[error("facility {facility:?} is already in an underground link")]
	FacilityPaired { facility: FacilityId },
	#[error("facility {facility:?} must be a {expected:?} unit")]
	NotUndergroundRole {
		facility: FacilityId,
		expected: Logistics,
	},
	#[error("underground inlet {inlet:?} and outlet {outlet:?} must be the same tier")]
	UndergroundTier { inlet: FacilityId, outlet: FacilityId },
	#[error("underground {inlet:?} and {outlet:?} must have the same non-zero number of pipe lanes")]
	UndergroundLanes { inlet: FacilityId, outlet: FacilityId },
	#[error("underground {inlet:?} to {outlet:?} is more than {max} tiles apart in a straight line")]
	UndergroundTooLong {
		inlet: PortRef,
		outlet: PortRef,
		max: u32,
	},
	#[error("nothing to undo")]
	NothingToUndo,
	#[error("nothing to redo")]
	NothingToRedo,
	#[error("document format version {found} is not supported (expected {supported})")]
	UnsupportedVersion { found: u32, supported: u32 },
	#[error("document was made for catalog {found:?} but this is {expected:?}")]
	CatalogMismatch { found: String, expected: String },
	#[error(transparent)]
	Json(#[from] serde_json::Error),
}

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
	/// Marks the operation that failed inside a batch.
	pub(crate) fn in_batch(self, index: usize) -> Self {
		Self::InBatch {
			index,
			source: Box::new(self),
		}
	}

	/// The presentation form used by the app and MCP boundaries.
	pub fn info(&self) -> ErrorInfo {
		let mut info = ErrorInfo {
			code: self.code(),
			message: self.to_string(),
			hint: self.hint(),
			targets: self.targets(),
			details: self.details(),
		};
		if let Self::InBatch { index, .. } = self {
			info.details.insert("op_index", index.to_string());
		}
		info
	}

	/// The stable machine code; a batch keeps the inner error's code and puts the index in `details`.
	pub fn code(&self) -> &'static str {
		match self {
			Self::UnknownSheet(_) => "UnknownSheet",
			Self::LastSheet => "LastSheet",
			Self::InvalidSheetSize { .. } => "InvalidSheetSize",
			Self::InvalidFocus { .. } => "InvalidFocus",
			Self::UnknownFacility(_) => "UnknownFacility",
			Self::UnknownConduit(_) => "UnknownConduit",
			Self::UnknownComment(_) => "UnknownComment",
			Self::UnknownBuilding(_) => "UnknownBuilding",
			Self::UnknownRecipe(_) => "UnknownRecipe",
			Self::RecipeNotForBuilding { .. } => "RecipeNotForBuilding",
			Self::TooManyRecipes { .. } => "TooManyRecipes",
			Self::DuplicateRecipe { .. } => "DuplicateRecipe",
			Self::NotAVariant { .. } => "NotAVariant",
			Self::VariantLacksPorts { .. } => "VariantLacksPorts",
			Self::VariantLosesPort { .. } => "VariantLosesPort",
			Self::UnknownItem(_) => "UnknownItem",
			Self::InvalidSupply { .. } => "InvalidSupply",
			Self::InvalidStorageMode { .. } => "InvalidStorageMode",
			Self::InvalidPortItem { .. } => "InvalidPortItem",
			Self::InvalidRate { .. } => "InvalidRate",
			Self::InvalidPrime { .. } => "InvalidPrime",
			Self::NotAGas(_) => "NotAGas",
			Self::EnvironmentNotForFacility { .. } => "EnvironmentNotForFacility",
			Self::NotASource(_) => "NotASource",
			Self::NotConfigurable(_) => "NotConfigurable",
			Self::ItemNotExtractable { .. } => "ItemNotExtractable",
			Self::RateAboveLane { .. } => "RateAboveLane",
			Self::RateFromData(_) => "RateFromData",
			Self::ItemNotForLayer { .. } => "ItemNotForLayer",
			Self::IllegalLimit { .. } => "IllegalLimit",
			Self::UnknownPort { .. } => "UnknownPort",
			Self::NotAFormationForge(_) => "NotAFormationForge",
			Self::UnknownFormationSlot { .. } => "UnknownFormationSlot",
			Self::EquilibriumNotSettable { .. } => "EquilibriumNotSettable",
			Self::ArrayOutOfBounds { .. } => "ArrayOutOfBounds",
			Self::ArrayBlocked { .. } => "ArrayBlocked",
			Self::ArrayOverlap { .. } => "ArrayOverlap",
			Self::UnknownClipFacility(_) => "UnknownClipFacility",
			Self::MixedSheets => "MixedSheets",
			Self::InBatch { source, .. } => source.code(),
			Self::Path(_) => "Path",
			Self::OutOfSheet { .. } => "OutOfSheet",
			Self::Overlap { .. } => "Overlap",
			Self::PortsTouch { .. } => "PortsTouch",
			Self::DepotNeedsBus { .. } => "DepotNeedsBus",
			Self::DepotFacesBus { .. } => "DepotFacesBus",
			Self::DepotSectionNeedsLink { .. } => "DepotSectionNeedsLink",
			Self::BlockedByFacility { .. } => "BlockedByFacility",
			Self::TileOccupied { .. } => "TileOccupied",
			Self::BridgeBend { .. } => "BridgeBend",
			Self::BridgeAxisTaken { .. } => "BridgeAxisTaken",
			Self::WrongFlow { .. } => "WrongFlow",
			Self::WrongLayer { .. } => "WrongLayer",
			Self::PortBusy { .. } => "PortBusy",
			Self::EndpointMismatch { .. } => "EndpointMismatch",
			Self::EndOccupied { .. } => "EndOccupied",
			Self::NotInsertable { .. } => "NotInsertable",
			Self::SelfJoin(_) => "SelfJoin",
			Self::JoinLayers { .. } => "JoinLayers",
			Self::NotOnConduit { .. } => "NotOnConduit",
			Self::PortOccupied { .. } => "PortOccupied",
			Self::SameFlow { .. } => "SameFlow",
			Self::LayerMismatch { .. } => "LayerMismatch",
			Self::NoRoute { .. } => "NoRoute",
			Self::UnknownUnderground { .. } => "UnknownUnderground",
			Self::PortPaired { .. } => "PortPaired",
			Self::FacilityPaired { .. } => "FacilityPaired",
			Self::NotUndergroundRole { .. } => "NotUndergroundRole",
			Self::UndergroundTier { .. } => "UndergroundTier",
			Self::UndergroundLanes { .. } => "UndergroundLanes",
			Self::UndergroundTooLong { .. } => "UndergroundTooLong",
			Self::NothingToUndo => "NothingToUndo",
			Self::NothingToRedo => "NothingToRedo",
			Self::UnsupportedVersion { .. } => "UnsupportedVersion",
			Self::CatalogMismatch { .. } => "CatalogMismatch",
			Self::Json(_) => "Json",
		}
	}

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
				Some("Place a Depot Bus Port, or touch another Depot Bus Section.")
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
			Self::NoRoute { from, to } => {
				targets.push(DiagnosticTarget::Tile(*from));
				targets.push(DiagnosticTarget::Tile(*to));
			}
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
