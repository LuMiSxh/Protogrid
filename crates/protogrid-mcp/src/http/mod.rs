// SPDX-License-Identifier: MPL-2.0
//! Streamable HTTP transport on loopback with a bearer token.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use subtle::ConstantTimeEq;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::error::{Error, Result};
use crate::instance::InstanceFile;
use crate::server::ProtogridMcp;
use crate::shared::SharedSession;
use crate::tools::AgentTools;

/// A running HTTP server. Dropping it stops the server and removes the instance file.
pub struct HttpHandle {
	url: String,
	token: String,
	cancel: CancellationToken,
	task: Option<JoinHandle<()>>,
	published: Option<(InstanceFile, PathBuf)>,
}

impl HttpHandle {
	/// `http://127.0.0.1:<port>/mcp`.
	pub fn url(&self) -> &str {
		&self.url
	}

	/// The bearer token clients must send.
	pub fn token(&self) -> &str {
		&self.token
	}

	/// Writes the instance file at `path` (the default path when `None`); it is removed on
	/// shutdown or drop.
	pub fn publish(&mut self, path: Option<PathBuf>) -> Result<()> {
		let path = match path {
			Some(path) => path,
			None => InstanceFile::default_path()?,
		};
		let file = InstanceFile {
			url: self.url.clone(),
			token: self.token.clone(),
			version: env!("CARGO_PKG_VERSION").to_owned(),
		};
		file.write_at(&path)?;
		self.published = Some((file, path));
		Ok(())
	}

	/// Stops accepting requests, ends all sessions and removes the instance file.
	pub async fn shutdown(mut self) {
		self.stop();
		if let Some(task) = self.task.take()
			&& let Err(err) = task.await
		{
			eprintln!("protogrid-mcp: the server task ended abnormally: {err}");
		}
	}

	fn stop(&mut self) {
		self.cancel.cancel();
		if let Some((file, path)) = self.published.take() {
			file.remove_at(&path);
		}
	}
}

impl Drop for HttpHandle {
	fn drop(&mut self) {
		self.stop();
	}
}

fn random_token() -> Result<String> {
	let mut bytes = [0u8; 32];
	getrandom::fill(&mut bytes).map_err(Error::Random)?;
	Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

async fn require_token(State(token): State<Arc<str>>, request: Request, next: Next) -> Response {
	let presented = request
		.headers()
		.get(header::AUTHORIZATION)
		.and_then(|value| value.to_str().ok())
		.and_then(|value| value.strip_prefix("Bearer "));
	if presented.is_some_and(|given| bool::from(given.as_bytes().ct_eq(token.as_bytes()))) {
		next.run(request).await
	} else {
		(
			StatusCode::UNAUTHORIZED,
			[(header::WWW_AUTHENTICATE, "Bearer")],
			"unauthorized",
		)
			.into_response()
	}
}

fn router(server: ProtogridMcp, token: &str, cancel: &CancellationToken) -> axum::Router {
	let config = StreamableHttpServerConfig::default().with_cancellation_token(cancel.child_token());
	let service = StreamableHttpService::new(
		move || Ok(server.clone()),
		Arc::new(LocalSessionManager::default()),
		config,
	);
	axum::Router::new()
		.nest_service("/mcp", service)
		.layer(middleware::from_fn_with_state(
			Arc::<str>::from(token),
			require_token,
		))
}

/// Serves the session's tools at `/mcp` on `addr`, which must be a loopback address (port 0
/// picks a free one). Requests need `Authorization: Bearer <token>`; rmcp's `Host` check stays
/// on, so DNS-rebinding names are rejected too. Must run inside a tokio runtime.
pub async fn serve_http(shared: SharedSession, addr: SocketAddr) -> Result<HttpHandle> {
	if !addr.ip().is_loopback() {
		return Err(Error::NonLoopback(addr));
	}
	let listener = tokio::net::TcpListener::bind(addr).await?;
	let local = listener.local_addr()?;
	let token = random_token()?;
	let cancel = CancellationToken::new();

	let app = router(ProtogridMcp::new(AgentTools::new(shared)), &token, &cancel);

	let shutdown = cancel.clone();
	let task = tokio::spawn(async move {
		// A failed serve loop has no caller to return to; report it and let clients see the port close.
		let served = axum::serve(listener, app)
			.with_graceful_shutdown(async move { shutdown.cancelled().await })
			.await;
		if let Err(err) = served {
			eprintln!("protogrid-mcp: the server stopped: {err}");
		}
	});

	Ok(HttpHandle {
		url: format!("http://{local}/mcp"),
		token,
		cancel,
		task: Some(task),
		published: None,
	})
}

#[cfg(test)]
mod tests;
