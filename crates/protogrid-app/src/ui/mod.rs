// SPDX-License-Identifier: MPL-2.0
//! The reusable elements of the chrome: colours and type in [`tokens`], floating [`glass`] and matte
//! bodies, and one file per primitive family. Nothing here owns layout or state; callers key and
//! wire it.

pub mod button;
pub mod chip;
pub mod glass;
pub mod icons;
pub mod input;
pub mod layout;
pub mod scroll;
pub mod tabs;
pub mod text;
pub mod tokens;
pub mod tooltip;

pub use button::{button, button_danger, button_state, icon_button, toggle, toggle_accent};
pub use chip::{chip, key_hint, segmented};
pub use glass::{glass, glass_row, matte};
pub use input::{framed, input};
pub use layout::{separator, spacer};
pub use scroll::{scroll_fill, scroll_list, scrollbar};
pub use tabs::{TAB, tab, tabs};
pub use text::{ICON, Icon, dim, heading, icon, icon_sized, label, number, title};
pub use tokens::{
	HEADING, LABEL, NUMBER, colors, gas_cover, power_cover, presence, radius, rarity_color, space,
	tone_color, warning,
};
pub use tooltip::tooltip;
