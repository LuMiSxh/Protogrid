// SPDX-License-Identifier: MPL-2.0
//! The MCP server inside the app: a small runtime of its own that serves the shared session on
//! loopback and publishes where, so the GUI thread never waits on it.

use std::net::{Ipv4Addr, SocketAddr};

use protogrid_mcp::{SharedSession, serve_http};
use tokio::runtime::{Builder, Runtime};

#[derive(Debug, thiserror::Error)]
pub enum Error {
	#[error("cannot start the server runtime: {0}")]
	Runtime(#[from] std::io::Error),
	#[error(transparent)]
	Serve(#[from] protogrid_mcp::Error),
}

/// A running server. Dropping it stops the server and removes the instance file, then the runtime.
pub struct Server {
	// Declared first so it drops first: its drop cancels the serve task and removes the file.
	_handle: protogrid_mcp::HttpHandle,
	_runtime: Runtime,
}

impl Server {
	/// Serves `shared` on a free loopback port and publishes the instance file.
	pub fn start(shared: SharedSession) -> Result<Server, Error> {
		let runtime = Builder::new_multi_thread()
			.worker_threads(2)
			.thread_name("protogrid-mcp")
			.enable_all()
			.build()?;
		let mut handle = runtime.block_on(serve_http(shared, SocketAddr::from((Ipv4Addr::LOCALHOST, 0))))?;
		handle.publish(None)?;
		eprintln!("protogrid: MCP server at {}", handle.url());
		Ok(Server {
			_handle: handle,
			_runtime: runtime,
		})
	}
}
