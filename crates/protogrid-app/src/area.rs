// SPDX-License-Identifier: MPL-2.0
//! The sheet area dialog: the region and area presets, the AIC size and whether the sheet builds
//! outside it. Saving goes through [`crate::editor::Editor::resize_sheet`], so the blueprint stays the one source.

use protogrid_core::{Rect, Sheet};
use rune::{El, PopupItem, PopupMenu, TextEdit, Tx, el, row, text};

use crate::app::State;
use crate::ui::{self, colors};

/// The region select's key: the dialog button, and the anchor its menu opens at.
const REGION: &str = "area-region";
/// The area select's key: the dialog button, and the anchor its menu opens at.
const PRESET: &str = "area-preset";

/// A game region whose areas the dialog offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
	ValleyIv,
	Wuling,
}

impl Region {
	pub fn label(self) -> &'static str {
		match self {
			Self::ValleyIv => "Valley IV",
			Self::Wuling => "Wuling",
		}
	}

	fn presets(self) -> &'static [Preset] {
		match self {
			Self::ValleyIv => &VALLEY_IV,
			Self::Wuling => &WULING,
		}
	}
}

/// One gameheads build area and its AIC side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
	pub name: &'static str,
	pub size: u16,
}

const VALLEY_IV: [Preset; 6] = [
	Preset {
		name: "The Hub Lv.1",
		size: 38,
	},
	Preset {
		name: "The Hub Lv.2",
		size: 52,
	},
	Preset {
		name: "The Hub Lv.3",
		size: 70,
	},
	Preset {
		name: "Valley Pass Lv.3",
		size: 40,
	},
	Preset {
		name: "Originium Science Park Lv.3",
		size: 40,
	},
	Preset {
		name: "Power Plateau Lv.3",
		size: 40,
	},
];

const WULING: [Preset; 10] = [
	Preset {
		name: "Wuling City Lv.3",
		size: 80,
	},
	Preset {
		name: "Jingyu Valley Lv.3",
		size: 50,
	},
	Preset {
		name: "Marker Stone Lv.3",
		size: 50,
	},
	Preset {
		name: "Yinglung Pass Lv.1",
		size: 30,
	},
	Preset {
		name: "Yinglung Pass Lv.2",
		size: 40,
	},
	Preset {
		name: "Yinglung Pass Lv.3",
		size: 50,
	},
	Preset {
		name: "Old Dam Lv.1",
		size: 45,
	},
	Preset {
		name: "Old Dam Lv.2",
		size: 55,
	},
	Preset {
		name: "Old Dam Lv.3",
		size: 65,
	},
	Preset {
		name: "Yuanyuan Manor Farmland",
		size: 38,
	},
];

/// The presets of `region`, in menu order.
pub fn presets(region: Region) -> &'static [Preset] {
	region.presets()
}

/// The region and preset a square AIC side matches, or Valley IV and Custom.
pub fn infer(w: u16, h: u16) -> (Region, Option<Preset>) {
	if w != h {
		return (Region::ValleyIv, None);
	}
	for region in [Region::ValleyIv, Region::Wuling] {
		if let Some(preset) = presets(region).iter().find(|preset| preset.size == w) {
			return (region, Some(*preset));
		}
	}
	(Region::ValleyIv, None)
}

/// The AIC width and height a dialog starts with.
pub fn default_size(sheet: &Sheet) -> (u16, u16) {
	sheet.aic_size()
}

/// The AIC side the dialog suggests for `content`: its bounds grown by one tile on every side,
/// clamped to the dialog's 2..200 range.
pub fn fit_size(content: Option<Rect>) -> (u16, u16) {
	let side = |value: i32| u16::try_from(value.clamp(2, 200)).unwrap_or(200);
	content.map_or((2, 2), |rect| (side(rect.w + 2), side(rect.h + 2)))
}

/// The total sheet size and margin for an AIC size: build-outside adds 16 tiles on every side.
pub fn resize(w: u16, h: u16, outside: bool) -> (u16, u16, u16) {
	match outside {
		true => (w + 32, h + 32, 16),
		false => (w, h, 0),
	}
}

/// The draft of the area dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
	pub region: Region,
	/// The area preset, or `None` for Custom.
	pub area: Option<Preset>,
	pub outside: bool,
	pub error: Option<String>,
}

impl Draft {
	pub fn from_sheet(sheet: &Sheet) -> Self {
		let (w, h) = default_size(sheet);
		let (region, area) = infer(w, h);
		Self {
			region,
			area,
			outside: sheet.margin == 16,
			error: None,
		}
	}
}

impl State {
	/// Opens the area dialog on the current sheet.
	pub(crate) fn open_area(&mut self) {
		let sheet = {
			let session = self.editor.session();
			session.blueprint().sheet(self.editor.sheet()).cloned()
		};
		let Some(sheet) = sheet else {
			return;
		};
		let (w, h) = default_size(&sheet);
		self.area_width = TextEdit::new(w.to_string());
		self.area_height = TextEdit::new(h.to_string());
		self.area = Some(Draft::from_sheet(&sheet));
	}

	/// Opens the region dropdown.
	pub(crate) fn open_region_menu(&self, tx: &mut Tx) {
		let menu = PopupMenu::new()
			.item(PopupItem::new("valley-iv", Region::ValleyIv.label()))
			.item(PopupItem::new("wuling", Region::Wuling.label()));
		tx.popup_menu(menu, REGION, |s: &mut State, picked: Option<&str>, _: &mut Tx| {
			let region = match picked {
				Some("valley-iv") => Region::ValleyIv,
				Some("wuling") => Region::Wuling,
				_ => return,
			};
			if let Some(draft) = &mut s.area {
				draft.region = region;
				draft.area = None;
			}
		});
	}

