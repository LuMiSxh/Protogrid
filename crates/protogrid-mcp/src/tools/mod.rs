// SPDX-License-Identifier: MPL-2.0
//! The tools an agent calls. Ops cross the boundary through their own serde shape, so a new op
//! needs no change here.
//!
//! One module per topic adds its handlers to [`AgentTools`]; `call` dispatches by tool name.

mod analysis;
mod catalog;
mod error;
mod history;
mod ops;
mod plan;
mod sheet;
mod specs;
mod tick;

use protogrid_core::Session;
use serde::Deserialize;
use serde_json::Value;

pub use error::ToolError;
pub use specs::ToolSpec;

use self::catalog::{catalog_json, search_json};
use self::tick::{TickResetArgs, TickRunArgs, TickSlot, TickStateArgs};
use crate::shared::{Change, SharedSession, Step};

/// How much of a result a tool keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detail {
	/// The counters and statuses only.
	Summary,
	Full,
}

impl Detail {
	/// The detail a `summary_only` argument asks for.
	fn of(summary_only: bool) -> Self {
		if summary_only { Self::Summary } else { Self::Full }
	}
}

/// The tool surface over a [`SharedSession`].
#[derive(Clone)]
pub struct AgentTools {
	shared: SharedSession,
	ticks: TickSlot,
}

impl AgentTools {
	pub fn new(shared: SharedSession) -> Self {
		Self {
			shared,
			ticks: TickSlot::default(),
		}
	}

	pub fn call(&self, name: &str, args: Value) -> Result<Value, ToolError> {
		match name {
			"get_blueprint" => self.get_blueprint(parse(args)?),
			"overview" => self.overview(parse(args)?),
			"set_focus" => self.set_focus(parse(args)?),
			"list_catalog" => Ok(catalog_json(&self.shared.lock(), |_| true)),
			"search_catalog" => {
				let catalog::QueryArgs { query } = parse(args)?;
				Ok(search_json(&self.shared.lock(), &query.to_lowercase()))
			}
			"plan_production" => self.plan_production(parse(args)?),
			"apply_ops" => self.apply_ops(parse(args)?),
			"check_ops" => self.check_ops(parse(args)?),
			"validate" => Ok(self.validate()),
			"analyze" => self.analyze(parse(args)?),
			"route" => self.route(parse(args)?),
			"undo" => self.step_history(Session::undo, Step::Undone, Change::Undone),
			"redo" => self.step_history(Session::redo, Step::Redone, Change::Redone),
			"tick_reset" => self.tick_reset(parse::<TickResetArgs>(args)?),
			"tick_run" => self.tick_run(parse::<TickRunArgs>(args)?),
			"tick_state" => self.tick_state(parse::<TickStateArgs>(args)?),
			"get_connections" => self.get_connections(parse::<sheet::FacilityArgs>(args)?.facility),
			"get_journal" => Ok(self.get_journal(parse::<history::SinceArgs>(args)?.since)),
			other => Err(ToolError::new("UnknownTool", format!("unknown tool `{other}`"))),
		}
	}
}

fn parse<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, ToolError> {
	serde_json::from_value(args).map_err(|err| ToolError::new("InvalidArguments", err.to_string()))
}
