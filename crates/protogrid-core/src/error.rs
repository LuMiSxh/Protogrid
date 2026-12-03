// SPDX-License-Identifier: MPL-2.0
//! The errors every session call can return.

use crate::catalog::{BuildingId, Flow, ItemId, Layer, Logistics, RecipeId};

use crate::geometry::Tile;
use crate::model::{CommentId, ConduitEnd, ConduitId, FacilityId, PortRef, SheetId};
use crate::path::PathError;

/// Why an op, a load or an undo was rejected. A rejected op leaves the blueprint untouched.
#[derive(Debug, thiserror::Error)]
pub enum Error {
	#[error("unknown sheet {0:?}")]
	UnknownSheet(SheetId),
	#[error("a blueprint needs at least one sheet")]
	LastSheet,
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
	#[error("clip refers to facility index {0}, which the clip does not contain")]
	UnknownClipFacility(usize),
	#[error("facilities are on different sheets")]
	MixedSheets,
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
