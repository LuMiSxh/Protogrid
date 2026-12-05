// SPDX-License-Identifier: MPL-2.0
//! The protogrid sheet editor on Rune: a toolkit-free gesture state machine in [`editor`] and a thin
//! Rune shell in [`app`] that feeds it events and draws the [`scene`] it derives from the blueprint.

pub mod app;
pub mod area;
pub mod camera;
pub mod comments;
pub mod editor;
pub mod flash;
pub mod input;
pub mod keymap;
pub mod layers;
pub mod mcp;
pub mod palette;
pub mod persist;
pub mod pieces;
pub mod planner;
pub mod recent;
pub mod recipes;
pub mod review;
pub mod scene;
pub mod selection;
pub mod settings;
pub mod share;
pub mod sheets;
pub mod shell;
pub mod sim;
pub mod sim_controls;
pub mod sprites;
pub mod stats;
pub mod supply;
pub mod ticks;
pub mod toolbar;
pub mod topbar;
pub mod ui;
