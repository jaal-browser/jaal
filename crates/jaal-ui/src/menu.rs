//! The sidebar's right-click menus (docs/design/jaal.html, the "tab menu"
//! view): "every menu is the command bar's glass, one size down, and the
//! pointed row takes the accent tint".
//!
//! Each menu box is placed in browser client DIPs and shown above the page.

use crate::sidebar::Id;
use gpui::SharedString;
use jaal_engine::Tab;

/// The design's menus are 220 DIPs wide; the sidebar is 236.
pub const WIDTH: f32 = 220.;
pub const PADDING: f32 = 5.;
pub const ITEM_HEIGHT: f32 = 28.;
pub const SEPARATOR_HEIGHT: f32 = 9.;
pub const RADIUS: f32 = 11.;
/// How far a menu stays from the window's edges.
const EDGE: f32 = 8.;
const SUBMENU_GAP: f32 = 2.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }
}

/// Places a box in the monitor's work area, in browser client DIPs.
/// A submenu's anchor is the top of its parent row.
pub fn place_menu(
    anchor: (f32, f32),
    size: (f32, f32),
    work_area: Rect,
    parent: Option<Rect>,
) -> Rect {
    let left = work_area.x + EDGE;
    let top = work_area.y + EDGE;
    let right = (work_area.right() - EDGE).max(left);
    let bottom = (work_area.bottom() - EDGE).max(top);
    let mut width = size.0.min(right - left);
    let height = size.1.min(bottom - top);
    let (mut x, mut y) = anchor;

    if let Some(parent) = parent {
        let right_start = parent.right() + SUBMENU_GAP;
        let left_end = parent.x - SUBMENU_GAP;
        let right_room = (right - right_start).max(0.);
        let left_room = (left_end - left).max(0.);
        let open_right = right_room >= width || (left_room < width && right_room >= left_room);
        // On an unusually narrow work area, keep the boxes disjoint even
        // when the submenu must truncate more of its labels.
        width = width.min(if open_right { right_room } else { left_room });
        x = if open_right {
            right_start
        } else {
            left_end - width
        };
        y -= PADDING;
    } else {
        if x + width > right {
            x -= width;
        }
        if y + height > bottom {
            y -= height;
        }
    }
    Rect {
        x: x.clamp(left, right - width),
        y: y.clamp(top, bottom - height),
        width,
        height,
    }
}

/// What a menu item does. The shell carries it out.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Settings,
    CopyLink(String),
    CloseTab(Tab),
    UnloadTab(Tab),
    /// Pins a Today tab in the space it is in.
    PinTab(Tab),
    /// Moves a pinned item's tab back to Today and forgets the item.
    Unpin(Id),
    FavoriteTab(Tab),
    FavoriteItem(Id),
    /// Takes a favorite out of the grid; its open tab goes to Today.
    RemoveFavorite(Id),
    MoveTabToSpace(Tab, Id),
    MoveNodeToSpace(Id, Id),
    /// A new folder in a pinned list, before this entry or at the end of the
    /// active space's.
    NewFolder(Option<Id>),
    RenameFolder(Id),
    /// Pins a tab into a folder, or moves a pinned item into one.
    MoveTabToFolder(Tab, Id),
    MoveNodeToFolder(Id, Id),
    /// Mutes the tab's sound, or turns it back on.
    MuteTab(Tab, bool),
    /// The command bar, for a new tab.
    NewTab,
    /// Hides the sidebar, as Ctrl+S does.
    HideSidebar,
    /// Puts the sidebar on the window's right edge (true) or left.
    SidebarRight(bool),
    /// Closes a Today tab until the time given (Unix seconds); the label
    /// says when, as "Tomorrow 9:00".
    Snooze(Tab, i64, String),
    /// Gives a folder the next of the six colors.
    RecolorFolder(Id),
    /// Removes a folder and keeps what it held.
    DeleteFolder(Id),
    NewSpace,
    EditSpace(Id),
    DeleteSpace(Id),
    /// Puts an extension's button in the address, or takes it out.
    PinExtension(String, bool),
    /// Opens the extension's page in chrome://extensions.
    ManageExtension(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Item {
        icon: Option<&'static str>,
        label: SharedString,
        /// Quiet text at the right end: a shortcut, or when a snooze ends.
        shortcut: Option<SharedString>,
        action: Action,
    },
    /// A row that opens a second menu beside this one.
    Submenu {
        icon: Option<&'static str>,
        label: SharedString,
        entries: Vec<Entry>,
    },
    Separator,
}

