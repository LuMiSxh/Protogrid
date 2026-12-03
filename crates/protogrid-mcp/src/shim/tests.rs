// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use protogrid_core::Session;
use protogrid_core::catalog::Catalog;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::*;
use crate::{SharedSession, serve_http};

const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#;

const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

#[tokio::test]
async fn a_missing_instance_file_means_the_app_is_not_running() {
	let dir = tempfile::tempdir().expect("tempdir");
	let path = dir.path().join("instance.json");
	let (_client, server) = tokio::io::duplex(64);
	let err = relay_to_instance(
		Some(&path),
		IntoTransport::<RoleServer, _, _>::into_transport(tokio::io::split(server)),
	)
	.await
	.expect_err("refused");
	assert!(
		matches!(&err, Error::NotRunning(missing) if *missing == path),
		"{err:?}"
	);
}

#[tokio::test]
async fn an_instance_file_nobody_listens_on_means_the_app_is_not_running() {
	let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
	let port = closed.local_addr().expect("addr").port();
	drop(closed);
	let dir = tempfile::tempdir().expect("tempdir");
	let path = dir.path().join("instance.json");
	InstanceFile {
		url: format!("http://127.0.0.1:{port}/mcp"),
		token: "t".to_owned(),
		version: "0".to_owned(),
	}
	.write_at(&path)
	.expect("write");
	let (_client, server) = tokio::io::duplex(64);
	let err = relay_to_instance(
		Some(&path),
		IntoTransport::<RoleServer, _, _>::into_transport(tokio::io::split(server)),
	)
	.await
	.expect_err("refused");
	assert!(
		matches!(&err, Error::NotRunning(stale) if *stale == path),
		"{err:?}"
	);
}

/// Scripted transport: sends succeed, `receive` ends at once or never, `close` may fail.
struct Scripted {
	ends: bool,
	close_fails: bool,
}

impl<R: rmcp::service::ServiceRole> Transport<R> for Scripted {
	type Error = std::io::Error;

	fn send(
		&mut self,
		_item: rmcp::service::TxJsonRpcMessage<R>,
	) -> impl Future<Output = std::io::Result<()>> + Send + 'static {
		std::future::ready(Ok(()))
	}

	async fn receive(&mut self) -> Option<rmcp::service::RxJsonRpcMessage<R>> {
		if !self.ends {
			std::future::pending::<()>().await;
		}
		None
	}

	async fn close(&mut self) -> std::io::Result<()> {
		if self.close_fails {
			Err(std::io::Error::other("close refused"))
		} else {
			Ok(())
		}
	}
}

#[tokio::test]
async fn the_app_going_away_mid_session_is_an_error() {
	let client = Scripted {
		ends: false,
		close_fails: false,
	};
	let app = Scripted {
		ends: true,
		close_fails: false,
	};
	let err = bridge(client, app).await.expect_err("app closed");
	assert!(
		matches!(&err, Error::Bridge(message) if message == "protogrid closed the connection"),
		"{err:?}"
	);
}

#[tokio::test]
async fn a_failed_close_is_reported_after_a_clean_relay() {
	let client = Scripted {
		ends: true,
		close_fails: false,
	};
	let app = Scripted {
		ends: false,
		close_fails: true,
	};
	let err = bridge(client, app).await.expect_err("close failed");
	assert!(
		matches!(&err, Error::Bridge(message) if message.contains("close refused")),
		"{err:?}"
	);
}

#[tokio::test]
async fn stdio_requests_reach_the_app_and_its_replies_come_back() {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	let shared = SharedSession::new(Session::new(catalog), || {}).0;
	let mut app = serve_http(shared, "127.0.0.1:0".parse().expect("addr"))
		.await
		.expect("serve");
	let dir = tempfile::tempdir().expect("tempdir");
	let path = dir.path().join("instance.json");
	app.publish(Some(path.clone())).expect("publish");

	let (client, server) = tokio::io::duplex(65536);
	let shim = tokio::spawn(async move {
		relay_to_instance(
			Some(&path),
			IntoTransport::<RoleServer, _, _>::into_transport(tokio::io::split(server)),
		)
		.await
	});
	let (read, mut write) = tokio::io::split(client);
	write
		.write_all(format!("{INITIALIZE}\n").as_bytes())
		.await
		.expect("send");
	let mut lines = BufReader::new(read);
	let mut reply = String::new();
	lines.read_line(&mut reply).await.expect("reply");
	write
		.write_all(format!("{INITIALIZED}\n").as_bytes())
		.await
		.expect("send");
	let reply: serde_json::Value = serde_json::from_str(&reply).expect("json");
	assert_eq!(reply["id"], 1);
	assert_eq!(reply["result"]["serverInfo"]["name"], "protogrid");

	drop((write, lines));
	tokio::time::timeout(std::time::Duration::from_secs(5), shim)
		.await
		.expect("shim ends")
		.expect("join")
		.expect("clean end");
	tokio::time::timeout(std::time::Duration::from_secs(5), app.shutdown())
		.await
		.expect("app stops");
}