	/// Opens the area dropdown for the chosen region.
	pub(crate) fn open_area_menu(&self, tx: &mut Tx) {
		let Some(draft) = &self.area else {
			return;
		};
		let region = draft.region;
		let mut menu = PopupMenu::new();
		for (index, preset) in presets(region).iter().enumerate() {
			menu = menu.item(PopupItem::new(format!("preset-{index}"), preset.name));
		}
		menu = menu.item(PopupItem::new("custom", "Custom"));
		tx.popup_menu(
			menu,
			PRESET,
			move |s: &mut State, picked: Option<&str>, _: &mut Tx| {
				let Some(picked) = picked else {
					return;
				};
				if picked == "custom" {
					if let Some(draft) = &mut s.area {
						draft.area = None;
					}
					return;
				}
				let index = picked
					.strip_prefix("preset-")
					.and_then(|index| index.parse::<usize>().ok());
				let Some(preset) = index.and_then(|index| presets(region).get(index)).copied() else {
					return;
				};
				if let Some(draft) = &mut s.area {
					draft.area = Some(preset);
				}
				s.area_width = TextEdit::new(preset.size.to_string());
				s.area_height = TextEdit::new(preset.size.to_string());
			},
		);
	}

	/// Fills the AIC fields from what the current sheet holds.
	pub(crate) fn fit_area(&mut self) {
		let (w, h) = fit_size(self.editor.content_bounds());
		self.area_width = TextEdit::new(w.to_string());
		self.area_height = TextEdit::new(h.to_string());
		if let Some(draft) = &mut self.area {
			draft.area = None;
		}
	}

	/// Saves the draft through the core; a refusal keeps the dialog open with its message.
	pub(crate) fn save_area(&mut self) {
		let Some(draft) = self.area.clone() else {
			return;
		};
		let width = parse_side(&self.area_width.text).clamp(2, 200);
		let height = parse_side(&self.area_height.text).clamp(2, 200);
		let (w, h, margin) = resize(width, height, draft.outside);
		match self.editor.resize_sheet(w, h, margin) {
			Ok(()) => self.area = None,
			Err(error) => {
				if let Some(draft) = &mut self.area {
					draft.error = Some(error.message);
				}
			}
		}
	}
}

fn parse_side(text: &str) -> u16 {
	text.trim().parse().unwrap_or(2)
}

/// The area dialog, or an empty element while it is closed.
pub fn dialog(s: &State) -> El {
	let Some(draft) = &s.area else {
		return el();
	};
	let c = colors();
	let region = ui::button(REGION, draft.region.label())
		.on_press_tx(|s: &mut State, tx: &mut Tx| s.open_region_menu(tx));
	let area = ui::button(PRESET, draft.area.map_or("Custom", |preset| preset.name))
		.on_press_tx(|s: &mut State, tx: &mut Tx| s.open_area_menu(tx));
	let width = ui::framed(
		ui::input(&s.area_width, "area-width", "AIC width", "200").on_edit(|s: &mut State| &mut s.area_width),
	);
	let height = ui::framed(
		ui::input(&s.area_height, "area-height", "AIC height", "200")
			.on_edit(|s: &mut State| &mut s.area_height),
	);
	let fit = ui::button("area-fit", "Fit").on_press(|s: &mut State| s.fit_area());
	let outside = ui::toggle_accent("area-outside", "Build outside the area", draft.outside).on_press(
		|s: &mut State| {
			if let Some(draft) = &mut s.area {
				draft.outside = !draft.outside;
			}
		},
	);
	let mut card = el()
		.key("area-overlay")
		.absolute(0.0, 0.0)
		.w_full()
		.h_full()
		.center()
		// Without this every mounted descendant takes Rune's default 0.3 s fade, and the glass
		// frost keeps blending in long after the card is on screen: the modal lands whole.
		.instant_entrances()
		.child(
			ui::glass(ui::radius::LG)
				.key("area-dialog")
				.role("dialog")
				.label("Region, Area, and Size")
				.w(460.0)
				.padding(16.0)
				.gap(12.0)
				.border_gradient(1.0, c.accent, c.accent.alpha(0.35))
				.modal(true, |s: &mut State| s.area = None)
				.child(ui::heading("Region, Area, and Size"))
				.child(ui::label("Edit and save the region, area, and build size."))
				.child(row().gap(8.0).center_y().child(ui::label("Region")).child(region))
				.child(row().gap(8.0).center_y().child(ui::label("Area")).child(area))
				.child(
					row()
						.gap(8.0)
						.center_y()
						.child(ui::label("Size"))
						.child(width.grow(1.0))
						.child(ui::dim("×"))
						.child(height.grow(1.0))
						.child(fit),
				)
				.child(outside)
				.child(ui::label(
					"Adds 16 cells on every side. The yellow line marks the AIC area.",
				))
				.child(
					row()
						.gap(8.0)
						.child(ui::spacer())
						.child(ui::button("area-cancel", "Cancel").on_press(|s: &mut State| s.area = None))
						.child(ui::button("area-save", "Save").on_press(|s: &mut State| s.save_area())),
				),
		);
	if let Some(error) = &draft.error {
		card = card.child(text(error.clone()).font(ui::LABEL).color(c.danger));
	}
	card
}

#[cfg(test)]
mod tests;
