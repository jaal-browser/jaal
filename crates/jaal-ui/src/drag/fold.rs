//! Holding dragged rows on another row's middle makes a folder of them, as
//! Ardia's hold-to-group does. While they rest in the band the gap holds
//! still, so the row stays under them; the band is narrower than Ardia's
//! quarter-to-quarter so the row gives way to the gap a few DIPs past its
//! middle, and it widens once armed so a wobble doesn't lose the folder.

use super::{Dragged, Slot, SlotKind, slot_at};

/// The part of a row, top to bottom, where resting starts a folder.
pub const FOLD_BAND: (f32, f32) = (0.35, 0.65);
/// The same once the folder is armed.
pub const FOLD_BAND_ARMED: (f32, f32) = (0.15, 0.85);
/// How long the dragged rows rest on a row before it arms, as in Ardia.
pub const FOLD_HOLD_SECS: f32 = 0.25;
/// How far, in DIPs, the pointer may drift while resting.
pub const FOLD_SLOP: f32 = 4.;

/// The row a dragged row's middle at `y` rests on, when that row can hold a
/// folder with it: a Today tab or a pinned page, not a folder or the gap.
/// `armed` is the row already armed, whose band is wider.
pub fn fold_row(slots: &[Slot], y: f32, armed: Option<Dragged>) -> Option<Dragged> {
    let slot = &slots[slot_at(slots, y)?];
    let row = match &slot.kind {
        SlotKind::Tab { tab, .. } => Dragged::Tab(*tab),
        SlotKind::Node { id, facts, .. } if !facts.folder => Dragged::Node(*id),
        _ => return None,
    };
    let (from, to) = if armed == Some(row) {
        FOLD_BAND_ARMED
    } else {
        FOLD_BAND
    };
    let r = (y - slot.top) / (slot.bottom - slot.top).max(1.);
    (r > from && r < to).then_some(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drag::{PinFacts, Target};
    use jaal_engine::Tab;

    fn tab(n: u32) -> Tab {
        Tab::from_raw(jaal_engine::sys::jaal_handle {
            slot: n,
            generation: 1,
        })
    }

    fn node(id: u64, folder: bool) -> SlotKind {
        SlotKind::Node {
            id,
            depth: 0,
            facts: PinFacts {
                folder,
                before: Target::PINNED_END,
                after: vec![Target::PINNED_END],
            },
        }
    }

    /// Rows 0 to 34, 36 to 70 and 72 to 106.
    fn rows(kinds: Vec<SlotKind>) -> Vec<Slot> {
        kinds
            .into_iter()
            .enumerate()
            .map(|(index, kind)| Slot {
                kind,
                top: index as f32 * 36.,
                bottom: index as f32 * 36. + 34.,
            })
            .collect()
    }

    #[test]
    fn a_tabs_middle_folds_and_its_edges_do_not() {
        let slots = rows(vec![
            SlotKind::Tab {
                tab: tab(1),
                next: Some(tab(2)),
            },
            SlotKind::Tab {
                tab: tab(2),
                next: None,
            },
        ]);
        assert_eq!(fold_row(&slots, 17., None), Some(Dragged::Tab(tab(1))));
        assert_eq!(fold_row(&slots, 53., None), Some(Dragged::Tab(tab(2))));
        // Six DIPs above the middle, where a reorder still happens.
        assert_eq!(fold_row(&slots, 47., None), None);
        assert_eq!(fold_row(&slots, 38., None), None);
    }

    #[test]
    fn an_armed_row_keeps_its_folder_closer_to_its_edges() {
        let slots = rows(vec![SlotKind::Tab {
            tab: tab(1),
            next: None,
        }]);
        let row = Dragged::Tab(tab(1));
        assert_eq!(fold_row(&slots, 8., None), None);
        assert_eq!(fold_row(&slots, 8., Some(row)), Some(row));
        assert_eq!(fold_row(&slots, 2., Some(row)), None);
    }

    #[test]
    fn pinned_pages_fold_but_folders_and_the_gap_do_not() {
        let slots = rows(vec![node(1, false), node(2, true), SlotKind::Gap]);
        assert_eq!(fold_row(&slots, 17., None), Some(Dragged::Node(1)));
        assert_eq!(fold_row(&slots, 53., None), None);
        assert_eq!(fold_row(&slots, 89., None), None);
    }
}
