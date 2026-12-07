// SPDX-License-Identifier: MPL-2.0
use protogrid_app::app::application;

fn main() {
	// A normal quit otherwise ends the process without dropping `State`, which would leave the MCP
	// instance file (and its token) behind.
	rune::orderly_exit();
	application().run();
}
