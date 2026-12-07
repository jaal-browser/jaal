//! The sidebar's lists (docs/design/jaal.html): favorites, the active
//! space's pinned tabs and folders, Today, and the space switcher. Every
//! entry can be dragged to another list or another space, and right-clicked
//! for its menu.
//!
//! The lists live in `Layout` (sidebar.rs). The tabs live in the engine; this
//! file keeps track of each open tab's place and of the window's tab order,
//! and saves both whenever they change.

use super::{Shell, TabClose, TabRow};
use crate::command_bar::BarMode;
use crate::icons;
use crate::log;
use crate::menu::{self, Action, Entry, OpenMenu};
use crate::motion;
use crate::sidebar::{self, Id, Node, Place, Saved, Spot};
use crate::space_editor::{self, Mode, SpaceEditor};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::Theme;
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

/// What is being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dragged {
    /// A tab from Today.
    Tab(Tab),
    /// A pinned item or folder.
    Node(Id),
    Favorite(Id),
}

/// Where it is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Before this Today tab.
    TodayTab(Tab),
    TodayEnd,
    /// Before this pinned item, or into this folder.
    Node(Id),
    PinnedEnd,
    /// Before this favorite.
    Favorite(Id),
    FavoritesEnd,
    /// To the end of this space.
    Space(Id),
}

/// What follows the pointer while a row is dragged.
pub struct DragPreview {
    title: SharedString,
    theme: Theme,
}

impl Render for DragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .w(px(180.))
            .h(px(30.))
            .px(px(9.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(theme.raised)
            .shadow(theme.raised_shadow.clone())
            .font_family(crate::theme::FONT)
            .text_size(px(13.))
            .text_color(theme.ink)
            .child(div().truncate().child(self.title.clone()))
    }
}

/// A row in the sidebar's lists: the design's 34 DIPs, as asked on
/// 2026-12-03 ("the tabs' text and height a little larger").
pub(super) const ROW: f32 = 34.;
/// Their titles.
pub(super) const ROW_TEXT: f32 = 13.5;

