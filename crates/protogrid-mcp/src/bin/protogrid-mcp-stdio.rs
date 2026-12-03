// SPDX-License-Identifier: MPL-2.0
//! `protogrid-mcp-stdio`: lets stdio-only MCP clients talk to the running protogrid app.

use std::process::ExitCode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
	match protogrid_mcp::run_stdio_shim(None).await {
		Ok(()) => ExitCode::SUCCESS,
		Err(err) => {
			eprintln!("protogrid-mcp-stdio: {err}");
			ExitCode::FAILURE
		}
	}
}
