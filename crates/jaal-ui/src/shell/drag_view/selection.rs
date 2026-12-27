//! Rows picked with Ctrl and Shift, and what the sidebar does with them.

use crate::drag::{self, Dragged, Target};
use crate::icons;
use crate::log;
use crate::menu::{Action, Entry};
use crate::shell::Shell;
use crate::shell::library_ops::ToastAction;
use crate::sidebar::{Node, Spot};
use gpui::{App, Context, KeyDownEvent, Modifiers, Window};

impl Shell {
    /// A click on a row with Ctrl or Shift selects; a plain click clears the
    /// selection and is the row's own click. True when it selected.
    pub(in crate::shell) fn click_row(
        &mut self,
        row: Dragged,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        if modifiers.secondary() && row.section() != drag::Section::Favorites {
            self.selection.toggle(row);
        } else if modifiers.shift && row.section() != drag::Section::Favorites {
            let order = self.row_order();
            let active = self.active_selectable();
            self.selection.extend(row, &order, active);
        } else {
            if !self.selection.is_empty() {
                cx.notify();
            }
            self.selection.click(row);
            return false;
        }
        log(&format!("ui: {} rows selected", self.selection.len()));
        cx.notify();
        true
    }

    /// Esc, and Shift+Up and Shift+Down while the sidebar has the keyboard.
    pub(in crate::shell) fn sidebar_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if key == "escape" {
            if self.dragging() {
                self.finish_drag(false, cx);
                cx.stop_propagation();
            } else if !self.selection.is_empty() && self.focus_handle.is_focused(window) {
                self.selection.clear();
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        let plain_shift =
            modifiers.shift && !modifiers.control && !modifiers.alt && !modifiers.platform;
        if (key == "up" || key == "down") && plain_shift && self.focus_handle.is_focused(window) {
            let order = self.row_order();
            let active = self.active_selectable();
            self.selection.step(key == "down", &order, active);
            log(&format!("ui: {} rows selected", self.selection.len()));
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// The selected rows, a folder's own rows left to the folder.
    fn selected_rows(&self) -> Vec<Dragged> {
        let order = self.row_order();
        let Some(first) = self.selection.ordered(&order).first().copied() else {
            return Vec::new();
        };
        drag::picked_up(first, &self.selection, &order, |id| {
            self.layout.descendants(id)
        })
    }

    /// The menu for a right-click on `row`, or on the selection it is in.
    /// Made on the click: the sidebar draws 30 times a second while an agent
    /// works, and a menu for every row each time adds up.
    pub(in crate::shell) fn row_menu(&self, row: Dragged) -> Vec<Entry> {
        if self.selection.len() > 1 && self.selection.contains(row) {
            return self.selection_menu();
        }
        let menu = match row {
            Dragged::Tab(tab) => Some(self.tab_menu(tab)),
            Dragged::Node(id) => self.layout.node(id).map(|node| self.node_menu(node)),
            Dragged::Favorite(id) => {
                let mut favorites = self.layout.favorites.iter();
                let saved = favorites.find(|saved| saved.id == id);
                saved.map(|saved| self.favorite_menu(saved))
            }
        };
        menu.unwrap_or_default()
    }

    /// The menu for a right-click on a row that is part of a selection.
    fn selection_menu(&self) -> Vec<Entry> {
        let rows = self.selected_rows();
        let count = rows.len();
        let today = rows.iter().any(|row| matches!(row, Dragged::Tab(_)));
        let mut entries = vec![Entry::item(
            Some(icons::FOLDER),
            format!("New folder with {count} tabs"),
            Action::FolderFromSelection,
        )];
        let space = self.layout.active_space;
        let others: Vec<Entry> = self
            .layout
            .spaces
            .iter()
            .filter(|other| other.id != space)
            .map(|other| {
                Entry::item(
                    Some(crate::space_icon::menu_icon(&other.icon)),
                    other.name.clone(),
                    Action::MoveSelectionToSpace(other.id),
                )
            })
            .collect();
        if !others.is_empty() {
            entries.push(Entry::submenu(Some(icons::SPACES), "Move to space", others));
        }
        entries.push(if today {
            Entry::item(Some(icons::PIN), "Pin", Action::PinSelection)
        } else {
            Entry::item(Some(icons::PIN), "Unpin", Action::UnpinSelection)
        });
        entries.push(Entry::item(
            Some(icons::STAR),
            "Add to favorites",
            Action::FavoriteSelection,
        ));
        entries.push(Entry::Separator);
        entries.push(Entry::item(
            Some(icons::LINK),
            "Copy links",
            Action::CopyLink(self.selection_links()),
        ));
        entries.push(
            Entry::item(
                Some(icons::CLOSE),
                format!("Close {count} tabs"),
                Action::CloseSelection,
            )
            .with_shortcut(crate::shortcut_label("Ctrl+W")),
        );
        entries
    }

    fn selection_links(&self) -> String {
        self.selected_rows()
            .into_iter()
            .filter_map(|row| match row {
                Dragged::Tab(tab) => self.row_for(tab).map(|row| row.url.clone()),
                Dragged::Node(id) | Dragged::Favorite(id) => {
                    self.layout.saved(id).map(|saved| saved.url.clone())
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Carries out a selection menu item: each row is dropped where the
    /// item says, in the order shown.
    pub(in crate::shell) fn run_selection_action(
        &mut self,
        action: &Action,
        cx: &mut Context<Self>,
    ) {
        let rows = self.selected_rows();
        match action {
            Action::FolderFromSelection => {
                let (id, folder) = self.new_folder();
                let space = self.layout.active_space;
                // Where the first pinned row was, or the end of the list.
                let spot = rows
                    .iter()
                    .find_map(|row| match row {
                        Dragged::Node(id) => Some(Spot::Before(*id)),
                        _ => None,
                    })
                    .unwrap_or(Spot::End);
                self.layout.put_node(space, folder, spot);
                for row in &rows {
                    self.drop_on(Target::Into(id), *row, cx);
                }
                log(&format!("ui: new folder with {} rows", rows.len()));
                self.start_rename(id, cx);
            }
            Action::MoveSelectionToSpace(space) => {
                for row in &rows {
                    self.drop_on(Target::Space(*space), *row, cx);
                }
            }
            Action::PinSelection => {
                for row in rows.iter().filter(|row| matches!(row, Dragged::Tab(_))) {
                    self.drop_on(Target::PINNED_END, *row, cx);
                }
            }
            Action::UnpinSelection => {
                for row in &rows {
                    if let Dragged::Node(id) = row
                        && matches!(self.layout.node(*id), Some(Node::Item(_)))
                    {
                        self.drop_on(Target::TodayEnd, *row, cx);
                    }
                }
            }
            Action::FavoriteSelection => {
                for row in &rows {
                    if !matches!(row, Dragged::Node(id) if matches!(self.layout.node(*id), Some(Node::Folder { .. })))
                    {
                        self.drop_on(Target::FavoritesEnd, *row, cx);
                    }
                }
            }
            Action::CloseSelection => self.close_selection(cx),
            _ => {}
        }
        self.selection.clear();
    }

    /// Closes the selected rows' tabs. Today's go to the Library, and a
    /// toast can bring them back.
    pub(in crate::shell) fn close_selection(&mut self, cx: &mut Context<Self>) {
        let rows = self.selected_rows();
        let mut today = Vec::new();
        let mut pinned = Vec::new();
        for row in rows {
            match row {
                Dragged::Tab(tab) => today.push(tab),
                Dragged::Node(id) if matches!(self.layout.node(id), Some(Node::Item(_))) => {
                    pinned.push(id)
                }
                Dragged::Node(_) | Dragged::Favorite(_) => {}
            }
        }
        let count = today.len() + pinned.len();
        log(&format!("ui: close {count} selected tabs"));
        // Pinned ones close into the Library as the row's X does. Undo
        // reopens the last closes, pins included, as Ctrl+Shift+T does.
        for id in pinned {
            self.close_pin(id, cx);
        }
        for tab in today {
            self.close_tab_in_place(tab);
        }
        self.selection.clear();
        if count > 0 {
            self.show_toast(
                if count == 1 {
                    "Closed a tab".into()
                } else {
                    format!("Closed {count} tabs")
                },
                Some(("Undo", ToastAction::Reopen(count))),
                cx,
            );
        }
        cx.notify();
    }

    /// While the sidebar has the keyboard, not a text field.
    pub(in crate::shell) fn typing(&self, window: &Window, cx: &App) -> bool {
        window.is_window_active()
            && window
                .focused(cx)
                .is_some_and(|focused| focused != self.focus_handle && focused != self.menu_focus)
    }
}
