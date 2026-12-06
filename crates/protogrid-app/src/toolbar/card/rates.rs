// SPDX-License-Identifier: MPL-2.0
//! The card's storage, rate and limit rows.

use super::*;

/// A Protocol Stash's mode: local holds items, remote sends them to the depot every 15 seconds.
pub(super) fn storage_row(facility: FacilityId, storage: &StorageCard) -> El {
	let remote = storage.mode == StorageMode::Remote;
	let mode = |key: &str, label: &str, lit: bool, target: StorageMode| {
		ui::chip(key, label, lit).on_press(move |s: &mut State| {
			s.editor.handle(Event::Command(Command::SetStorageMode {
				facility,
				mode: target,
			}));
		})
	};
	row()
		.key("toolbar-storage")
		.h(ROW)
		.px(8.0)
		.gap(6.0)
		.center_y()
		.child(ui::label("Storage"))
		.child(ui::spacer())
		.child(mode(
			"toolbar-storage-remote",
			"Remote",
			remote,
			StorageMode::Remote,
		))
		.child(mode(
			"toolbar-storage-local",
			"Local",
			!remote,
			StorageMode::Local,
		))
}

/// The rate of a source with buttons that change it by a step, or clear it.
pub(super) fn rate_row(facility: FacilityId, per_minute: Option<f64>, cap: f64) -> El {
	let set = move |rate: Option<f64>| {
		move |s: &mut State| {
			s.editor
				.handle(Event::Command(Command::SetSourceRate { facility, rate }));
		}
	};
	let now = per_minute.unwrap_or(0.0);
	row()
		.key("toolbar-source-rate")
		.h(ROW)
		.gap(6.0)
		.center_y()
		.child(ui::label("Delivers per minute"))
		.child(ui::spacer())
		.child(ui::number(format!("{now:.1}")))
		.child(ui::chip("toolbar-source-down", "-", false).on_press(set(lowered(now))))
		.child(ui::chip("toolbar-source-up", "+", false).on_press(set(Some((now + RATE_STEP).min(cap)))))
		.child(ui::chip("toolbar-source-clear", "Clear", false).on_press(set(None)))
}

/// A rate one step lower, or `None` (clear) when that reaches zero.
fn lowered(rate: f64) -> Option<f64> {
	Some(rate - RATE_STEP).filter(|lower| *lower > 0.0)
}

/// One chip per legal flow limit, and one for no limit; the chip of the current limit is lit.
pub(super) fn limits(facility: FacilityId, control: &Control) -> El {
	let chips = std::iter::once(None).chain(control.limits.iter().copied().map(Some));
	chips.fold(
		row()
			.key("toolbar-limits")
			.h(HEIGHT)
			.px(6.0)
			.gap(4.0)
			.center_y()
			.child(ui::dim("Per minute")),
		|chips, limit| {
			let settings = Settings {
				limit,
				..control.settings.clone()
			};
			chips.child(
				ui::chip(
					&format!(
						"toolbar-limit-{}",
						limit.map_or("none".to_owned(), |n| n.to_string())
					),
					&limit.map_or("Any".to_owned(), |n| n.to_string()),
					control.settings.limit == limit,
				)
				// Eleven limits must share the card's width, so these chips are tighter than most.
				.px(6.0)
				.on_press(move |s: &mut State| {
					s.editor.handle(Event::Command(Command::Configure {
						facility,
						settings: settings.clone(),
					}));
				}),
			)
		},
	)
}

pub(super) fn el_bar(selected: bool) -> El {
	rune::el().w(2.0).h(18.0).fill(if selected {
		colors().accent
	} else {
		rune::Color::TRANSPARENT
	})
}
