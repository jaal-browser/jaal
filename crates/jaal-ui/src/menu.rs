//! The sidebar's right-click menus (docs/design/jaal.html, the "tab menu"
//! view): "every menu is the command bar's glass, one size down, and the
//! pointed row takes the accent tint".
//!
//! A menu is drawn inside the sidebar's own window, on top of its lists, not
//! in a window of its own over the page like the site controls. Windows
//! clips a child window wherever a sibling covers it, even where the sibling
//! is see-through, so a menu window would blank the sidebar rows around it.
//! The menu fits the sidebar's width, so it stays inside it.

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

/// What a menu item does. The shell carries it out.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    CopyLink(String),
    CloseTab(Tab),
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
        shortcut: Option<&'static str>,
        action: Action,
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

    pub fn with_shortcut(self, keys: &'static str) -> Self {
        match self {
            Entry::Item {
                icon,
                label,
                action,
                ..
            } => Entry::Item {
                icon,
                label,
                shortcut: Some(keys),
                action,
            },
            Entry::Separator => Entry::Separator,
        }
    }
}

/// An open menu: what it lists and where its box's top-left corner is, in
/// the sidebar's DIPs.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenMenu {
    pub entries: Vec<Entry>,
    pub origin: (f32, f32),
}

pub fn box_height(entries: &[Entry]) -> f32 {
    2. * PADDING
        + entries
            .iter()
            .map(|entry| match entry {
                Entry::Item { .. } => ITEM_HEIGHT,
                Entry::Separator => SEPARATOR_HEIGHT,
            })
            .sum::<f32>()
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
