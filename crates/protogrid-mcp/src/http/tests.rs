// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use protogrid_core::Session;
use protogrid_core::catalog::Catalog;
use tower::ServiceExt;

use super::*;

fn shared() -> SharedSession {
	let catalog = Arc::new(Catalog::bundled().expect("bundled catalog"));
	SharedSession::new(Session::new(catalog), || {}).0
}

async fn status_with(authorization: Option<&str>) -> StatusCode {
	let app = router(
		ProtogridMcp::new(AgentTools::new(shared())),
		"secret",
		&CancellationToken::new(),
	);
	let mut request = Request::builder().uri("/mcp");
	if let Some(value) = authorization {
		request = request.header(header::AUTHORIZATION, value);
	}
	let request = request.body(Body::empty()).expect("request");
	app.oneshot(request).await.expect("infallible").status()
}

#[tokio::test]
async fn requests_without_the_exact_bearer_token_are_unauthorized() {
	assert_eq!(status_with(None).await, StatusCode::UNAUTHORIZED);
	assert_eq!(status_with(Some("Bearer wrong")).await, StatusCode::UNAUTHORIZED);
	assert_eq!(status_with(Some("secret")).await, StatusCode::UNAUTHORIZED);
	assert_ne!(status_with(Some("Bearer secret")).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_non_loopback_address_is_refused_before_binding() {
	let addr: SocketAddr = "0.0.0.0:0".parse().expect("addr");
	let err = serve_http(shared(), addr).await.err().expect("refused");
	assert!(
		matches!(err, Error::NonLoopback(refused) if refused == addr),
		"{err:?}"
	);
}

#[tokio::test]
async fn dropping_the_handle_removes_the_published_instance_file() {
	let dir = tempfile::tempdir().expect("tempdir");
	let path = dir.path().join("protogrid").join("instance.json");
	let mut handle = serve_http(shared(), "127.0.0.1:0".parse().expect("addr"))
		.await
		.expect("serve");
	handle.publish(Some(path.clone())).expect("publish");
	let file = InstanceFile::read_at(&path).expect("instance file");
	assert_eq!(file.url, handle.url());
	assert_eq!(file.token, handle.token());
	drop(handle);
	assert!(!path.exists());
}