impl Entry {
    pub fn item(
        icon: Option<&'static str>,
        label: impl Into<SharedString>,
        action: Action,
    ) -> Self {
        Entry::Item {
            icon,
            label: label.into(),
            shortcut: None,
            action,
        }
    }

    pub fn submenu(
        icon: Option<&'static str>,
        label: impl Into<SharedString>,
        entries: Vec<Entry>,
    ) -> Self {
        Entry::Submenu {
            icon,
            label: label.into(),
            entries,
        }
    }

    pub fn with_shortcut(self, keys: impl Into<SharedString>) -> Self {
        match self {
            Entry::Item {
                icon,
                label,
                action,
                ..
            } => Entry::Item {
                icon,
                label,
                shortcut: Some(keys.into()),
                action,
            },
            other => other,
        }
    }
}

/// The entries and selection shared by the root menu and submenu.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenMenu {
    pub entries: Vec<Entry>,
    /// The submenu that is open: its row's index.
    pub sub: Option<usize>,
    pub popup: PopupMenu,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PopupMenu {
    pub root: Rect,
    pub root_corner: (bool, bool),
    pub work_area: Rect,
    pub submenu: Option<Rect>,
    pub highlight: [Option<usize>; 2],
    pub keyboard_level: usize,
    pub keyboard_pointer: Option<(f32, f32)>,
    pub pointer: Option<(f32, f32)>,
    pub aim: Option<((f32, f32), std::time::Instant)>,
}

pub fn box_height(entries: &[Entry]) -> f32 {
    2. * PADDING
        + entries
            .iter()
            .map(|entry| match entry {
                Entry::Item { .. } | Entry::Submenu { .. } => ITEM_HEIGHT,
                Entry::Separator => SEPARATOR_HEIGHT,
            })
            .sum::<f32>()
}

/// How far down its box an entry's row starts.
pub fn entry_top(entries: &[Entry], index: usize) -> f32 {
    PADDING + box_height(&entries[..index.min(entries.len())]) - 2. * PADDING
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_placement_flips_at_the_right_edge() {
        let work = Rect {
            x: 0.,
            y: 0.,
            width: 1000.,
            height: 700.,
        };
        for (anchor, right) in [(40., false), (980., true)] {
            let root = place_menu((anchor, 200.), (220., 180.), work, None);
            let child = place_menu((root.x, 290.), (220., 160.), work, Some(root));
            assert_eq!(child.y, 285.);
            if right {
                assert_eq!(root.right(), anchor);
                assert_eq!(child.right() + 2., root.x);
            } else {
                assert_eq!(root.x, anchor);
                assert_eq!(root.right() + 2., child.x);
            }
        }
    }

    #[test]
    fn popup_placement_moves_up_and_limits_tall_menus_to_the_work_area() {
        let work = Rect {
            x: -40.,
            y: -20.,
            width: 800.,
            height: 600.,
        };
        let root = place_menu((120., 550.), (220., 160.), work, None);
        assert_eq!(root.bottom(), 550.);
        let sub = place_menu((root.x, 520.), (220., 1000.), work, Some(root));
        assert_eq!(sub.y, -12.);
        assert_eq!(sub.bottom(), 572.);
        assert_eq!(sub.x, root.right() + 2.);
    }

    #[test]
    fn the_box_is_the_items_and_separators_plus_padding() {
        let entries = vec![
            Entry::item(None, "Copy link", Action::NewSpace),
            Entry::Separator,
            Entry::item(None, "Close tab", Action::NewSpace),
        ];
        assert_eq!(box_height(&entries), 2. * 5. + 28. + 9. + 28.);
    }
}
