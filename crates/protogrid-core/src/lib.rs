// SPDX-License-Identifier: MPL-2.0
//! The blueprint model and every way to change it.
//!
//! All edits are [`Op`]s applied through [`Session::call`], so the UI and the MCP server share one
//! validated, undoable entry point.

pub mod analysis;
pub mod calc;
pub mod catalog;
mod clip;
pub mod codec;
mod conduit;
mod document;
mod error;
pub mod formation;
mod geometry;
mod model;
mod op;
mod path;
mod power;
mod route;
mod session;
pub mod sim;
mod support;
pub mod topology;
mod validate;

pub use clip::{Clip, ClipConduit, ClipPort, ClipUnderground, ConduitPart, PasteConnection};
pub use document::{Document, FORMAT_VERSION};
pub use error::{DiagnosticTarget, Error, ErrorInfo};
pub use geometry::{InvalidRotation, Placement, PortPlacement, Rect, Rotation, Tile};
pub use model::{
	Blueprint, Comment, CommentId, Conduit, ConduitEnd, ConduitId, Facility, FacilityId, PortRef, Settings,
	Sheet, SheetId, StorageMode, Underground,
};
pub use op::{Op, Outcome};
pub use path::{PathError, TilePath};
pub use power::{PowerReport, power_report};
pub use route::Connection;
pub use session::{JOURNAL_CAP, JournalEntry, Origin, Session};
pub use sim::Scenario;
