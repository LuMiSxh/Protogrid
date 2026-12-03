// SPDX-License-Identifier: MPL-2.0
//! The errors of the MCP server and its relay to the app.

#[derive(Debug, thiserror::Error)]
pub enum Error {
	#[error("the MCP server only listens on loopback, not {0}")]
	NonLoopback(std::net::SocketAddr),
	#[error("no user data directory to publish the instance file in")]
	NoDataDir,
	#[error("no random token available: {0}")]
	Random(getrandom::Error),
	#[error("protogrid is not running: no live instance behind {} (missing or stale instance file)", .0.display())]
	NotRunning(std::path::PathBuf),
	#[error("the relay to protogrid failed: {0}")]
	Bridge(String),
	#[error(transparent)]
	Io(#[from] std::io::Error),
	#[error(transparent)]
	Json(#[from] serde_json::Error),
}

impl Error {
	pub(crate) fn bridge(err: impl std::error::Error) -> Self {
		Self::Bridge(err.to_string())
	}
}

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;
