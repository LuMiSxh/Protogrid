// SPDX-License-Identifier: MPL-2.0
//! MCP server over a shared [`protogrid_core::Session`], so an agent and the UI edit one blueprint.
//!
//! [`SharedSession`] is the handle both sides hold. [`AgentTools`] is the tool surface, free of
//! transport; [`serve_http`] puts it on loopback behind a bearer token.

mod error;
mod http;
mod instance;
mod overview;
mod server;
mod shared;
mod shim;
mod tools;

pub use error::Error;
pub use http::{HttpHandle, serve_http};
pub use instance::InstanceFile;
pub use shared::{Change, SharedSession};
pub use shim::run_stdio_shim;
pub use tools::{AgentTools, ToolError, ToolSpec};
