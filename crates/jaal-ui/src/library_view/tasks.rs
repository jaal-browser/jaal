//! The Library's task rows, in Archive, Later and a search across
//! them: a row a tab that left the sidebar, its actions at the row's end,
//! and its pages beneath it when expanded.

use gpui::{
    AnyElement, Context, Focusable, ParentElement, SharedString, Styled, Window, div, prelude::*,
    px,
};

use super::{HOST_FROM, LaterFor, LibraryView, Section};
use crate::icons;
use crate::library::{self, Task};
use crate::shell::split_url;
use crate::sidebar::Id;
use crate::theme::{TypeScale, radius, size as sizes, space};
use crate::ui::{self, Button, EmptyState, IconButton, ListRow};

impl LibraryView {
    /// Delete forgets the selected task, or in History deletes the picked
    /// page from Chrome's history, and the next one down takes its place.
    pub(super) fn remove_selected(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.in_history() {
            let picked = self.picked_page.as_ref();
            if let Some(url) = self
                .pages()
                .iter()
                .find(|visit| Some(&visit.url) == picked)
                .map(|visit| visit.url.clone())
            {
                self.delete_page(url, cx);
            }
            return;
        }
        // Forgetting a task has no Undo, so a Delete typed into the search
        // never reaches it; only a focused list forgets.
        if self.query.focus_handle(cx).is_focused(window) {
            return;
        }
        let Some(id) = self.selected else {
            return;
        };
        let ids: Vec<Id> = self.visible().iter().map(|task| task.id).collect();
        let at = ids.iter().position(|each| *each == id);
        self.selected = at.and_then(|at| {
            ids.get(at + 1)
                .or_else(|| ids.get(at.checked_sub(1)?))
                .copied()
        });
        self.call(cx, move |shell, cx| shell.forget_task(id, cx));
        cx.notify();
    }

    pub(super) fn render_list(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.data.theme.clone();
        let show_host = width >= HOST_FROM;
        let mut children = self.thread_rows(cx);
        let rows = self.task_rows();
        if rows.is_empty() && children.is_empty() {
            return self.empty_list(self.no_tasks());
        }
        let mut last_header = String::new();
        let mut picked = None;
        for (heading, id) in rows {
            if heading != last_header {
                children.push(ui::section_header(heading.clone(), &theme).into_any_element());
                last_header = heading;
            }
            let Some(task) = self.data.library.task(id).cloned() else {
                continue;
            };
            if self.selected == Some(id) {
                picked = Some(children.len());
            }
            children.push(self.render_task_row(&task, show_host, cx));
            if self.expanded.contains(&id) {
                children.push(self.render_task_pages(&task, cx));
            }
        }
        self.scroll_list(children, picked)
    }

    /// Each task shown, with the heading it goes under: the day it left, or
    /// in Later, when it comes back.
    fn task_rows(&self) -> Vec<(String, Id)> {
        let later = self.section == Section::Later && !self.searching();
        let (now, offset) = (library::now(), library::local_offset());
        self.visible()
            .iter()
            .map(|task| {
                let heading = if later {
                    task.later
                        .as_ref()
                        .map(library::comes_back)
                        .unwrap_or_default()
                } else {
                    library::day_label(task.closed, now, offset)
                };
                (heading, task.id)
            })
            .collect()
    }

