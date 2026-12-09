// SPDX-License-Identifier: MPL-2.0
//! What the editor is told: pointer, wheel and key events in pane points, free of any UI toolkit.

use std::time::Duration;

use protogrid_core::catalog::{BuildingId, FormationKind, ItemId, Layer, RecipeId};
use protogrid_core::{FacilityId, Settings, StorageMode, Tile};

use crate::ticks::Speed;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
	pub shift: bool,
	pub alt: bool,
	/// The Command key (Cmd on macOS).
	pub cmd: bool,
	pub ctrl: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
	Primary,
	Secondary,
	Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
	Escape,
	Delete,
	Space,
	/// A lowercase character.
	Char(char),
}

/// A layer or overlay of the canvas that can be hidden. The layers are painted bottom to top in the order
/// they are declared; a hidden layer is not drawn and cannot be picked either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Overlay {
	/// The dashed links between underground inlets and outlets, and those units.
	Underground,
	/// The square gas environments projected by Gas Dispersing Units.
	Gas,
	/// The array areas forges of luminance project, with their kind and tier.
	Arrays,
	/// Belts and the units that sit on them: belt bridges, splitters, convergers and control ports.
	Belts,
	/// Pipes and the units that sit on them: pipe bridges, splitters, convergers and control ports.
	Pipes,
	/// Buildings that are no conduit units.
	Facilities,
	/// Pylon and relay coverage, and the consumers outside it.
	Power,
	/// The facilities and conduits the analysis warns about.
	Warnings,
}

impl From<Layer> for Overlay {
	fn from(layer: Layer) -> Self {
		match layer {
			Layer::Belt => Self::Belts,
			Layer::Pipe => Self::Pipes,
		}
	}
}

/// A floating window the shell shows and hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Panel {
	Palette,
	Plan,
	Recipes,
	Supply,
	Stats,
	Sheet,
	Layers,
	Controls,
}

/// Things to do that have no gesture of their own: hotkeys, menu items and palette clicks.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
	Undo,
	Redo,
	Copy,
	Cut,
	Paste,
	Duplicate,
	SelectAll,
	Delete,
	Rotate,
	Cancel,
	/// Arms the place tool with the facility under the pointer, and its recipe when one is set.
	Pipette,
	Arm(BuildingId),
	/// Arms the comment tool: a click on the sheet starts a comment, a click on one edits it.
	ArmComment,
	/// Edits the single selected comment.
	EditComment,
	/// Arms the pairing tool: drag from an underground inlet to an outlet, or back, to link them.
	ArmPair,
	/// Arms the belt or pipe tool: drag from a port to another to connect them.
	ArmDraw(Layer),
	/// Arms the focus tool: drag a temporary region for agents, or click to clear it.
	ArmFocus,
	/// Clears the temporary agent focus.
	ClearFocus,
	/// Remembers the medium a later Route starts on, without arming the tool.
	SetMedium(Layer),
	/// Arms the building of a palette hotkey slot, 1 to 9.
	ArmSlot(u8),
	/// Shows or hides a layer or overlay of the canvas.
	Toggle(Overlay),
	/// Opens the recipe picker of the single selected facility.
	OpenRecipePicker,
	/// Opens the recipe picker to add another cache-slot recipe.
	OpenExtraRecipePicker,
	/// Adds a recipe to a facility that has a free cache slot.
	AddRecipe {
		facility: FacilityId,
		recipe: RecipeId,
	},
	/// Opens the item picker of the single selected control port or source.
	OpenItemPicker,
	/// Opens the item picker of one output port of a Depot Store.
	OpenPortItemPicker {
		facility: FacilityId,
		port: usize,
	},
	/// Opens the item picker for the seed a machine starts with.
	OpenPrimePicker {
		facility: FacilityId,
	},
	/// Opens the gas picker for the environment a facility is simulated inside.
	OpenEnvironmentPicker {
		facility: FacilityId,
	},
	/// Opens the array-kind picker of one formation slot on a forge of luminance.
	OpenFormationPicker {
		facility: FacilityId,
		slot: u8,
	},
	/// Sets the array kind one formation slot of a forge of luminance projects.
	SetFormationKind {
		facility: FacilityId,
		slot: u8,
		kind: FormationKind,
	},
	/// Picks `item` in whichever item picker is open, or clears it with `None`.
	ChoosePickerItem {
		item: Option<ItemId>,
	},
	/// Shows or hides Simulate mode: the status tint and the source rates.
	ToggleSimulate,
	/// Plays or pauses the tick simulation.
	TickPlay,
	/// Plays this many ticks of the paused or playing tick simulation.
	TickStep(u64),
	/// Plays this many ticks ahead headless, a chunk per frame, until done or cancelled.
	TickSkip(u64),
	/// Stops a time skip where it is.
	TickSkipCancel,
	/// Starts the simulation over from this run seed, which stays the seed of later resets.
	TickSetSeed(u64),
	TickSpeed(Speed),
	/// Steps the simulation's speed one chip up or down, wrapping at the ends.
	TickFaster,
	TickSlower,
	/// Starts the tick simulation over at tick 0.
	TickReset,
	/// Sets what a source facility delivers of its item per minute; `None` clears it.
	SetSourceRate {
		facility: FacilityId,
		rate: Option<f64>,
	},
	/// Replaces the item and flow limit of one control port.
	Configure {
		facility: FacilityId,
		settings: Settings,
	},
	/// Sets or clears (`None`) the recipe of one facility.
	SetRecipe {
		facility: FacilityId,
		recipe: Option<RecipeId>,
	},
	/// Sets how a Protocol Stash holds its contents.
	SetStorageMode {
		facility: FacilityId,
		mode: StorageMode,
	},
	/// Shows or hides following the agent: the camera moves to what it edits.
	ToggleFollow,
	/// Shows the whole sheet.
	ResetView,
	/// Frames everything on the sheet.
	FitContent,
	/// Selects exactly these facilities and brings them to the middle of the canvas.
	Reveal {
		facilities: Vec<FacilityId>,
		/// The tile to centre on when the warning names no facility, such as a dangling conduit end.
		tile: Option<Tile>,
	},
	/// Turns a facility into another variant of itself, such as the refining unit with pipe ports.
	SetVariant {
		facility: FacilityId,
		building: BuildingId,
	},
	/// Shows or hides a floating window: the shell runs it, so the editor never acts on it.
	TogglePanel(Panel),
	/// File and settings commands: the shell runs them, so the editor never acts on them.
	New,
	Open,
	Save,
	SaveAs,
	Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
	Resize([f32; 2]),
	Move {
		at: [f32; 2],
	},
	Press {
		at: [f32; 2],
		button: Button,
		mods: Mods,
		/// When the press happened, on the shell's clock: two presses on one tile close enough make a double click.
		time: Duration,
	},
	Release {
		cancelled: bool,
	},
	Wheel {
		at: [f32; 2],
		delta: [f32; 2],
		/// A trackpad wheel, which pans unless `zoom` is set.
		precise: bool,
		zoom: bool,
	},
	Magnify {
		at: [f32; 2],
		delta: f32,
	},
	Key {
		key: Key,
		mods: Mods,
	},
	KeyUp(Key),
	/// Keyboard focus or the pointer left the canvas, so held keys can no longer be tracked.
	FocusLost,
	/// The pointer is over something drawn on top of the canvas: no hover or ghost shows under it.
	PointerCovered,
	Command(Command),
}

/// How much of the view an event invalidated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effect {
	/// The event meant nothing to the editor.
	Ignored,
	Unchanged,
	/// Only the camera's pan moved, which the view applies without being rebuilt.
	Pan,
	Redraw,
}
