// SPDX-License-Identifier: MPL-2.0
//! The array areas a sheet's forges of luminance project, and the kind and level each holds.
//!
//! Two projections that share every tile stack: a pure stack raises its kind's level, and a
//! Luminous stack beside a Turbid one makes an Equilibrium array. Anything else the game rejects,
//! which [`crate::validate`] checks.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::catalog::{BuildingDef, Catalog, Formation, FormationKind, FormationKindRule, Side};
use crate::geometry::{Rect, Tile};
use crate::model::{Facility, FacilityId, Sheet};

/// One projected array area: the stack of slots that share its tiles, and what they make of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArrayArea {
	pub rect: Rect,
	pub kind: FormationKind,
	/// How many stacked projections the area counts, capped by the kind's `survives` length.
	pub level: u8,
	/// The `(facility, slot)` pairs whose areas stack here, in sheet order.
	pub slots: Vec<(FacilityId, u8)>,
}

impl ArrayArea {
	/// The kind's rule, or `None` when the catalog names no such kind.
	pub fn rule<'a>(&self, catalog: &'a Catalog) -> Option<&'a FormationKindRule> {
		catalog.formation.as_ref()?.kinds.get(&self.kind)
	}
}

/// The kind one slot projects: its entry in `settings.formation`, or the default `Luminous`.
pub fn slot_kind(facility: &Facility, slot: u8) -> FormationKind {
	facility
		.settings
		.formation
		.get(usize::from(slot))
		.copied()
		.unwrap_or(FormationKind::Luminous)
}

/// The area one slot projects: `size` tiles square, `gap` tiles off the rotated footprint's edge
/// on the slot's side, centred along it. `None` when the building projects no such slot.
pub fn slot_rect(facility: &Facility, def: &BuildingDef, formation: &Formation, slot: u8) -> Option<Rect> {
	let slots = def.formation_slots.as_ref()?;
	let side = facility.rotation.side(*slots.get(usize::from(slot))?);
	let size = i32::from(formation.size);
	let gap = i32::from(formation.gap);
	let (w, h) = facility.rotation.extent(def.size);
	let (dx, dy) = match side {
		Side::North => ((w - size) / 2, -(gap + size)),
		Side::East => (w + gap, (h - size) / 2),
		Side::South => ((w - size) / 2, h + gap),
		Side::West => (-(gap + size), (h - size) / 2),
	};
	Some(Rect {
		min: Tile::new(facility.at.x + dx, facility.at.y + dy),
		w: size,
		h: size,
	})
}

/// What a stack of kinds makes: one of each kind is an Equilibrium array, a pure stack raises its
/// kind's level. `caps` is each kind's level cap, the length of its survival list; `None` when the
/// stack is empty or its kind has no levelled rule.
pub fn stack(kinds: &[FormationKind], caps: &BTreeMap<FormationKind, usize>) -> Option<(FormationKind, u8)> {
	let luminous = kinds.iter().filter(|&k| *k == FormationKind::Luminous).count();
	let turbid = kinds.len() - luminous;
	let (kind, count) = if luminous > 0 && turbid > 0 {
		(FormationKind::Equilibrium, luminous.min(turbid))
	} else if luminous > 0 {
		(FormationKind::Luminous, luminous)
	} else if turbid > 0 {
		(FormationKind::Turbid, turbid)
	} else {
		return None;
	};
	let cap = u8::try_from(*caps.get(&kind)?).unwrap_or(u8::MAX);
	if cap == 0 {
		return None;
	}
	Some((kind, u8::try_from(count).unwrap_or(u8::MAX).min(cap)))
}

/// Every array area the sheet's forges project, grouped by exact area and sorted by it. The stack
/// of a group is what the group holds, in sheet order; a group the catalog cannot type is dropped.
pub fn areas(sheet: &Sheet, catalog: &Catalog) -> Vec<ArrayArea> {
	let Some(formation) = catalog.formation.as_ref() else {
		return Vec::new();
	};
	let caps: BTreeMap<FormationKind, usize> = formation
		.kinds
		.iter()
		.map(|(kind, rule)| (*kind, rule.survives.len()))
		.collect();
	let mut grouped: BTreeMap<Rect, Vec<(FacilityId, u8, FormationKind)>> = BTreeMap::new();
	for (&id, facility) in &sheet.facilities {
		let Some(def) = catalog.building(&facility.building) else {
			continue;
		};
		let Some(slots) = def.formation_slots.as_ref() else {
			continue;
		};
		for (slot, _) in slots.iter().enumerate() {
			let Some(rect) = slot_rect(facility, def, formation, slot as u8) else {
				continue;
			};
			let kind = slot_kind(facility, slot as u8);
			grouped.entry(rect).or_default().push((id, slot as u8, kind));
		}
	}
	grouped
		.into_iter()
		.filter_map(|(rect, projections)| {
			let kinds = projections.iter().map(|(_, _, kind)| *kind).collect::<Vec<_>>();
			let (kind, level) = stack(&kinds, &caps)?;
			let slots = projections
				.into_iter()
				.map(|(facility, slot, _)| (facility, slot))
				.collect();
			Some(ArrayArea {
				rect,
				kind,
				level,
				slots,
			})
		})
		.collect()
}

#[cfg(test)]
mod tests;
