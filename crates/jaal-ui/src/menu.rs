//! The sidebar's right-click menus (docs/design/jaal.html, the "tab menu"
//! view): "every menu is the command bar's glass, one size down, and the
//! pointed row takes the accent tint".
//!
//! A menu is drawn inside the sidebar's own window, on top of its lists, not
//! in a window of its own over the page like the site controls. Windows
//! clips a child window wherever a sibling covers it, even where the sibling
//! is see-through, so a menu window would blank the sidebar rows around it.
//! Submenus open toward the page, inside the sidebar window.

use crate::sidebar::Id;
use gpui::{Div, ElementId, SharedString, Stateful, div, prelude::*, px};
use jaal_engine::Tab;

/// The design's menus are 220 DIPs wide; the sidebar is 236.
pub const WIDTH: f32 = 220.;
const SHADOW_ROOM: f32 = 24.;
pub const SUBMENU_ROOM: i32 = (WIDTH + SHADOW_ROOM) as i32;
pub const PADDING: f32 = 5.;
pub const ITEM_HEIGHT: f32 = 28.;
pub const SEPARATOR_HEIGHT: f32 = 9.;
pub const RADIUS: f32 = 11.;
/// How far a menu stays from the window's edges.
const EDGE: f32 = 8.;

pub fn surface(id: &'static str, theme: &crate::theme::Theme, shared: bool) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .flex()
        .flex_col()
        .p(px(PADDING))
        .rounded(px(RADIUS))
        .when(shared, |menu| {
            menu.relative().child(crate::overlay::body(id, RADIUS, 0.))
        })
        .bg(theme.menu)
        .border_1()
        .border_color(theme.glass_edge)
        .shadow(theme.glass_shadow.clone())
}

pub fn row(id: impl Into<ElementId>, theme: &crate::theme::Theme) -> Stateful<Div> {
    let highlight = theme.accent_fill;
    div()
        .id(id)
        .h(px(ITEM_HEIGHT))
        .flex_none()
        .px(px(9.))
        .flex()
        .items_center()
        .gap(px(9.))
        .rounded(px(7.))
        .hover(move |style| style.bg(highlight))
}

/// What a menu item does. The shell carries it out.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    AskAboutTab(Tab),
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
    CleanupFolderRule(Id),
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
    /// For the rows selected with Ctrl and Shift: a folder holding them,
    /// another space, the pinned list, Today, the favorites, or closed.
    FolderFromSelection,
    MoveSelectionToSpace(Id),
    PinSelection,
    UnpinSelection,
    FavoriteSelection,
    CloseSelection,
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

/// An open menu: what it lists and where its box's top-left corner is, in
/// the sidebar's DIPs.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenMenu {
    pub entries: Vec<Entry>,
    pub origin: (f32, f32),
    /// The submenu that is open: its row's index.
    pub sub: Option<usize>,
}

pub struct Submenu<'a> {
    pub index: usize,
    pub entries: &'a [Entry],
    pub origin: (f32, f32),
    height: f32,
}

impl OpenMenu {
    pub fn submenu(&self, viewport_height: f32, sidebar_right: bool) -> Option<Submenu<'_>> {
        let index = self.sub?;
        let Entry::Submenu { entries, .. } = self.entries.get(index)? else {
            return None;
        };
        let height = box_height(entries);
        Some(Submenu {
            index,
            entries,
            origin: submenu_origin(
                self.origin,
                entry_top(&self.entries, index),
                height,
                viewport_height,
                sidebar_right,
            ),
            height,
        })
    }
}

impl Submenu<'_> {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (left, top) = self.origin;
        x >= left && x <= left + WIDTH && y >= top && y <= top + self.height
    }

    pub fn sidebar_reach(&self, sidebar_width: i32, sidebar_right: bool) -> i32 {
        let x = self.origin.0;
        if sidebar_right {
            sidebar_width + (SHADOW_ROOM - x).max(0.).ceil() as i32
        } else {
            (x + WIDTH + SHADOW_ROOM).ceil() as i32
        }
    }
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
fn entry_top(entries: &[Entry], index: usize) -> f32 {
    PADDING + box_height(&entries[..index.min(entries.len())]) - 2. * PADDING
}

