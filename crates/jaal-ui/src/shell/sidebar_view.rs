//! The sidebar's lists (docs/design/jaal.html): favorites, the active
//! space's pinned tabs and folders, Today, and the space switcher. Every
//! entry can be dragged to another list or another space (drag_view.rs),
//! selected with Ctrl and Shift, and right-clicked for its menu.
//!
//! The lists live in `Layout` (sidebar.rs). The tabs live in the engine; this
//! file keeps track of each open tab's place and of the window's tab order,
//! and saves both whenever they change.

mod favorites;
mod foot;
mod menus;
mod rows;
mod today;

use super::drag_view::{Mark, lifted_shadow};
use super::{Shell, TabClose, TabRow, tab_element_id};
use crate::command_bar::BarMode;
use crate::drag::{self, Dragged, PinRow, SlotKind, Target};
use crate::icons;
use crate::log;
use crate::menu::{self, Action, Entry, OpenMenu};
use crate::motion;
use crate::sidebar::{self, Id, Node, Place, Saved, Spot};
use crate::space_editor::{self, Mode, SpaceEditor};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{TypeScale, radius, size, space};
use gpui::{
    AnimationExt, AnyElement, ClipboardItem, Context, Focusable, FontWeight, KeyBinding,
    MouseButton, MouseDownEvent, SharedString, Window, actions, anchored, deferred, div, point,
    prelude::*, px, svg,
};

actions!(
    sidebar_menu,
    [DismissMenu, NextSidebarControl, PreviousSidebarControl]
);

/// The key context of everything that floats in the sidebar and closes
/// with Esc: menus and the downloads popover.
pub(super) const MENU_CONTEXT: &str = "SidebarMenu";
pub(super) const SIDEBAR_CONTEXT: &str = "Sidebar";

pub fn bind_keys(cx: &mut gpui::App) {
    cx.bind_keys([
        KeyBinding::new("escape", DismissMenu, Some(MENU_CONTEXT)),
        KeyBinding::new("tab", NextSidebarControl, Some(SIDEBAR_CONTEXT)),
        KeyBinding::new("shift-tab", PreviousSidebarControl, Some(SIDEBAR_CONTEXT)),
    ]);
}
use jaal_engine::Tab;
use std::collections::HashSet;

/// A row in the sidebar's lists: the design's 34 DIPs, as asked on
/// 2026-12-03 ("the tabs' text and height a little larger").
pub(super) const ROW: f32 = 34.;
/// From a row's edge to its icon, and from the icon to its title. With the
/// sidebar's own 10 it puts every icon and label on one line 19 DIPs in.
const ROW_INSET: f32 = 9.;
/// The line between the pinned list and Today's tabs, with its actions.
const DIVIDER: f32 = 28.;

/// Favorites are big tiles; sidebar::favorite_columns says how many to a
/// row.
const FAVORITE_HEIGHT: f32 = 44.;
/// Their site icons are a size up from a row's.
const FAVORITE_ICON: f32 = 20.;
impl Shell {
    // Places and tab order ------------------------------------------------

    /// The open tab of a favorite or pinned item, if it has one.
    pub(super) fn tab_for(&self, place: Place) -> Option<Tab> {
        self.places
            .iter()
            .find(|(_, other)| **other == place)
            .map(|(tab, _)| *tab)
    }

    pub(super) fn row_for(&self, tab: Tab) -> Option<&TabRow> {
        self.tabs.iter().find(|row| row.tab == tab)
    }

    pub(super) fn on_tab_removed(&mut self, tab: Tab, window_closing: bool, keep_pin: bool) {
        self.strip.retain(|other| *other != tab);
        self.new_today.retain(|other| *other != tab);
        let place = self.places.remove(&tab);
        self.last_active.retain(|_, other| *other != tab);
        // The window's tabs leave one by one as it closes, and the session
        // brings them all back: the saved places must stay as they were.
        if window_closing {
            self.closing = true;
        }
        if !self.closing {
            if let Some(Place::Pinned(id)) = place
                && !keep_pin
            {
                self.layout.take_node(id);
            }
            self.save_layout();
        }
    }

    pub(super) fn on_tab_moved(&mut self, tab: Tab, index: usize) {
        // A move the sidebar made itself is already in the strip; applying it
        // again after later moves could undo them. Chrome reports moves in
        // the order they were asked for, so another move in between (a new
        // tab going to the top) leaves the queue as it is.
        if self.expected_moves.front() == Some(&(tab, index)) {
            self.expected_moves.pop_front();
            return;
        }
        self.strip.retain(|other| *other != tab);
        let index = index.min(self.strip.len());
        self.strip.insert(index, tab);
        self.save_layout();
    }

    pub(super) fn on_session_restored(&mut self) {
        self.restoring = None;
        self.startup_pages = false;
        self.save_layout();
    }

