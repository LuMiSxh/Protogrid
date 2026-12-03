// SPDX-License-Identifier: MPL-2.0
use protogrid_app::app::{State, WINDOW, close_request, global_key, poll, quit_request, setup, view};
use protogrid_app::settings;
use rune::{App, AppSpec};

fn main() {
	// A normal quit otherwise ends the process without dropping `State`, which would leave the MCP
	// instance file (and its token) behind.
	rune::orderly_exit();
	App::new(AppSpec {
		on_key: Some(global_key),
		setup: Some(setup),
		poll: Some(poll),
		// The config dir is resolved here, at the edge; State takes it as an input.
		..AppSpec::new(
			"Protogrid",
			WINDOW,
			|| State::new(settings::dir().as_deref()),
			view,
		)
	})
	.on_close_request(close_request)
	.on_quit_request(quit_request)
	.run();
}