/// Where a submenu's box goes, in the sidebar's DIPs: beside the menu, its
/// first row level with the row that opened it, kept inside the window's
/// height. It opens toward the page: right of the menu, or left of it when
/// the sidebar is on the right. The sidebar's window reaches over the page
/// for it.
fn submenu_origin(
    menu_origin: (f32, f32),
    row_top: f32,
    sub_height: f32,
    height: f32,
    sidebar_right: bool,
) -> (f32, f32) {
    // A few DIPs of overlap, so the pointer crosses no gap.
    const OVERLAP: f32 = 4.;
    let x = if sidebar_right {
        menu_origin.0 - WIDTH + OVERLAP
    } else {
        menu_origin.0 + WIDTH - OVERLAP
    };
    let y = (menu_origin.1 + row_top - PADDING)
        .min(height - EDGE - sub_height)
        .max(EDGE);
    (x, y)
}

/// Where the box goes for a click at `at` in a sidebar `height` DIPs tall:
/// down and right of the pointer, kept inside the sidebar, and above the
/// pointer where the sidebar ends.
pub fn box_origin(at: (f32, f32), menu_height: f32, height: f32, sidebar_width: f32) -> (f32, f32) {
    let (x, y) = at;
    let left = x.min(sidebar_width - EDGE - WIDTH).max(EDGE);
    let top = if y + menu_height > height - EDGE {
        (y - menu_height).max(EDGE)
    } else {
        y
    };
    (left, top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_submenu_opens_beside_its_row_toward_the_page() {
        let entries = vec![
            Entry::item(None, "Copy link", Action::NewSpace),
            Entry::Separator,
            Entry::submenu(None, "Later", vec![]),
        ];
        assert_eq!(entry_top(&entries, 0), 5.);
        assert_eq!(entry_top(&entries, 2), 5. + 28. + 9.);
        // Left sidebar: to the right, level with the row.
        assert_eq!(
            submenu_origin((8., 200.), 42., 100., 800., false),
            (8. + 220. - 4., 200. + 42. - 5.)
        );
        // Right sidebar: to the left. Near the bottom it moves up.
        assert_eq!(
            submenu_origin((8., 700.), 42., 100., 800., true),
            (8. - 220. + 4., 800. - 8. - 100.)
        );
    }

    #[test]
    fn the_sidebar_window_contains_the_snooze_choice_on_either_side() {
        let menu = OpenMenu {
            entries: vec![Entry::submenu(
                None,
                "Later",
                vec![Entry::item(None, "In 3 hours", Action::NewSpace)],
            )],
            origin: (8., 740.),
            sub: Some(0),
        };
        let sidebar_width = 236;
        for right in [false, true] {
            let submenu = menu.submenu(760., right).expect("open Later submenu");
            let (x, y) = submenu.origin;
            let width = submenu.sidebar_reach(sidebar_width, right);
            let offset = if right {
                (width - sidebar_width) as f32
            } else {
                0.
            };
            let choice_x = x + WIDTH / 2.;
            let choice_y = y + PADDING + ITEM_HEIGHT / 2.;
            assert!(submenu.contains(choice_x, choice_y));
            assert!(!submenu.contains(choice_x, y - 1.));
            assert!(x + offset >= 0. && x + offset + WIDTH <= width as f32);
            assert!(choice_y < 760.);
        }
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

    #[test]
    fn a_menu_fills_the_sidebar_at_the_pointers_height_and_flips_up_at_the_bottom() {
        // 220 DIPs in a 236 DIP sidebar: always 8 DIPs in from its edge.
        assert_eq!(box_origin((10., 200.), 100., 800., 236.), (8., 200.));
        assert_eq!(box_origin((200., 200.), 100., 800., 236.), (8., 200.));
        // Near the bottom it opens above the pointer.
        assert_eq!(box_origin((10., 750.), 100., 800., 236.), (8., 650.));
    }

    #[test]
    fn in_a_wider_sidebar_a_menu_opens_at_the_pointer_and_stays_inside() {
        assert_eq!(box_origin((60., 200.), 100., 800., 360.), (60., 200.));
        assert_eq!(
            box_origin((300., 200.), 100., 800., 360.),
            (360. - 8. - 220., 200.)
        );
    }
}