    /// Ask threads, in Archive and in a search.
    fn thread_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.section != Section::Archive && !self.searching() {
            return Vec::new();
        }
        let theme = &self.data.theme;
        let query = self.query_text.trim().to_lowercase();
        let threads: Vec<_> = self
            .data
            .threads
            .iter()
            .filter(|thread| thread.title.to_lowercase().contains(&query))
            .cloned()
            .collect();
        if threads.is_empty() {
            return Vec::new();
        }
        std::iter::once(ui::section_header("Threads", theme).into_any_element())
            .chain(threads.into_iter().map(|thread| {
                let id = thread.id.clone();
                ListRow::new(
                    SharedString::from(format!("library-ai-thread-{id}")),
                    thread.title.clone(),
                    theme,
                )
                .leading(ui::icon(icons::SPARKLE, theme.ink_3))
                .when_some(
                    crate::overlay::trace_ai_off_target("library thread"),
                    |row, trace| row.trailing(trace),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = id.clone();
                    this.call(cx, move |shell, cx| shell.reopen_thread(&id, cx));
                }))
                .into_any_element()
            }))
            .collect()
    }

    fn no_tasks(&self) -> EmptyState {
        let theme = &self.data.theme;
        if self.searching() {
            return EmptyState::new(
                icons::SEARCH,
                "No matches",
                format!(
                    "Nothing in Archive or Later matches “{}”.",
                    self.query_text.trim()
                ),
                theme,
            );
        }
        match self.section {
            Section::Later => EmptyState::new(
                icons::CLOCK,
                "Nothing waiting",
                "Snooze a tab from its menu, or a page from History. It comes back at the time you pick.",
                theme,
            ),
            _ => EmptyState::new(
                icons::LIBRARY,
                "Nothing archived yet",
                "Tabs you close, and tabs that go to sleep, land here by day, ready to restore.",
                theme,
            ),
        }
    }

    /// A click restores the task; its other actions show at the row's end.
    fn render_task_row(&self, task: &Task, show_host: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let url = task.last_page().map_or("", |page| page.url.as_str());
        let (host, _) = split_url(url);
        let detail = match task.pages.len() {
            0 | 1 => host,
            count => format!("{count} pages"),
        };
        let id = task.id;
        let meta = (self.section != Section::Later || self.searching())
            .then(|| library::clock_12(task.closed, library::local_offset()));
        let selected = self.selected == Some(id) || self.later_for == Some(LaterFor::Task(id));
        let row = ListRow::new(("task", id as usize), task.title.clone(), theme)
            .leading(self.page_favicon(url))
            .when(show_host && !detail.is_empty(), |row| row.detail(detail))
            .when_some(meta, |row, meta| row.meta(meta))
            .selected(selected)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = Some(id);
                this.call(cx, move |shell, cx| shell.open_task(id, cx));
            }));
        self.task_actions(row, task, cx).into_any_element()
    }

    fn task_actions(&self, row: ListRow, task: &Task, cx: &mut Context<Self>) -> ListRow {
        let theme = &self.data.theme;
        let id = task.id;
        let key = id as usize;
        let (pages_icon, pages_label) = if self.expanded.contains(&id) {
            (icons::DOWN, "Hide pages")
        } else {
            (icons::CHEVRON, "Show pages")
        };
        let (open_icon, open_label) = if task.later.is_some() {
            (icons::OPEN, "Open now")
        } else {
            (icons::RESTORE, "Restore")
        };
        row.action(
            IconButton::new(("task-pages", key), pages_icon, pages_label, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_expanded(id, cx))),
        )
        .action(
            IconButton::new(("task-open", key), open_icon, open_label, theme).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.call(cx, move |shell, cx| shell.open_task(id, cx));
                }),
            ),
        )
        .when(task.later.is_none(), |row| {
            row.action(self.later_button(LaterFor::Task(id), cx))
        })
        .action(
            IconButton::new(
                ("task-forget", key),
                icons::TRASH,
                "Forget this task",
                theme,
            )
            .danger_on_hover(theme)
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.selected == Some(id) {
                    this.selected = None;
                }
                this.call(cx, move |shell, cx| shell.forget_task(id, cx));
            })),
        )
    }

    /// Under an expanded task: when and where it was open, a way to rename
    /// it, and its pages, the last one open first.
    fn render_task_pages(&self, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let id = task.id;
        let pages: Vec<AnyElement> = task
            .pages
            .iter()
            .rev()
            .enumerate()
            .map(|(index, page)| {
                let url = page.url.clone();
                let (host, _) = split_url(&page.url);
                ListRow::new(
                    SharedString::from(format!("task-{id}-page-{index}")),
                    page.title.clone(),
                    theme,
                )
                .leading(self.page_favicon(&page.url))
                .detail(host)
                .when(index == 0 && task.pages.len() > 1, |row| {
                    row.meta("Last open")
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let url = url.clone();
                    this.call(cx, move |shell, cx| shell.open_task_page(id, &url, cx));
                }))
                .into_any_element()
            })
            .collect();
        // Indented so the pages' icons line up with the task's title.
        div()
            .pl(px(sizes::ICON + space::S3))
            .pb(px(space::S2))
            .flex()
            .flex_col()
            .child(self.task_facts(task, cx))
            .children(pages)
            .into_any_element()
    }

    /// "Today, 8:44 – 8:58 AM · 14 min · Work" and Rename, or the name
    /// being typed.
    fn task_facts(&self, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        if let Some((_, input)) = self.renaming.as_ref().filter(|(id, _)| *id == task.id) {
            return div()
                .h(px(sizes::CONTROL))
                .mx(px(space::S2))
                .px(px(space::S2))
                .flex()
                .items_center()
                .rounded(px(radius::MEDIUM))
                .bg(theme.surface)
                .border_1()
                .border_color(theme.accent)
                .child(input.clone())
                .into_any_element();
        }
        let (now, offset) = (library::now(), library::local_offset());
        let minutes = match ((task.closed - task.opened) / 60).max(0) {
            0 => "under a minute".to_string(),
            minutes => format!("{minutes} min"),
        };
        let facts = format!(
            "{}, {} · {minutes} · {}",
            library::day_label(task.closed, now, offset),
            time_range(task.opened, task.closed, offset),
            self.space_name(task.space)
        );
        let renamed = task.clone();
        div()
            .h(px(sizes::CONTROL))
            .pl(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(facts),
            )
            .child(
                Button::ghost(("task-rename", task.id as usize), "Rename", theme).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.start_rename(&renamed, window, cx);
                    }),
                ),
            )
            .into_any_element()
    }
}

/// "8:44 – 8:58 AM", or "11:40 AM – 12:10 PM" across noon.
pub(super) fn time_range(from: i64, to: i64, offset: i64) -> String {
    let (start, end) = (
        library::clock_12(from, offset),
        library::clock_12(to, offset),
    );
    match (start.rsplit_once(' '), end.rsplit_once(' ')) {
        (Some((time, half)), Some((_, end_half))) if half == end_half => {
            format!("{time} – {end}")
        }
        _ => format!("{start} – {end}"),
    }
}

#[cfg(test)]
mod tests {
    use super::time_range;

    #[test]
    fn a_time_range_says_am_or_pm_once_unless_it_crosses_noon() {
        let nine = 9 * 3600;
        assert_eq!(time_range(nine, nine + 14 * 60, 0), "9:00 – 9:14 AM");
        assert_eq!(
            time_range(nine + 3 * 3600, nine + 4 * 3600, 0),
            "12:00 – 1:00 PM"
        );
        assert_eq!(
            time_range(nine + 2 * 3600, nine + 4 * 3600, 0),
            "11:00 AM – 1:00 PM"
        );
    }
}
