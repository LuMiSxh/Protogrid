// SPDX-License-Identifier: MPL-2.0
//! Protocol Stash modes for the sheet's storage.

use protogrid_core::catalog::{BuildingId, Catalog, Storage};
use protogrid_core::{Blueprint, FacilityId, SheetId, StorageMode};
use rune::{El, col, row};

use crate::app::State;
use crate::recipes::building_name;
use crate::ui::{self, Icon};

/// A Protocol Stash on the blueprint and how it handles its contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
	pub facility: FacilityId,
	pub building: BuildingId,
	pub sheet: SheetId,
	pub sheet_name: String,
	pub mode: StorageMode,
}

pub fn stashes(blueprint: &Blueprint, catalog: &Catalog) -> Vec<Stash> {
	let mut found = Vec::new();
	for (&sheet, placed_sheet) in blueprint.sheets().iter() {
		for (&facility, placed) in &placed_sheet.facilities {
			let Some(def) = catalog.building(&placed.building) else {
				continue;
			};
			if def.storage != Some(Storage::Protocol) {
				continue;
			}
			found.push(Stash {
				facility,
				building: def.id.clone(),
				sheet,
				sheet_name: placed_sheet.name.clone(),
				mode: placed.settings.storage_mode,
			});
		}
	}
	found.sort_by_key(|stash| (stash.sheet, stash.facility));
	found
}

pub(super) fn stashes_section(s: &State, stashes: &[Stash]) -> El {
	let mut section = col()
		.key("supply-stashes")
		.gap(6.0)
		.child(ui::heading("Protocol Stashes"));
	if stashes.is_empty() {
		return section.child(ui::dim("No Protocol Stash placed."));
	}
	let catalog = s.editor.catalog();
	for stash in stashes {
		let facility = stash.facility;
		let remote = stash.mode.is_remote();
		let note = if remote {
			"6 slots · flushes every 15 s"
		} else {
			"6 slots · local only"
		};
		let mode_key = format!("stash-mode-{}", facility.0);
		let remote_key = format!("stash-remote-{}", facility.0);
		let local_key = format!("stash-local-{}", facility.0);
		section = section.child(
			col()
				.key(format!("stash-{}", facility.0))
				.gap(3.0)
				.child(
					row()
						.gap(8.0)
						.center_y()
						.child(ui::icon(&s.sprites, Icon::Building(&stash.building)))
						.child(ui::label(building_name(catalog, &stash.building).to_owned()))
						.child(ui::spacer())
						.child(ui::dim(stash.sheet_name.clone())),
				)
				.child(ui::segmented(
					&mode_key,
					[
						ui::chip(&remote_key, "Remote", remote).on_press(move |s: &mut State| {
							s.editor.set_storage_mode(facility, StorageMode::Remote);
						}),
						ui::chip(&local_key, "Local", !remote).on_press(move |s: &mut State| {
							s.editor.set_storage_mode(facility, StorageMode::Local);
						}),
					],
				))
				.child(ui::dim(note)),
		);
	}
	section
}