/// Favorites are big tiles, three to a row.
const FAVORITE_COLUMNS: usize = 3;
const FAVORITE_GAP: f32 = 7.;
const FAVORITE_HEIGHT: f32 = 44.;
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

    /// The space a tab's place is in. Favorites are in every space.
    pub(super) fn space_of(&self, place: Place) -> Option<Id> {
        match place {
            Place::Today(space) | Place::Thread { space, .. } => Some(space),
            Place::Pinned(id) => self.layout.space_of_node(id),
            Place::Favorite(_) => None,
        }
    }

    /// A new tab: where the last session had it, where the sidebar asked for
    /// it, or in the active space's Today.
    pub(super) fn on_tab_inserted(
        &mut self,
        tab: Tab,
        index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let index = index.unwrap_or(self.strip.len()).min(self.strip.len());
        self.strip.insert(index, tab);
        let launching = self.launch_tabs > 0;
        self.launch_tabs = self.launch_tabs.saturating_sub(1);
        let restored = self
            .restoring
            .as_ref()
            .and_then(|places| places.get(index).copied())
            .filter(|place| self.place_is_free(*place));
        let place = restored.unwrap_or(Place::Today(self.layout.active_space));
        if let std::collections::hash_map::Entry::Vacant(entry) = self.places.entry(tab) {
            entry.insert(place);
            if self.restoring.is_none()
                && !launching
                && !self.startup_pages
                && self.settings.new_tabs_at_top
            {
                self.new_today.push(tab);
            }
        }
        self.save_layout();
        self.schedule_tab_strip_sync(cx);
    }

    /// Whether a restored tab may take this place: its item or space still
    /// exists, and no other tab has it.
    fn place_is_free(&self, place: Place) -> bool {
        match place {
            Place::Today(space) => self.layout.space(space).is_some(),
            Place::Thread { space, owner } => {
                self.layout.space(space).is_some()
                    && self.ai.threads.iter().any(|thread| {
                        thread.space == space && !thread.closed && thread.owner_key() == Some(owner)
                    })
            }
            Place::Pinned(id) | Place::Favorite(id) => {
                self.layout.saved(id).is_some() && self.tab_for(place).is_none()
            }
        }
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
        for thread in self
            .ai
            .threads
            .iter()
            .filter(|thread| !thread.closed && thread.space == self.layout.active_space)
        {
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

    /// A space's Today tabs, with new tabs first while Chromium moves them.
    pub(super) fn today_tabs(&self, space: Id) -> Vec<Tab> {
        self.new_today
            .iter()
            .rev()
            .chain(
                self.strip
                    .iter()
                    .filter(|tab| !self.new_today.contains(tab)),
            )
            .copied()
            .filter(|tab| self.places.get(tab) == Some(&Place::Today(space)))
            .collect()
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
        let system_dark = self.dark;
        let right = self.layout.sidebar_right;
        self.space_editor =
            Some(cx.new(|cx| SpaceEditor::new(shell, space, mode, system_dark, right, window, cx)));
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
        }
        entries
    }

    fn favorite_menu(&self, saved: &Saved) -> Vec<Entry> {
        let mut entries = vec![
            Entry::item(
                Some(icons::LINK),
                "Copy link",
                Action::CopyLink(saved.url.clone()),
            ),
            Entry::item(
                Some(icons::STAR),
                "Remove from favorites",
                Action::RemoveFavorite(saved.id),
            ),
        ];
        if let Some(tab) = self.tab_for(Place::Favorite(saved.id)) {
            entries.push(Entry::Separator);
            entries.push(Entry::item(
                Some(icons::CLOSE),
                "Close tab",
                Action::CloseTab(tab),
            ));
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
            Action::CopyLink(url) => cx.write_to_clipboard(ClipboardItem::new_string(url)),
            Action::PinExtension(id, pinned) => self.set_extension_pinned(&id, pinned, cx),
            Action::ManageExtension(id) => {
                self.open_tab(&format!("chrome://extensions/?id={id}"), cx)
            }
            Action::CloseTab(tab) => self.close_tab_in_place(tab),
            Action::UnloadTab(tab) => self.request_tab_close(tab, TabClose::Unload),
            Action::MoveTabToFolder(tab, folder) => {
                self.drop_on(Target::Node(folder), Dragged::Tab(tab), cx)
            }
            Action::MoveNodeToFolder(id, folder) => {
                self.drop_on(Target::Node(folder), Dragged::Node(id), cx)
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
            Action::PinTab(tab) => self.drop_on(Target::PinnedEnd, Dragged::Tab(tab), cx),
            Action::FavoriteTab(tab) => self.drop_on(Target::FavoritesEnd, Dragged::Tab(tab), cx),
            Action::FavoriteItem(id) => self.drop_on(Target::FavoritesEnd, Dragged::Node(id), cx),
            Action::Unpin(id) => self.drop_on(Target::TodayEnd, Dragged::Node(id), cx),
            Action::RemoveFavorite(id) => {
                if let Some(tab) = self.tab_for(Place::Favorite(id)) {
                    self.places
                        .insert(tab, Place::Today(self.layout.active_space));
                }
                self.layout.take_favorite(id);
            }
            Action::MoveTabToSpace(tab, space) => {
                self.drop_on(Target::Space(space), Dragged::Tab(tab), cx)
            }
            Action::MoveNodeToSpace(id, space) => {
                self.drop_on(Target::Space(space), Dragged::Node(id), cx)
            }
            Action::NewFolder(before) => {
                let id = self.layout.new_id();
                let space = before
                    .and_then(|id| self.layout.space_of_node(id))
                    .unwrap_or(self.layout.active_space);
                // Each new folder takes the color after the last one made,
                // so folders side by side tell apart.
                let color = self.last_folder_color.next();
                self.last_folder_color = color;
                let folder = Node::Folder {
                    id,
                    title: "New folder".into(),
                    open: true,
                    children: Vec::new(),
                    color,
                };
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

    fn close_pin(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_for(Place::Pinned(id)) {
            self.close_tab_in_place(tab);
        } else {
            self.close_unloaded_pin(id, cx);
        }
    }

    fn start_rename(&mut self, id: Id, cx: &mut Context<Self>) {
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
    /// list, "Move to" a drop on a space.
    pub(super) fn drop_on(&mut self, target: Target, dragged: Dragged, cx: &mut Context<Self>) {
        log(&format!("ui: drop {dragged:?} on {target:?}"));
        let active = self.layout.active_space;
        match target {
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
                if let Some(tab) = tab {
                    self.places.insert(tab, Place::Today(active));
                    self.move_before(
                        tab,
                        if let Target::TodayTab(before) = target {
                            Some(before)
                        } else {
                            None
                        },
                    );
                }
            }
            Target::Node(_) | Target::PinnedEnd => {
                let spot = match target {
                    Target::Node(id) => match self.layout.node_mut(id) {
                        Some(Node::Folder { .. }) => Spot::Into(id),
                        _ => Spot::Before(id),
                    },
                    _ => Spot::End,
                };
                let space = match target {
                    Target::Node(id) => self.layout.space_of_node(id).unwrap_or(active),
                    _ => active,
                };
                match dragged {
                    Dragged::Tab(tab) => {
                        if matches!(self.places.get(&tab), Some(Place::Today(_)))
                            && let Spot::Into(folder) = spot
                        {
                            self.record_cleanup_move(tab, space, Some(folder));
                        }
                        let saved = self.saved_from_tab(tab);
                        self.places.insert(tab, Place::Pinned(saved.id));
                        self.layout.put_node(space, Node::Item(saved), spot);
                    }
                    Dragged::Node(id) => {
                        if Target::Node(id) != target
                            && let Some(node) = self.layout.take_node(id)
                        {
                            self.layout.put_node(space, node, spot);
                        }
                    }
                    Dragged::Favorite(id) => {
                        if let Some(saved) = self.layout.take_favorite(id) {
                            if let Some(tab) = self.tab_for(Place::Favorite(id)) {
                                self.places.insert(tab, Place::Pinned(id));
                            }
                            self.layout.put_node(space, Node::Item(saved), spot);
                        }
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
                        self.places.insert(tab, Place::Favorite(saved.id));
                        self.layout.put_favorite(saved, before);
                    }
                    Dragged::Node(id) => {
                        if let Some(Node::Item(saved)) = self.layout.node_mut(id).cloned() {
                            self.layout.take_node(id);
                            if let Some(tab) = self.tab_for(Place::Pinned(id)) {
                                self.places.insert(tab, Place::Favorite(id));
                            }
                            self.layout.put_favorite(saved, before);
                        }
                    }
                    Dragged::Favorite(id) => {
                        if before != Some(id)
                            && let Some(saved) = self.layout.take_favorite(id)
                        {
                            self.layout.put_favorite(saved, before);
                        }
                    }
                }
            }
            Target::Space(space) => match dragged {
                Dragged::Tab(tab) => {
                    if matches!(self.places.get(&tab), Some(Place::Today(source)) if *source != space)
                    {
                        self.record_cleanup_move(tab, space, None);
                    }
                    if self.places.get(&tab) == Some(&Place::Today(active))
                        && Some(tab) == self.active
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
            },
        }
        self.save_layout();
        self.schedule_tab_strip_sync(cx);
        cx.notify();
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
    /// end.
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
        if to != from {
            let _ = self.engine.move_tab(tab, to);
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

    // Rendering -----------------------------------------------------------

    /// Drag, drop and right-click for one sidebar entry.
    fn interactive(
        &self,
        element: gpui::Stateful<gpui::Div>,
        dragged: Dragged,
        target: Target,
        title: SharedString,
        menu: Vec<Entry>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = self.theme.clone();
        let accent_fill = self.theme.accent_fill;
        element
            .on_drag(dragged, move |_, _, _, cx| {
                let title = title.clone();
                let theme = theme.clone();
                cx.new(|_| DragPreview { title, theme })
            })
            .drag_over::<Dragged>(move |style, _, _, _| style.bg(accent_fill))
            .on_drop(
                cx.listener(move |this, dragged: &Dragged, _, cx| {
                    this.drop_on(target, *dragged, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.open_menu(menu.clone(), event, window, cx)
                }),
            )
    }

    /// A drop zone that shows only while something is dragged.
    fn drop_zone(
        &self,
        id: &'static str,
        text: &'static str,
        target: Target,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        let accent_fill = theme.accent_fill;
        div()
            .id(id)
            .h(px(30.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .border_1()
            .border_dashed()
            .border_color(theme.line)
            .text_size(px(12.))
            .text_color(theme.ink_3)
            .drag_over::<Dragged>(move |style, _, _, _| style.bg(accent_fill))
            .on_drop(
                cx.listener(move |this, dragged: &Dragged, _, cx| {
                    this.drop_on(target, *dragged, cx)
                }),
            )
            .child(text)
    }

    fn render_favorites(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        if self.layout.favorites.is_empty() {
            // While a drag is on, render_favorite_drop shows where to drop.
            return div().into_any_element();
        }
        let inner = self.sidebar_width() as f32 - 20.;
        let width =
            (inner - FAVORITE_GAP * (FAVORITE_COLUMNS as f32 - 1.)) / FAVORITE_COLUMNS as f32;
        let tiles: Vec<AnyElement> = self
            .layout
            .favorites
            .iter()
            .map(|saved| {
                let id = saved.id;
                let place = Place::Favorite(id);
                let tab = self.tab_for(place);
                let active = tab.is_some() && tab == self.active;
                let live = tab.and_then(|tab| self.row_for(tab));
                let url = saved.url.clone();
                let tile = div()
                    .id(("favorite", id as usize))
                    .w(px(width))
                    .h(px(FAVORITE_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(11.))
                    .when(active, |tile| {
                        tile.bg(theme.raised).shadow(theme.raised_shadow.clone())
                    })
                    .when(!active, |tile| {
                        tile.bg(theme.tile)
                            .border_1()
                            .border_color(theme.tile_edge)
                            .hover(|style| style.bg(theme.tile_hover))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.open_place(place, &url, cx)))
                    .child(self.page_favicon("favorite", &saved.url, live));
                self.interactive(
                    tile,
                    Dragged::Favorite(id),
                    Target::Favorite(id),
                    saved.title.clone().into(),
                    self.favorite_menu(saved),
                    cx,
                )
                .with_animation(("favorite-in", id as usize), motion::pop_in(), |tile, t| {
                    let t = motion::pop(t);
                    tile.opacity(t.clamp(0., 1.))
                        .relative()
                        .top(px(motion::mix(4., 0., t)))
                })
                .into_any_element()
            })
            .collect();
        let accent_fill = theme.accent_fill;
        div()
            .id("favorites")
            .mt(px(10.))
            .mb(px(2.))
            .flex()
            .flex_wrap()
            .gap(px(FAVORITE_GAP))
            .drag_over::<Dragged>(move |style, _, _, _| style.bg(accent_fill).rounded(px(10.)))
            .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
                this.drop_on(Target::FavoritesEnd, *dragged, cx)
            }))
            .children(tiles)
            .into_any_element()
    }

    fn render_space_label(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let space = self.layout.active();
        let id = space.id;
        let accent_fill = theme.accent_fill;
        // With nothing pinned there is no list to drop into: while a tab is
        // dragged, the name says it takes one.
        let drop_hint = space.pinned.is_empty() && cx.has_active_drag();
        div()
            .id("space-label")
            .mt(px(14.))
            .h(px(24.))
            .flex_none()
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(6.))
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.ink_2)
            .drag_over::<Dragged>(move |style, _, _, _| style.bg(accent_fill))
            .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
                this.drop_on(Target::PinnedEnd, *dragged, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let entries = this.space_menu(id);
                    this.open_menu(entries, event, window, cx)
                }),
            )
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    if event.click_count() >= 2 {
                        this.open_space_editor(id, Mode::Edit, window, cx);
                    }
                }),
            )
            .child(crate::space_icon::render(
                &space.icon,
                space.look.accent_hue(),
                15.,
                theme.accent,
            ))
            .child(space.name.clone())
            .when(drop_hint, |label| {
                label.child(
                    div()
                        .ml_auto()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(theme.ink_3)
                        .child("Drop to pin"),
                )
            })
    }

    fn render_pinned(&self, cx: &mut Context<Self>) -> AnyElement {
        let space = self.layout.active();
        if space.pinned.is_empty() {
            // Nothing pinned takes no room, as in Arc and Zen. The space's
            // name above is where a tab drops to be pinned.
            return div().into_any_element();
        }
        let rows: Vec<AnyElement> = sidebar::visible(&space.pinned)
            .into_iter()
            .enumerate()
            .map(|(index, (depth, node))| self.render_node(index, depth, node, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(rows)
            .into_any_element()
    }

    fn render_node(
        &self,
        index: usize,
        depth: usize,
        node: &Node,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let id = node.id();
        let row = div()
            .id(("node", id as usize))
            .group("node")
            .h(px(ROW))
            .flex_none()
            .ml(px(16. * depth as f32))
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(10.))
            .text_size(px(ROW_TEXT));
        let title: SharedString;
        let element = match node {
            Node::Folder {
                title: name,
                children,
                open,
                color,
                ..
            } => {
                let (open, color) = (*open, *color);
                title = name.clone().into();
                let renaming = self
                    .renaming
                    .as_ref()
                    .filter(|(renamed, ..)| *renamed == id)
                    .map(|(_, input, _)| input.clone());
                row.hover(|style| style.bg(theme.fill_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Node::Folder { open, .. }) = this.layout.node_mut(id) {
                            *open = !*open;
                        }
                        this.save_layout();
                        this.schedule_tab_strip_sync(cx);
                        cx.notify();
                    }))
                    .text_color(theme.ink)
                    .font_weight(FontWeight::MEDIUM)
                    .child(crate::space_icon::folder(theme.folder(color), open, 16.))
                    .child(match renaming {
                        Some(input) => div().flex_1().child(input).into_any_element(),
                        None => div()
                            .flex_1()
                            .truncate()
                            .child(title.clone())
                            .into_any_element(),
                    })
                    // Closed, a folder says how many pages it holds.
                    .when(!open, |row| {
                        row.child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(theme.ink_3)
                                .child(sidebar::item_count(children).to_string()),
                        )
                    })
            }
            Node::Item(saved) => {
                let place = Place::Pinned(id);
                let tab = self.tab_for(place);
                let live = tab.and_then(|tab| self.row_for(tab));
                let active = tab.is_some() && tab == self.active;
                title = live
                    .map(|row| row.title.clone())
                    .unwrap_or_else(|| saved.title.clone().into());
                let url = saved.url.clone();
                row.when(active, |row| {
                    row.bg(theme.raised).shadow(theme.raised_shadow.clone())
                })
                .when(!active, |row| row.hover(|style| style.bg(theme.fill_hover)))
                .when(tab.is_none(), |row| row.text_color(theme.ink_2))
                .on_click(cx.listener(move |this, _, _, cx| this.open_place(place, &url, cx)))
                .child(
                    div()
                        .flex_none()
                        .when(tab.is_none(), |icon| icon.opacity(0.45))
                        .child(self.page_favicon("pinned", &saved.url, live)),
                )
                .child(div().flex_1().truncate().child(title.clone()))
                .child(self.close_button(
                    ("close-node", id as usize),
                    active,
                    "node",
                    move |this, cx| this.close_pin(id, cx),
                    cx,
                ))
            }
        };
        let row = self.interactive(
            element,
            Dragged::Node(id),
            Target::Node(id),
            title,
            self.node_menu(node),
            cx,
        );
        self.arrive(row, ("node-in", id as usize), index)
    }

    /// The cross that closes a row's tab. It shows on the active row and on
    /// hover; its hit area is larger than the cross.
    fn close_button(
        &self,
        id: impl Into<gpui::ElementId>,
        active: bool,
        group: &'static str,
        close: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = &self.theme;
        div()
            .id(id)
            .size(px(22.))
            .mr(px(-4.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .focusable()
            .tab_stop(true)
            // GPUI skips hidden elements when collecting tab stops.
            .when(!active, |close| {
                close
                    .opacity(0.)
                    .group_hover(group, |style| style.opacity(1.))
            })
            .focus(|style| style.opacity(1.).border_1().border_color(theme.accent))
            .hover(|style| style.bg(theme.fill))
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.focus_handle);
                close(this, cx);
            }))
            .child(
                svg()
                    .path(icons::CLOSE)
                    .size(px(16.))
                    .text_color(theme.ink_3),
            )
    }

    fn render_today_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let accent_fill = theme.accent_fill;
        div()
            .id("today")
            .h(px(28.))
            .flex_none()
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(11.))
            .text_color(theme.ink_3)
            .drag_over::<Dragged>(move |style, _, _, _| style.bg(accent_fill))
            .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
                this.drop_on(Target::TodayEnd, *dragged, cx)
            }))
            .child("Today")
            .child(div().flex_1().h(px(1.)).bg(theme.line))
            .child(self.render_cleanup_button(cx))
            .child(
                div()
                    .id("clear-today")
                    .px(px(4.))
                    .rounded(px(4.))
                    .hover(|style| style.text_color(theme.ink_2))
                    .on_click(cx.listener(|this, _, _, cx| this.clear_today(cx)))
                    .child("Clear"),
            )
    }

    pub(super) fn render_today_tab(
        &self,
        index: usize,
        row: &TabRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let tab = row.tab;
        let active = Some(tab) == self.active;
        let element = div()
            .id(("tab", super::tab_element_id(tab)))
            .group("tab")
            .h(px(ROW))
            .flex_none()
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(10.))
            .text_size(px(ROW_TEXT))
            .when(active, |row| {
                row.bg(theme.raised).shadow(theme.raised_shadow.clone())
            })
            .when(!active, |row| row.hover(|style| style.bg(theme.fill_hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.activate_tab(tab, cx)))
            .child(self.page_favicon("today", &row.url, Some(row)))
            .child(div().flex_1().truncate().child(row.title.clone()))
            // Back from Later: an accent mark until it is looked at.
            .when(self.woke.contains(&tab), |row| {
                row.child(
                    div()
                        .size(px(7.))
                        .flex_none()
                        .rounded_full()
                        .bg(theme.accent),
                )
            })
            .child(self.close_button(
                ("close", super::tab_element_id(tab)),
                active,
                "tab",
                move |this, _| this.close_tab_in_place(tab),
                cx,
            ));
        let element = self.interactive(
            element,
            Dragged::Tab(tab),
            Target::TodayTab(tab),
            row.title.clone(),
            self.tab_menu(tab),
            cx,
        );
        self.arrive(element, ("today-in", super::tab_element_id(tab)), index)
    }

    /// A row that slides in and fades up the first time it shows: a new
    /// tab, a folder's rows as it opens, a space's lists as it becomes the
    /// active one (from the side the space's button is on).
    fn arrive(
        &self,
        row: gpui::Stateful<gpui::Div>,
        key: impl Into<gpui::ElementId>,
        index: usize,
    ) -> AnyElement {
        let from = 14. * self.space_shift;
        row.with_animation(key, motion::arrive_row(index), move |row, t| {
            let t = motion::row_progress(index, t);
            row.opacity(t.clamp(0., 1.))
                .relative()
                .left(px(motion::mix(from, 0., t)))
        })
        .into_any_element()
    }

    /// Favorites, the space's pinned list, and Today, in one scrolling list.
    pub(super) fn render_lists(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // A new rename field takes the keyboard once it is in the tree.
        if self.focus_rename
            && let Some((_, input, _)) = &self.renaming
        {
            window.focus(&input.focus_handle(cx));
            self.focus_rename = false;
        }
        let theme = self.theme.clone();
        let space = self.layout.active_space;
        let today: Vec<AnyElement> = self
            .today_tabs(space)
            .into_iter()
            .filter_map(|tab| self.row_for(tab))
            .enumerate()
            .map(|(index, row)| self.render_today_tab(index, row, cx))
            .collect();
        div()
            .id("lists")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(self.render_favorites(cx))
            .child(self.render_space_label(cx))
            .child(self.render_pinned(cx))
            .children(self.render_archived_line(cx))
            .child(self.render_today_header(cx))
            .children(self.render_cleanup_panel(cx))
            .child(
                div()
                    .id("new-tab")
                    .h(px(ROW))
                    .flex_none()
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .rounded(px(10.))
                    .text_size(px(ROW_TEXT))
                    .text_color(theme.ink_2)
                    .hover(|style| style.bg(theme.fill_hover))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.open_command_bar(BarMode::NewTab, cx)),
                    )
                    .child(
                        svg()
                            .path(icons::PLUS)
                            .size(px(16.))
                            .text_color(theme.ink_3),
                    )
                    .child(div().flex_1().child("New tab"))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.ink_3)
                            .child(crate::shortcut_label("Ctrl+T")),
                    ),
            )
            .children(self.thread_rows(cx))
            .child(div().flex().flex_col().gap(px(2.)).children(today))
            // Empty room under Today takes drops too.
            .child({
                let accent_fill = theme.accent_fill;
                div()
                    .id("today-end")
                    .flex_1()
                    .min_h(px(30.))
                    .rounded(px(8.))
                    // Nothing here: it holds the window, as Arc's sidebar does,
                    // and has the sidebar's own menu.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, _| {
                            this.grab_window(event, window)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            let entries = this.sidebar_menu();
                            this.open_menu(entries, event, window, cx)
                        }),
                    )
                    .drag_over::<Dragged>(move |style, _, _, _| style.bg(accent_fill))
                    .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
                        this.drop_on(Target::TodayEnd, *dragged, cx)
                    }))
            })
    }

    /// The space switcher and the + that makes a space.
    pub(super) fn render_foot(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let accent_fill = theme.accent_fill;
        let spaces: Vec<AnyElement> = self
            .layout
            .spaces
            .iter()
            .map(|space| {
                let id = space.id;
                let on = id == self.layout.active_space;
                div()
                    .id(("space", id as usize))
                    .relative()
                    .w(px(28.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .when(on, |button| button.bg(theme.fill))
                    .when(!on, |button| {
                        button.hover(|style| style.bg(theme.fill_hover))
                    })
                    .drag_over::<Dragged>(move |style, _, _, _| style.bg(accent_fill))
                    .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                        this.drop_on(Target::Space(id), *dragged, cx)
                    }))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_active_space(id, true, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            let entries = this.space_menu(id);
                            this.open_menu(entries, event, window, cx)
                        }),
                    )
                    .child(crate::space_icon::render(
                        &space.icon,
                        space.look.accent_hue(),
                        18.,
                        if on { theme.accent_ink } else { theme.ink_3 },
                    ))
                    // A tab came back from Later in this space.
                    .when(
                        !on && self
                            .woke
                            .iter()
                            .any(|tab| self.places.get(tab) == Some(&Place::Today(id))),
                        |button| {
                            button.child(
                                div()
                                    .absolute()
                                    .top(px(2.))
                                    .right(px(3.))
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(theme.accent),
                            )
                        },
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .h(px(42.))
            .flex_none()
            .px(px(6.))
            .flex()
            .items_center()
            .text_color(theme.ink_2)
            .child(self.render_library_button(cx))
            .child(self.window_grab("foot-gap-left", cx))
            .child(div().flex().items_center().gap(px(2.)).children(spaces))
            .child(self.window_grab("foot-gap-right", cx))
            .child(
                div()
                    .id("new-space")
                    .relative()
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .hover(|style| style.bg(theme.fill_hover))
                    .on_click(cx.listener(|this, _, window, cx| this.new_space(window, cx)))
                    .child(
                        svg()
                            .path(icons::PLUS)
                            .size(px(16.))
                            .text_color(theme.ink_2),
                    ),
            )
    }

    /// The open menu, at its place over the lists.
    /// The rows of one menu box. `top_level` rows open and close the
    /// submenu as the pointer passes over them.
    fn menu_rows(
        &self,
        entries: &[Entry],
        top_level: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme.clone();
        let open_sub = self.menu.as_ref().and_then(|menu| menu.sub);
        entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let id = if top_level { index } else { 1000 + index };
                let row = |icon: &Option<&'static str>, label: &SharedString| {
                    div()
                        .id(("menu-item", id))
                        .h(px(menu::ITEM_HEIGHT))
                        .flex_none()
                        .px(px(9.))
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .rounded(px(7.))
                        .hover(|style| style.bg(theme.accent_fill))
                        .child(match icon {
                            Some(icon) => svg()
                                .path(*icon)
                                .size(px(16.))
                                .flex_none()
                                .text_color(theme.ink_2)
                                .into_any_element(),
                            // Top-level rows keep the icons' column; a
                            // submenu of times has none.
                            None if top_level => div().size(px(16.)).flex_none().into_any_element(),
                            None => div().into_any_element(),
                        })
                        .child(div().flex_1().truncate().child(label.clone()))
                };
                match entry {
                    Entry::Separator => div()
                        .h(px(menu::SEPARATOR_HEIGHT))
                        .flex_none()
                        .flex()
                        .items_center()
                        .px(px(9.))
                        .child(div().flex_1().h(px(1.)).bg(theme.line))
                        .into_any_element(),
                    Entry::Item {
                        icon,
                        label,
                        shortcut,
                        action,
                    } => {
                        let action = action.clone();
                        row(icon, label)
                            .when(top_level, |row| {
                                row.on_hover(cx.listener(
                                    move |this, hovered: &bool, window, cx| {
                                        if *hovered {
                                            this.open_submenu(None, window, cx);
                                        }
                                    },
                                ))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_menu(cx);
                                this.run_menu_action(action.clone(), window, cx);
                            }))
                            .when_some(shortcut.clone(), |item, keys| {
                                item.child(
                                    div().text_size(px(12.)).text_color(theme.ink_3).child(keys),
                                )
                            })
                            .into_any_element()
                    }
                    Entry::Submenu { icon, label, .. } => {
                        let open = open_sub == Some(index);
                        row(icon, label)
                            .when(open, |row| row.bg(theme.accent_fill))
                            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                                if *hovered {
                                    this.open_submenu(Some(index), window, cx);
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_submenu(Some(index), window, cx);
                            }))
                            .child(
                                svg()
                                    .path(icons::CHEVRON)
                                    .size(px(14.))
                                    .flex_none()
                                    .text_color(theme.ink_3),
                            )
                            .into_any_element()
                    }
                }
            })
            .collect()
    }

    /// Opens the submenu of the open menu's row `index`, or closes it. The
    /// sidebar's window reaches over the page for it.
    fn open_submenu(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let width = self.sidebar_width();
        let right = self.layout.sidebar_right;
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        if menu.sub == index {
            return;
        }
        menu.sub = index;
        self.menu_reach = match index.and_then(|index| Some((index, menu.entries.get(index)?))) {
            Some((index, Entry::Submenu { entries, .. })) => {
                let height: f32 = window.viewport_size().height.into();
                let (x, _) = menu::submenu_origin(
                    menu.origin,
                    menu::entry_top(&menu.entries, index),
                    menu::box_height(entries),
                    height,
                    right,
                );
                // Room for the box and its shadow, beyond the sidebar.
                let room = 24.;
                if right {
                    width + (room - x).max(0.).ceil() as i32
                } else {
                    (x + menu::WIDTH + room).ceil() as i32
                }
            }
            _ => 0,
        };
        self.apply_layout(cx);
        cx.notify();
    }

    fn menu_box(&self, id: &'static str, rows: Vec<AnyElement>) -> gpui::Stateful<gpui::Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .occlude()
            .w(px(menu::WIDTH))
            .flex()
            .flex_col()
            .p(px(menu::PADDING))
            .rounded(px(menu::RADIUS))
            .when(self.shared_overlay, |menu| {
                menu.relative()
                    .child(crate::overlay::body(id, menu::RADIUS, 0.))
            })
            .bg(theme.menu)
            .border_1()
            .border_color(theme.glass_edge)
            .shadow(theme.glass_shadow.clone())
            .children(rows)
    }

    fn render_menu(
        &self,
        menu: &OpenMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Menus are placed in the sidebar's DIPs. With the sidebar on the
        // right, its window reaches left over the page for a submenu, and
        // the sidebar sits at that window's right end.
        let viewport: f32 = window.viewport_size().width.into();
        let shift = if self.layout.sidebar_right {
            (viewport - self.sidebar_width() as f32).max(0.)
        } else {
            0.
        };
        let height: f32 = window.viewport_size().height.into();
        let rows = self.menu_rows(&menu.entries, true, cx);
        let main = deferred(
            anchored()
                .position(point(px(menu.origin.0 + shift), px(menu.origin.1)))
                .child(
                    self.menu_box("menu", rows)
                        .key_context(MENU_CONTEXT)
                        .track_focus(&self.menu_focus)
                        .on_action(cx.listener(|this, _: &DismissMenu, _, cx| this.close_menu(cx)))
                        .on_mouse_down_out(cx.listener(
                            |this, event: &MouseDownEvent, window, cx| {
                                // A press in the submenu is not outside.
                                if !this.in_submenu(event.position, window) {
                                    this.close_menu(cx)
                                }
                            },
                        ))
                        .with_animation("menu-in", motion::pop_in(), |menu, t| {
                            let t = motion::pop(t);
                            menu.opacity(t.clamp(0., 1.))
                                .relative()
                                .top(px(motion::mix(-6., 0., t)))
                        }),
                ),
        )
        .with_priority(1);
        let sub = menu.sub.and_then(|index| match menu.entries.get(index) {
            Some(Entry::Submenu { entries, .. }) => {
                let (x, y) = menu::submenu_origin(
                    menu.origin,
                    menu::entry_top(&menu.entries, index),
                    menu::box_height(entries),
                    height,
                    self.layout.sidebar_right,
                );
                let rows = self.menu_rows(entries, false, cx);
                Some(
                    deferred(anchored().position(point(px(x + shift), px(y))).child(
                        self.menu_box("submenu", rows).with_animation(
                            ("submenu-in", index),
                            motion::pop_in(),
                            |menu, t| menu.opacity(motion::pop(t).clamp(0., 1.)),
                        ),
                    ))
                    .with_priority(2),
                )
            }
            _ => None,
        });
        div()
            .children(
                [
                    Some(main.into_any_element()),
                    sub.map(|sub| sub.into_any_element()),
                ]
                .into_iter()
                .flatten(),
            )
            .into_any_element()
    }

    /// Whether a point (in the sidebar window's DIPs) is on the open submenu.
    fn in_submenu(&self, position: gpui::Point<gpui::Pixels>, window: &Window) -> bool {
        let Some(menu) = &self.menu else { return false };
        let Some(index) = menu.sub else { return false };
        let Some(Entry::Submenu { entries, .. }) = menu.entries.get(index) else {
            return false;
        };
        let height: f32 = window.viewport_size().height.into();
        let viewport: f32 = window.viewport_size().width.into();
        let shift = if self.layout.sidebar_right {
            (viewport - self.sidebar_width() as f32).max(0.)
        } else {
            0.
        };
        let sub_height = menu::box_height(entries);
        let (x, y) = menu::submenu_origin(
            menu.origin,
            menu::entry_top(&menu.entries, index),
            sub_height,
            height,
            self.layout.sidebar_right,
        );
        let (px_, py) = (f32::from(position.x) - shift, f32::from(position.y));
        px_ >= x && px_ <= x + menu::WIDTH && py >= y && py <= y + sub_height
    }

    /// With no favorites yet, a drag shows where to drop one: over the
    /// address field, so nothing in the lists moves under the pointer.
    pub(super) fn render_favorite_drop(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.layout.favorites.is_empty() || !cx.has_active_drag() {
            return None;
        }
        Some(
            div()
                .absolute()
                .top(px(42.))
                .left(px(10.))
                .w(px(self.sidebar_width() as f32 - 20.))
                .h(px(32.))
                .flex()
                .flex_col()
                .justify_center()
                .bg(self.theme.chrome_top)
                .rounded(px(9.))
                .child(self.drop_zone(
                    "favorites-drop",
                    "Drop here to add a favorite",
                    Target::FavoritesEnd,
                    cx,
                ))
                .into_any_element(),
        )
    }

    /// What floats over the sidebar: the site panel, and a menu (which may
    /// be a panel tile's), or the downloads, or the space editor.
    pub(super) fn render_overlay(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut overlay = Vec::new();
        if self.site_panel_open {
            overlay.push(self.render_site_panel(window, cx));
        }
        overlay.extend(self.render_one_overlay(window, cx));
        overlay
    }

    fn render_one_overlay(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(menu) = &self.menu {
            return Some(self.render_menu(menu, window, cx));
        }
        if self.downloads_open {
            return Some(self.render_downloads(window, cx));
        }
        let editor = self.space_editor.clone()?;
        // Over the page's edge, above the space switcher, as the design has
        // it; with the sidebar on the right, the same from the right.
        let height: f32 = window.viewport_size().height.into();
        let width: f32 = window.viewport_size().width.into();
        let right = self.layout.sidebar_right;
        Some(
            deferred(
                anchored()
                    .anchor(if right {
                        gpui::Corner::BottomRight
                    } else {
                        gpui::Corner::BottomLeft
                    })
                    .position(point(
                        px(if right {
                            width - space_editor::LEFT
                        } else {
                            space_editor::LEFT
                        }),
                        px(height - space_editor::BOTTOM),
                    ))
                    .child(div().child(editor).with_animation(
                        "space-editor-in",
                        motion::pop_in(),
                        |editor, t| {
                            let t = motion::pop(t);
                            editor
                                .opacity(t.clamp(0., 1.))
                                .relative()
                                .top(px(motion::mix(10., 0., t)))
                        },
                    )),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
