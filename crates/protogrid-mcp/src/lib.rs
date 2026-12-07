// SPDX-License-Identifier: MPL-2.0
//! MCP server over a shared [`protogrid_core::Session`], so an agent and the UI edit one blueprint.
//!
//! [`SharedSession`] is the handle both sides hold. [`AgentTools`] is the tool surface, free of
//! transport; [`serve_http`] puts it on loopback behind a bearer token.

#[cfg(not(target_arch = "wasm32"))]
mod error;
#[cfg(not(target_arch = "wasm32"))]
mod http;
#[cfg(not(target_arch = "wasm32"))]
mod instance;
#[cfg(not(target_arch = "wasm32"))]
mod overview;
#[cfg(not(target_arch = "wasm32"))]
mod server;
mod shared;
#[cfg(not(target_arch = "wasm32"))]
mod shim;
#[cfg(not(target_arch = "wasm32"))]
mod tools;

#[cfg(not(target_arch = "wasm32"))]
pub use error::Error;
#[cfg(not(target_arch = "wasm32"))]
pub use http::{HttpHandle, serve_http};
#[cfg(not(target_arch = "wasm32"))]
pub use instance::InstanceFile;
pub use shared::{Change, SharedSession};
#[cfg(not(target_arch = "wasm32"))]
pub use shim::run_stdio_shim;
#[cfg(not(target_arch = "wasm32"))]
pub use tools::{AgentTools, ToolError, ToolSpec};