    /// Chrome posts insert and move events. Give queued events a chance to
    /// arrive before reconciling the sidebar's visible order with its strip.
    pub(super) fn schedule_tab_strip_sync(&mut self, cx: &mut Context<Self>) {
        if self.tab_strip_sync_scheduled
            || self.restoring.is_some()
            || self.startup_pages
            || self.closing
        {
            return;
        }
        self.tab_strip_sync_scheduled = true;
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, _| {
                this.tab_strip_sync_scheduled = false;
                this.sync_tab_strip();
            });
        })
        .detach();
    }

    fn sync_tab_strip(&mut self) {
        if self.closing {
            return;
        }
        let mut order = self.tab_order();
        let mut included: std::collections::HashSet<_> = order.iter().copied().collect();
        // Tabs outside the active space follow the visible ones. Keep their
        // relative order too, including newly opened tabs in those spaces.
        order.extend(
            self.new_today
                .iter()
                .rev()
                .chain(&self.strip)
                .copied()
                .filter(|tab| included.insert(*tab)),
        );
        if self.strip == order {
            self.new_today.clear();
            return;
        }
        let mut strip = self.strip.clone();
        for (index, tab) in order.into_iter().enumerate() {
            if strip.get(index) == Some(&tab) {
                continue;
            }
            let Some(from) = strip.iter().position(|other| *other == tab) else {
                continue;
            };
            if let Err(error) = self.engine.move_tab(tab, index) {
                log(&format!("ui: could not sync the tab strip: {error}"));
                break;
            }
            // Later moves in this batch use the new indexes. The posted
            // TabMoved events update self.strip and the saved layout.
            strip.remove(from);
            strip.insert(index, tab);
        }
    }

    /// The active tab changed to `tab`. Its space becomes the active one,
    /// unless a close in the active space caused it.
    pub(super) fn on_active_changed(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let space = self
            .places
            .get(&tab)
            .and_then(|place| self.space_of(*place));
        if self.hold_space {
            self.hold_space = false;
            if let Some(space) = space
                && space != self.layout.active_space
            {
                // The engine picked a neighbor from another space; stay, and
                // show this space's own last tab if it has one.
                if let Some(other) = self.best_tab_in(self.layout.active_space) {
                    let _ = self.engine.activate_tab(other);
                }
                return;
            }
        }
        if let Some(space) = space
            && space != self.layout.active_space
        {
            self.set_active_space(space, false, cx);
        }
        self.last_active.insert(self.layout.active_space, tab);
    }

    /// The tab a space shows when it becomes active: its last one, or its
    /// first Today tab, or its first open pinned tab.
    fn best_tab_in(&self, space: Id) -> Option<Tab> {
        if let Some(tab) = self.last_active.get(&space)
            && self.places.contains_key(tab)
        {
            return Some(*tab);
        }
        self.today_tabs(space).first().copied().or_else(|| {
            self.layout.space(space).and_then(|space| {
                sidebar::visible(&space.pinned)
                    .iter()
                    .find_map(|(_, node)| self.tab_for(Place::Pinned(node.id())))
            })
        })
    }

    /// The open tabs in the order the sidebar shows them: favorites, then
    /// the active space's pinned items (inside open folders), then its Today
    /// tabs. Ctrl+Tab and Ctrl+1 to 9 walk this order, as Chrome's walk its
    /// tab strip.
    pub(crate) fn tab_order(&self) -> Vec<Tab> {
        let mut order: Vec<Tab> = self
            .layout
            .favorites
            .iter()
            .filter_map(|saved| self.tab_for(Place::Favorite(saved.id)))
            .collect();
        if let Some(space) = self.layout.space(self.layout.active_space) {
            order.extend(
                sidebar::visible(&space.pinned)
                    .iter()
                    .filter_map(|(_, node)| self.tab_for(Place::Pinned(node.id()))),
            );
        }
        for thread in self.ai.threads.iter().filter(|thread| {
            self.settings.ai.threads_on()
                && !thread.closed
                && thread.space == self.layout.active_space
        }) {
            order.extend(self.owned_thread_tabs(thread));
        }
        order.extend(self.today_tabs(self.layout.active_space));
        order
    }

    /// The Today list's Clear: its tabs close and go to the Library.
    pub(super) fn clear_today(&mut self, cx: &mut Context<Self>) {
        let space = self.layout.active_space;
        let tabs = self.today_tabs(space);
        log(&format!("ui: clear {} tabs", tabs.len()));
        for tab in tabs {
            self.close_tab_in_place(tab);
        }
        let threads: Vec<_> = self
            .ai
            .threads
            .iter()
            .filter(|thread| thread.space == space && !thread.closed)
            .map(|thread| thread.id.clone())
            .collect();
        for id in threads {
            self.shelve_thread(&id, cx);
        }
        cx.notify();
    }

    /// Writes the layout, with each open tab's place in tab order. Not while
    /// the last session is still coming back: its places are being read.
    pub(super) fn save_layout(&mut self) {
        if self.restoring.is_some() {
            return;
        }
        let active = self.layout.active_space;
        self.layout.tabs = self
            .strip
            .iter()
            .map(|tab| {
                self.places
                    .get(tab)
                    .copied()
                    .unwrap_or(Place::Today(active))
            })
            .collect();
        if let Some(path) = &self.layout_path
            && let Err(error) = self.layout.save(path)
        {
            log(&format!("ui: could not save the sidebar: {error}"));
        }
    }

    // Spaces --------------------------------------------------------------

    pub(super) fn set_active_space(
        &mut self,
        space: Id,
        show_its_tab: bool,
        cx: &mut Context<Self>,
    ) {
        if self.layout.space(space).is_none() {
            return;
        }
        if space != self.layout.active_space {
            self.hide_thread(false, cx);
            log(&format!("ui: space {space}"));
            let place = |id: Id| self.layout.spaces.iter().position(|s| s.id == id);
            // Rows come in from the side the new space's button is on.
            self.space_shift = match (place(self.layout.active_space), place(space)) {
                (Some(from), Some(to)) if to < from => -1.,
                _ => 1.,
            };
            let from = self.theme_hues();
            self.layout.active_space = space;
            self.apply_space_theme();
            self.start_color_change(from);
            self.save_layout();
            self.schedule_tab_strip_sync(cx);
        }
        if show_its_tab {
            match self.best_tab_in(space) {
                Some(tab) => self.activate_tab(tab, cx),
                // An empty space starts with a new tab, as a new window does.
                None => self.open_command_bar(BarMode::NewTab, cx),
            }
        }
        cx.notify();
    }

    /// Room in the foot between its buttons: it holds the window.
    fn window_grab(&self, id: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        div().id(id).flex_1().h_full().on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, window, _| this.grab_window(event, window)),
        )
    }

    /// The space `step` places from the active one in the switcher (1 the
    /// next, -1 the one before), if there is one there: swipes and mouse
    /// buttons stop at the ends, as Arc's do.
    pub(super) fn space_beside(&self, step: isize) -> Option<Id> {
        let spaces = &self.layout.spaces;
        let here = spaces
            .iter()
            .position(|space| space.id == self.layout.active_space)?;
        let there = here.checked_add_signed(step)?;
        spaces.get(there).map(|space| space.id)
    }

    /// Moves to the space beside the active one, showing its tab.
    pub(super) fn step_space(&mut self, step: isize, cx: &mut Context<Self>) {
        if let Some(space) = self.space_beside(step) {
            self.set_active_space(space, true, cx);
        }
    }

    /// The window's colors follow the active space.
    pub(super) fn apply_space_theme(&mut self) {
        let space = self.layout.active();
        self.theme = self.settings_theme(&space.look);
        self.apply_window_style();
        // The space editor recolors itself; this often runs inside its own
        // update, where the sidebar can't reach it.
    }

    /// A change from the space editor, applied at once. `save` writes the
    /// file; a drag on the editor saves once, at its end.
    pub fn update_space(&mut self, space: sidebar::Space, save: bool, cx: &mut Context<Self>) {
        let id = space.id;
        if let Some(existing) = self.layout.space_mut(id) {
            existing.name = space.name;
            existing.icon = space.icon;
            existing.look = space.look;
        }
        if id == self.layout.active_space {
            // Whatever the space was changing to is now this.
            self.color_change = None;
            self.apply_space_theme();
        }
        if save {
            self.save_layout();
        }
        cx.notify();
    }

    /// The editor opened or closed its icon picker: the window reaches
    /// further over the page, or less far.
    pub fn space_editor_resized(&mut self, picker_open: bool, cx: &mut Context<Self>) {
        self.space_editor_picker = picker_open;
        self.apply_layout(cx);
    }

    /// Deletes a space. Its Today tabs close and its pinned items go with
    /// it, as in Arc; the last space can't go.
    pub fn delete_space(&mut self, id: Id, cx: &mut Context<Self>) {
        let was_active = id == self.layout.active_space;
        let Some(space) = self.layout.remove_space(id) else {
            return;
        };
        log(&format!("ui: deleted space {}", space.name));
        let mut closing = self.today_tabs(id);
        closing.extend(self.strip.iter().copied().filter(
            |tab| matches!(self.places.get(tab), Some(Place::Thread { space, .. }) if *space == id),
        ));
        for (_, node) in sidebar::visible(&space.pinned) {
            if let Some(tab) = self.tab_for(Place::Pinned(node.id())) {
                closing.push(tab);
            }
        }
        for tab in closing {
            let _ = self.engine.close_tab(tab);
        }
        if was_active {
            self.apply_space_theme();
            let space = self.layout.active_space;
            self.set_active_space(space, true, cx);
        }
        self.save_layout();
        self.schedule_tab_strip_sync(cx);
        cx.notify();
    }

    fn open_space_editor(
        &mut self,
        id: Id,
        mode: Mode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        let Some(space) = self.layout.space(id).cloned() else {
            return;
        };
        let shell = cx.entity().downgrade();
        let (system_dark, right, ai) = (self.dark, self.layout.sidebar_right, self.space_ai(id));
        self.space_editor = Some(cx.new(|cx| {
            SpaceEditor::new(shell, space, mode, system_dark, right, window, cx).with_ai(ai)
        }));
        self.space_editor_picker = false;
        self.apply_layout(cx);
        cx.notify();
    }

    pub fn close_space_editor(&mut self, cx: &mut Context<Self>) {
        if self.space_editor.take().is_some() {
            self.apply_layout(cx);
            cx.notify();
        }
    }

    /// The + at the bottom: a new space, previewed while it is edited.
    fn new_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.layout.add_space();
        self.set_active_space(id, false, cx);
        self.open_space_editor(id, Mode::New, window, cx);
    }

    // Menus ---------------------------------------------------------------

    pub(super) fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_space_editor(cx);
        let height = window.viewport_size().height.into();
        let sidebar_offset = if self.shared_overlay && self.layout.sidebar_right {
            (f32::from(window.viewport_size().width) - self.sidebar_width() as f32).max(0.)
        } else {
            0.
        };
        let origin = menu::box_origin(
            (
                f32::from(event.position.x) - sidebar_offset,
                event.position.y.into(),
            ),
            menu::box_height(&entries),
            height,
            self.sidebar_width() as f32,
        );
        self.menu = Some(OpenMenu {
            entries,
            origin,
            sub: None,
        });
        window.focus(&self.menu_focus);
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            if self.menu_reach != 0 {
                self.menu_reach = 0;
                self.apply_layout(cx);
            }
            cx.notify();
        }
    }

    /// "Move to space â€º": every space but the one it is in.
    fn move_entries(&self, from: Option<Id>, action: impl Fn(Id) -> Action) -> Option<Entry> {
        let others: Vec<Entry> = self
            .layout
            .spaces
            .iter()
            .filter(|space| Some(space.id) != from)
            .map(|space| {
                Entry::item(
                    Some(crate::space_icon::menu_icon(&space.icon)),
                    space.name.clone(),
                    action(space.id),
                )
            })
            .collect();
        (!others.is_empty()).then(|| Entry::submenu(Some(icons::SPACES), "Move to space", others))
    }

    /// "Move to folder â€º": the folders of `space`, nested ones indented,
    /// leaving out `skip` and what is inside it.
    fn folder_entries(
        &self,
        space: Id,
        skip: Option<Id>,
        action: impl Fn(Id) -> Action,
    ) -> Option<Entry> {
        let space = self.layout.space(space)?;
        let mut hidden_below: Option<usize> = None;
        let folders: Vec<Entry> = sidebar::folders(&space.pinned)
            .into_iter()
            .filter(|(depth, id, _)| {
                if hidden_below.is_some_and(|below| *depth > below) {
                    return false;
                }
                hidden_below = None;
                if Some(*id) == skip {
                    hidden_below = Some(*depth);
                    return false;
                }
                true
            })
            .map(|(depth, id, title)| {
                Entry::item(
                    Some(icons::FOLDER),
                    format!("{}{title}", "    ".repeat(depth)),
                    action(id),
                )
            })
            .collect();
        (!folders.is_empty())
            .then(|| Entry::submenu(Some(icons::FOLDER), "Move to folder", folders))
    }
    fn tab_menu(&self, tab: Tab) -> Vec<Entry> {
        let row = self.row_for(tab);
        let url = row.map(|row| row.url.clone()).unwrap_or_default();
        let muted = row.is_some_and(|row| row.muted);
        let space = self.layout.active();
        let mut entries = vec![
            Entry::item(Some(icons::LINK), "Copy link", Action::CopyLink(url)),
            Entry::item(
                Some(icons::PIN),
                format!("Pin in {}", space.name),
                Action::PinTab(tab),
            ),
            Entry::item(
                Some(icons::STAR),
                "Add to favorites",
                Action::FavoriteTab(tab),
            ),
            Entry::Separator,
        ];
        // Today tabs can wait in the Library's Later.
        if matches!(self.places.get(&tab), Some(Place::Today(_))) {
            entries.push(Entry::submenu(
                Some(icons::CLOCK),
                "Later",
                self.snooze_entries(tab),
            ));
        }
        entries.extend(self.move_entries(Some(space.id), |to| Action::MoveTabToSpace(tab, to)));
        entries.extend(self.folder_entries(space.id, None, |folder| {
            Action::MoveTabToFolder(tab, folder)
        }));
        entries.push(Entry::Separator);
        entries.push(Entry::item(
            Some(if muted { icons::SOUND } else { icons::MUTE }),
            if muted { "Unmute tab" } else { "Mute tab" },
            Action::MuteTab(tab, !muted),
        ));
        entries.push(
            Entry::item(Some(icons::CLOSE), "Close tab", Action::CloseTab(tab))
                .with_shortcut(crate::shortcut_label("Ctrl+W")),
        );
        entries.extend(self.ask_menu_entry(tab));
        entries
    }
    /// The menu of the sidebar's empty room.
    pub(super) fn sidebar_menu(&self) -> Vec<Entry> {
        let right = self.layout.sidebar_right;
        vec![
            Entry::item(Some(icons::PLUS), "New tab", Action::NewTab)
                .with_shortcut(crate::shortcut_label("Ctrl+T")),
            Entry::item(Some(icons::FOLDER), "New folder", Action::NewFolder(None)),
            Entry::Separator,
            Entry::item(Some(icons::SPACES), "New space", Action::NewSpace),
            Entry::item(
                Some(icons::SPACES),
                "Edit space",
                Action::EditSpace(self.layout.active_space),
            ),
            Entry::Separator,
            Entry::item(
                Some(icons::SIDEBAR),
                if right {
                    "Put the sidebar on the left"
                } else {
                    "Put the sidebar on the right"
                },
                Action::SidebarRight(!right),
            ),
            Entry::item(Some(icons::SIDEBAR), "Hide sidebar", Action::HideSidebar)
                .with_shortcut(crate::shortcut_label("Ctrl+S")),
            Entry::item(Some(icons::SITE), "Settings", Action::Settings)
                .with_shortcut(crate::shortcut_label("Ctrl+,")),
        ]
    }

    fn node_menu(&self, node: &Node) -> Vec<Entry> {
        let id = node.id();
        let from = self.layout.space_of_node(id);
        let mut entries = match node {
            Node::Item(saved) => vec![
                Entry::item(
                    Some(icons::LINK),
                    "Copy link",
                    Action::CopyLink(saved.url.clone()),
                ),
                Entry::item(Some(icons::PIN), "Unpin", Action::Unpin(id)),
                Entry::item(
                    Some(icons::STAR),
                    "Add to favorites",
                    Action::FavoriteItem(id),
                ),
                Entry::item(
                    Some(icons::FOLDER),
                    "New folder",
                    Action::NewFolder(Some(id)),
                ),
            ],
            Node::Folder { .. } => vec![
                Entry::item(None, "Rename", Action::RenameFolder(id)),
                Entry::item(None, "What goes here", Action::CleanupFolderRule(id)),
                Entry::item(None, "Change color", Action::RecolorFolder(id)),
                Entry::item(
                    Some(icons::FOLDER),
                    "New folder",
                    Action::NewFolder(Some(id)),
                ),
                Entry::item(
                    Some(icons::CLOSE),
                    "Delete folder",
                    Action::DeleteFolder(id),
                ),
            ],
        };
        entries.push(Entry::Separator);
        entries.extend(self.move_entries(from, |to| Action::MoveNodeToSpace(id, to)));
        if let Some(space) = from {
            entries.extend(self.folder_entries(space, Some(id), |folder| {
                Action::MoveNodeToFolder(id, folder)
            }));
        }
        if matches!(entries.last(), Some(Entry::Separator)) {
            entries.pop();
        }
        if let Some(tab) = self.tab_for(Place::Pinned(id)) {
            entries.push(Entry::Separator);
            entries.push(Entry::item(
                Some(icons::CLOSE),
                "Unload",
                Action::UnloadTab(tab),
            ));
            entries.extend(self.ask_menu_entry(tab));
        }
        entries
    }

    fn space_menu(&self, id: Id) -> Vec<Entry> {
        let mut entries = vec![
            Entry::item(Some(icons::SPACES), "Edit space", Action::EditSpace(id)),
            Entry::item(Some(icons::FOLDER), "New folder", Action::NewFolder(None)),
            Entry::item(Some(icons::PLUS), "New space", Action::NewSpace),
        ];
        if self.layout.spaces.len() > 1 {
            entries.push(Entry::Separator);
            entries.push(Entry::item(
                Some(icons::CLOSE),
                "Delete space",
                Action::DeleteSpace(id),
            ));
        }
        entries
    }
    pub fn run_menu_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        log(&format!("ui: menu {action:?}"));
        match action {
            Action::Settings => {
                self.open_settings(crate::settings::Section::General, String::new(), cx)
            }
            Action::AskAboutTab(tab) => self.open_ask_for_tab(tab, cx),
            Action::CopyLink(url) => cx.write_to_clipboard(ClipboardItem::new_string(url)),
            Action::PinExtension(id, pinned) => self.set_extension_pinned(&id, pinned, cx),
            Action::ManageExtension(id) => {
                self.open_tab(&format!("chrome://extensions/?id={id}"), cx)
            }
            Action::CloseTab(tab) => self.close_tab_in_place(tab),
            Action::UnloadTab(tab) => self.request_tab_close(tab, TabClose::Unload),
            Action::MoveTabToFolder(tab, folder) => {
                self.drop_on(Target::Into(folder), Dragged::Tab(tab), cx);
            }
            Action::MoveNodeToFolder(id, folder) => {
                self.drop_on(Target::Into(folder), Dragged::Node(id), cx);
            }
            Action::MuteTab(tab, mute) => {
                let action = if mute {
                    jaal_engine::MediaAction::Mute
                } else {
                    jaal_engine::MediaAction::Unmute
                };
                if let Err(error) = self.engine.tab_media(tab, action) {
                    log(&format!("ui: could not {action:?} the tab: {error}"));
                }
            }
            Action::NewTab => self.run_shortcut(super::Shortcut::NewTab, window, cx),
            Action::HideSidebar => self.run_shortcut(super::Shortcut::ToggleSidebar, window, cx),
            Action::SidebarRight(right) => self.set_sidebar_right(right, cx),
            Action::Snooze(tab, wake, label) => self.snooze_tab(tab, wake, label, cx),
            Action::PinTab(tab) => {
                self.drop_on(Target::PINNED_END, Dragged::Tab(tab), cx);
            }
            Action::FavoriteTab(tab) => {
                self.drop_on(Target::FavoritesEnd, Dragged::Tab(tab), cx);
            }
            Action::FavoriteItem(id) => {
                self.drop_on(Target::FavoritesEnd, Dragged::Node(id), cx);
            }
            Action::Unpin(id) => {
                self.drop_on(Target::TodayEnd, Dragged::Node(id), cx);
            }
            Action::RemoveFavorite(id) => {
                if let Some(tab) = self.tab_for(Place::Favorite(id)) {
                    self.places
                        .insert(tab, Place::Today(self.layout.active_space));
                }
                self.layout.take_favorite(id);
            }
            Action::MoveTabToSpace(tab, space) => {
                self.drop_on(Target::Space(space), Dragged::Tab(tab), cx);
            }
            Action::MoveNodeToSpace(id, space) => {
                self.drop_on(Target::Space(space), Dragged::Node(id), cx);
            }
            Action::NewFolder(before) => {
                let space = before
                    .and_then(|id| self.layout.space_of_node(id))
                    .unwrap_or(self.layout.active_space);
                let (id, folder) = self.new_folder();
                self.layout
                    .put_node(space, folder, before.map(Spot::Before).unwrap_or(Spot::End));
                self.start_rename(id, cx);
            }
            Action::RenameFolder(id) => self.start_rename(id, cx),
            Action::CleanupFolderRule(id) => {
                if let Some(space) = self.layout.space_of_node(id) {
                    self.open_cleanup_rule(Some((space, Some(id))), window, cx);
                }
            }
            Action::RecolorFolder(id) => {
                if let Some(Node::Folder { color, .. }) = self.layout.node_mut(id) {
                    *color = color.next();
                    self.last_folder_color = *color;
                }
            }
            Action::DeleteFolder(id) => self.layout.dissolve_folder(id),
            Action::NewSpace => self.new_space(window, cx),
            Action::EditSpace(id) => self.open_space_editor(id, Mode::Edit, window, cx),
            Action::DeleteSpace(id) => self.delete_space(id, cx),
            Action::FolderFromSelection
            | Action::MoveSelectionToSpace(_)
            | Action::PinSelection
            | Action::UnpinSelection
            | Action::FavoriteSelection
            | Action::CloseSelection => self.run_selection_action(&action, cx),
        }
        self.save_layout();
        self.schedule_tab_strip_sync(cx);
        cx.notify();
    }

    /// Closes a tab. When the engine then picks a tab from another space,
    /// the sidebar stays in this one.
    pub(super) fn close_tab_in_place(&mut self, tab: Tab) {
        self.request_tab_close(tab, TabClose::Close);
    }

    fn request_tab_close(&mut self, tab: Tab, request: TabClose) {
        let pinned = matches!(self.places.get(&tab), Some(Place::Pinned(_)));
        if pinned
            && self.strip.len() == 1
            && let Err(error) = self
                .engine
                .open_tab(self.engine_window, "about:blank", false)
        {
            log(&format!("ui: could not keep the window open: {error}"));
            return;
        }
        let result = if pinned {
            self.engine.close_tab_without_history(tab)
        } else {
            self.engine.close_tab(tab)
        };
        match result {
            Ok(()) => {
                self.hold_space |= Some(tab) == self.active;
                self.pending_tab_closes.insert(tab, request);
            }
            Err(error) => log(&format!("ui: could not close tab: {error}")),
        }
    }

    pub(super) fn close_pin(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_for(Place::Pinned(id)) {
            self.close_tab_in_place(tab);
        } else {
            self.close_unloaded_pin(id, cx);
        }
    }

    pub(super) fn start_rename(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(Node::Folder { title, .. }) = self.layout.node_mut(id) else {
            return;
        };
        let title = title.clone();
        let theme = self.theme.clone();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                "Folder name",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(title, cx);
            input.select_all_text(cx);
            input
        });
        let subscription = cx.subscribe(&input, move |this: &mut Self, _, event, cx| match event {
            TextInputEvent::Submit(text) => {
                let text = text.trim().to_string();
                if !text.is_empty()
                    && let Some(Node::Folder { title, .. }) = this.layout.node_mut(id)
                {
                    *title = text;
                }
                this.renaming = None;
                this.save_layout();
                cx.notify();
            }
            TextInputEvent::Cancel => {
                this.renaming = None;
                cx.notify();
            }
            TextInputEvent::Changed(_) => {}
        });
        self.renaming = Some((id, input, subscription));
        self.focus_rename = true;
    }

    // Drag and drop -------------------------------------------------------

    /// What a drop does. The menus use it too: "Pin" is a drop on the pinned
    /// list, "Move to" a drop on a space. Returns the row it became, when it
    /// is still in the sidebar. Its tab stays the same tab: a page only
    /// loads when a sleeping pinned item or favorite goes to Today.
    #[expect(clippy::too_many_lines, reason = "predates the slop gates")]
    pub(super) fn drop_on(
        &mut self,
        target: Target,
        dragged: Dragged,
        cx: &mut Context<Self>,
    ) -> Option<Dragged> {
        log(&format!("ui: drop {dragged:?} on {target:?}"));
        let active = self.layout.active_space;
        let row = match target {
            Target::TodayTab(_) | Target::TodayEnd => {
                let tab = match dragged {
                    Dragged::Tab(tab) => Some(tab),
                    Dragged::Node(id) => match self.layout.take_node(id) {
                        Some(Node::Item(saved)) => {
                            self.wake(Place::Pinned(saved.id), &saved.url, cx)
                        }
                        Some(folder) => {
                            // A folder has no place in Today.
                            self.layout.put_node(active, folder, Spot::End);
                            None
                        }
                        None => None,
                    },
                    Dragged::Favorite(id) => self
                        .layout
                        .take_favorite(id)
                        .and_then(|saved| self.wake(Place::Favorite(saved.id), &saved.url, cx)),
                };
                let tab = tab?;
                self.places.insert(tab, Place::Today(active));
                self.move_before(
                    tab,
                    match target {
                        Target::TodayTab(before) if before != tab => Some(before),
                        _ => None,
                    },
                );
                Some(Dragged::Tab(tab))
            }
            Target::Pinned { .. } | Target::Into(_) => {
                let folder = match target {
                    Target::Into(folder) => Some(folder),
                    Target::Pinned { parent, .. } => parent,
                    _ => None,
                };
                let space = folder
                    .and_then(|folder| self.layout.space_of_node(folder))
                    .unwrap_or(active);
                let spot = target.spot();
                match dragged {
                    Dragged::Tab(tab) => {
                        if matches!(self.places.get(&tab), Some(Place::Today(_)))
                            && let Spot::Into(folder) = spot
                        {
                            self.record_cleanup_move(tab, space, Some(folder));
                        }
                        let saved = self.saved_from_tab(tab);
                        let id = saved.id;
                        self.places.insert(tab, Place::Pinned(id));
                        self.layout.put_node(space, Node::Item(saved), spot);
                        Some(Dragged::Node(id))
                    }
                    Dragged::Node(id) => {
                        if folder == Some(id) || spot == Spot::Before(id) {
                            return Some(Dragged::Node(id));
                        }
                        let node = self.layout.take_node(id)?;
                        self.layout.put_node(space, node, spot);
                        Some(Dragged::Node(id))
                    }
                    Dragged::Favorite(id) => {
                        let saved = self.layout.take_favorite(id)?;
                        if let Some(tab) = self.tab_for(Place::Favorite(id)) {
                            self.places.insert(tab, Place::Pinned(id));
                        }
                        self.layout.put_node(space, Node::Item(saved), spot);
                        Some(Dragged::Node(id))
                    }
                }
            }
            Target::Favorite(_) | Target::FavoritesEnd => {
                let before = match target {
                    Target::Favorite(id) => Some(id),
                    _ => None,
                };
                match dragged {
                    Dragged::Tab(tab) => {
                        let saved = self.saved_from_tab(tab);
                        let id = saved.id;
                        self.places.insert(tab, Place::Favorite(id));
                        self.layout.put_favorite(saved, before);
                        Some(Dragged::Favorite(id))
                    }
                    Dragged::Node(id) => {
                        let Some(Node::Item(saved)) = self.layout.node(id).cloned() else {
                            return None;
                        };
                        self.layout.take_node(id);
                        if let Some(tab) = self.tab_for(Place::Pinned(id)) {
                            self.places.insert(tab, Place::Favorite(id));
                        }
                        self.layout.put_favorite(saved, before);
                        Some(Dragged::Favorite(id))
                    }
                    Dragged::Favorite(id) => {
                        if before != Some(id)
                            && let Some(saved) = self.layout.take_favorite(id)
                        {
                            self.layout.put_favorite(saved, before);
                        }
                        Some(Dragged::Favorite(id))
                    }
                }
            }
            Target::Space(space) => {
                match dragged {
                    Dragged::Tab(tab) => {
                        if matches!(self.places.get(&tab), Some(Place::Today(source)) if *source != space)
                        {
                            self.record_cleanup_move(tab, space, None);
                        }
                        if self.places.get(&tab) == Some(&Place::Today(active))
                            && Some(tab) == self.active
                            && space != active
                        {
                            self.hold_space = true;
                            if let Some(other) = self
                                .today_tabs(active)
                                .into_iter()
                                .find(|other| *other != tab)
                            {
                                let _ = self.engine.activate_tab(other);
                            }
                        }
                        self.places.insert(tab, Place::Today(space));
                    }
                    Dragged::Node(id) => {
                        if let Some(node) = self.layout.take_node(id) {
                            self.layout.put_node(space, node, Spot::End);
                        }
                    }
                    Dragged::Favorite(_) => {}
                }
                (space == active).then_some(dragged)
            }
        };
        self.schedule_tab_strip_sync(cx);
        row
    }

    /// A new, open folder that isn't anywhere yet, in the color after the
    /// last one made, so folders side by side tell apart.
    pub(super) fn new_folder(&mut self) -> (Id, Node) {
        let id = self.layout.new_id();
        let color = self.last_folder_color.next();
        self.last_folder_color = color;
        (
            id,
            Node::Folder {
                id,
                title: "New folder".into(),
                open: true,
                children: Vec::new(),
                color,
            },
        )
    }

    /// A favorite or pinned item for an open tab, from what it shows now.
    pub(super) fn saved_from_tab(&mut self, tab: Tab) -> Saved {
        let (url, title) = self
            .row_for(tab)
            .map(|row| (row.url.clone(), row.title.to_string()))
            .unwrap_or_default();
        Saved {
            id: self.layout.new_id(),
            url,
            title,
        }
    }

    /// The open tab of an item that leaves the favorites or pinned list, or
    /// a new one for its page when it was asleep.
    fn wake(&mut self, place: Place, url: &str, cx: &mut Context<Self>) -> Option<Tab> {
        if let Some(tab) = self.tab_for(place) {
            return Some(tab);
        }
        let _ = cx;
        self.engine.open_tab(self.engine_window, url, true).ok()
    }

    /// Moves a tab in the engine's order to just before `before`, or to the
    /// end. The sidebar's copy of the order changes at once, so the drop
    /// shows in the next frame instead of when the engine's event comes.
    fn move_before(&mut self, tab: Tab, before: Option<Tab>) {
        let Some(from) = self.strip.iter().position(|other| *other == tab) else {
            return;
        };
        let to =
            match before.and_then(|before| self.strip.iter().position(|other| *other == before)) {
                // The engine's index is where the tab ends up, counted without
                // it.
                Some(target) if from < target => target - 1,
                Some(target) => target,
                None => self.strip.len() - 1,
            };
        if to != from && self.engine.move_tab(tab, to).is_ok() {
            self.strip.remove(from);
            self.strip.insert(to, tab);
            self.expected_moves.push_back((tab, to));
            self.save_layout();
        }
    }

    /// Opens an item's page, or shows it when it is open.
    pub(crate) fn open_place(&mut self, place: Place, url: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_for(place) {
            self.activate_tab(tab, cx);
            return;
        }
        match self.engine.open_tab(self.engine_window, url, true) {
            // The tab's place is known before its insert event arrives.
            Ok(tab) => {
                self.places.insert(tab, place);
            }
            Err(error) => log(&format!("ui: could not open {url}: {error}")),
        }
        cx.notify();
    }
}
