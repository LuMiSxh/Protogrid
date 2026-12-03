// SPDX-License-Identifier: MPL-2.0
//! Stdio shim: relays an MCP client's stdio stream to the running app's HTTP endpoint.
//!
//! Both ends already speak MCP framing, so messages cross unchanged and the shim never
//! interprets them. The session, its initialize handshake and the bearer token live on the HTTP
//! side only.

use std::path::{Path, PathBuf};

use tokio::net::TcpStream;

use rmcp::RoleClient;
use rmcp::RoleServer;
use rmcp::transport::streamable_http_client::{
	StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
};
use rmcp::transport::{IntoTransport, Transport, stdio};

use crate::error::{Error, Result};
use crate::instance::InstanceFile;

/// Relays stdin/stdout to the app described by the instance file at `path` (the default path
/// when `None`) until the client or the app closes.
pub async fn run_stdio_shim(path: Option<&Path>) -> Result<()> {
	let downstream = IntoTransport::<RoleServer, _, _>::into_transport(stdio());
	relay_to_instance(path, downstream).await
}

async fn relay_to_instance(path: Option<&Path>, downstream: impl Transport<RoleServer>) -> Result<()> {
	let (instance, instance_path) = running_instance(path)?;
	ensure_listening(&instance.url, &instance_path).await?;
	let upstream = StreamableHttpClientTransport::from_config(
		StreamableHttpClientTransportConfig::with_uri(instance.url).auth_header(instance.token),
	);
	bridge(downstream, upstream).await
}

fn running_instance(path: Option<&Path>) -> Result<(InstanceFile, PathBuf)> {
	let path = match path {
		Some(path) => path.to_path_buf(),
		None => InstanceFile::default_path()?,
	};
	match InstanceFile::read_at(&path) {
		Ok(instance) => Ok((instance, path)),
		Err(Error::Io(io)) if io.kind() == std::io::ErrorKind::NotFound => Err(Error::NotRunning(path)),
		Err(other) => Err(other),
	}
}

/// A file left by an app that died names a port nobody accepts on; report that as not running
/// instead of letting the first relayed request fail.
async fn ensure_listening(url: &str, instance_path: &Path) -> Result<()> {
	let authority = url
		.strip_prefix("http://")
		.and_then(|rest| rest.split('/').next())
		.ok_or_else(|| Error::Bridge("the instance file holds an unusable url".to_owned()))?;
	TcpStream::connect(authority)
		.await
		.map(drop)
		.map_err(|_| Error::NotRunning(instance_path.to_path_buf()))
}

/// Forwards messages both ways until either side closes, then closes both. A transport failure, the
/// app closing first or a failed close is returned as [`Error::Bridge`]; the relay's own error wins
/// over a close error.
async fn bridge(
	mut downstream: impl Transport<RoleServer>,
	mut upstream: impl Transport<RoleClient>,
) -> Result<()> {
	let outcome = relay(&mut downstream, &mut upstream).await;
	let downstream_closed = downstream.close().await.map_err(Error::bridge);
	let upstream_closed = upstream.close().await.map_err(Error::bridge);
	outcome.and(downstream_closed).and(upstream_closed)
}

async fn relay(
	downstream: &mut impl Transport<RoleServer>,
	upstream: &mut impl Transport<RoleClient>,
) -> Result<()> {
	loop {
		tokio::select! {
			request = downstream.receive() => match request {
				Some(message) => upstream.send(message).await.map_err(Error::bridge)?,
				None => return Ok(()),
			},
			reply = upstream.receive() => match reply {
				Some(message) => downstream.send(message).await.map_err(Error::bridge)?,
				None => return Err(Error::Bridge("protogrid closed the connection".to_owned())),
			},
		}
	}
}

#[cfg(test)]
mod tests;
