//! The Library's task rows, in Archive, Later, Saved and a search across
//! them: a row a tab that left the sidebar, its actions in its time's
//! place, and its pages unfolding beneath it.

use std::collections::HashMap;

use gpui::{
    AnimationExt, AnyElement, Context, Focusable, ParentElement, SharedString, Styled, Window, div,
    prelude::*, px,
};

use super::row::{self, Row};
use super::{HOST_FROM, LaterFor, LibraryView, Section, time_range};
use crate::icons;
use crate::library::{self, Task};
use crate::motion;
use crate::shell::split_url;
use crate::sidebar::Id;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{TypeScale, radius, size as sizes, space};
use crate::ui::{self, Button, IconButton};

/// The heading a task goes under.
struct Heading {
    /// Tasks with the same key share a heading.
    key: i64,
    label: String,
    date: Option<String>,
}

impl LibraryView {
    pub(super) fn render_list(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.data.theme.clone();
        let show_host = width >= HOST_FROM;
        let list = self.list_key();
        let mut children: Vec<AnyElement> = self
            .thread_rows(cx)
            .into_iter()
            .enumerate()
            .map(|(index, thread)| row::arriving(thread, list, index))
            .collect();
        let rows = self.task_rows();
        if rows.is_empty() && children.is_empty() {
            return self.empty_list(self.no_tasks());
        }
        let mut under: HashMap<i64, usize> = HashMap::new();
        for (heading, _) in &rows {
            *under.entry(heading.key).or_default() += 1;
        }
        let mut last_key = None;
        let mut picked = None;
        for (heading, id) in rows {
            if last_key != Some(heading.key) {
                last_key = Some(heading.key);
                let count = under.get(&heading.key).copied().unwrap_or(0);
                let header = row::day_header(
                    heading.label,
                    heading.date,
                    Some(row::counted(count, "tab", "tabs")),
                    &theme,
                );
                children.push(row::arriving(
                    header.into_any_element(),
                    list,
                    children.len(),
                ));
            }
            let Some(task) = self.data.library.task(id).cloned() else {
                continue;
            };
            if self.selected == Some(id) {
                picked = Some(children.len());
            }
            let task_row = self.render_task_row(&task, show_host, cx);
            children.push(row::arriving(task_row, list, children.len()));
            let folding = self.folding.contains(&id);
            if folding || self.expanded.contains(&id) {
                children.push(self.render_task_pages(&task, folding, cx));
            }
        }
        self.scroll_list(children, picked, width)
    }

    /// Each task shown, with the heading it goes under: the day it left,
    /// or in Later, the day it comes back.
    fn task_rows(&self) -> Vec<(Heading, Id)> {
        let later = self.section == Section::Later && !self.searching();
        let (now, offset) = (library::now(), library::local_offset());
        self.visible()
            .iter()
            .map(|task| {
                let wake = task.later.as_ref().map(|later| later.wake).filter(|_| later);
                let heading = match wake {
                    Some(library::NEVER) => Heading {
                        key: library::NEVER,
                        label: "Until you open it".into(),
                        date: None,
                    },
                    Some(wake) => Heading {
                        key: row::day_of(wake, offset),
                        label: library::day_ahead(wake, now, offset),
                        date: Some(library::day_date(wake, now, offset)),
                    },
                    None => Heading {
                        key: row::day_of(task.closed, offset),
                        label: library::day_label(task.closed, now, offset),
                        date: Some(library::day_date(task.closed, now, offset)),
                    },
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
        let count = row::counted(threads.len(), "thread", "threads");
        std::iter::once(row::day_header("Threads", None, Some(count), theme).into_any_element())
            .chain(threads.into_iter().map(|thread| {
                let id = thread.id.clone();
                Row::new(
                    SharedString::from(format!("library-ai-thread-{id}")),
                    thread.title.clone(),
                    theme,
                )
                .leading(ui::icon(icons::SPARKLE, theme.ink_3))
                .matching(&self.query_text)
                .when_some(
                    crate::overlay::trace_ai_off_target("library thread"),
                    |row, trace| row.status(trace),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = id.clone();
                    this.call(cx, move |shell, cx| shell.reopen_thread(&id, cx));
                }))
                .into_any_element()
            }))
            .collect()
    }

    fn no_tasks(&self) -> gpui::Div {
        let theme = &self.data.theme;
        if self.searching() {
            return row::empty(
                icons::SEARCH,
                "No matches",
                format!(
                    "Nothing in Archive, Later or Saved matches “{}”.",
                    self.query_text.trim()
                ),
                None,
                theme,
            );
        }
        match self.section {
            Section::Later => row::empty(
                Section::Later.icon(),
                "Nothing waiting",
                "Snooze a tab from its menu, or a page from History. It comes back at the time you pick.",
                None,
                theme,
            ),
            Section::Saved => row::empty(
                Section::Saved.icon(),
                "Nothing saved yet",
                "Save a page from History, or a tab from Archive, and it stays here until you remove it.",
                None,
                theme,
            ),
            _ => row::empty(
                Section::Archive.icon(),
                "Nothing archived yet",
                "Tabs you close, and tabs that go to sleep, land here by day, ready to restore.",
                None,
                theme,
            ),
        }
    }

    /// A click restores the task; its other actions show in its time's
    /// place, and the chevron at its end unfolds its pages.
    fn render_task_row(&self, task: &Task, show_host: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let url = task.last_page().map_or("", |page| page.url.as_str());
        let (host, _) = split_url(url);
        let id = task.id;
        let waiting = self.section == Section::Later && !self.searching();
        let offset = library::local_offset();
        let meta = match task.later.as_ref().filter(|_| waiting) {
            Some(later) if later.wake == library::NEVER => None,
            Some(later) => Some(library::clock_12(later.wake, offset)),
            None => Some(library::clock_12(task.closed, offset)),
        };
        let selected = self.selected == Some(id) || self.later_for == Some(LaterFor::Task(id));
        let (pages_icon, pages_label) = if self.expanded.contains(&id) {
            (icons::DOWN, "Hide pages")
        } else {
            (icons::CHEVRON, "Show pages")
        };
        let row = Row::new(("task", id as usize), task.title.clone(), theme)
            .leading(self.page_favicon(url))
            .matching(&self.query_text)
            .when(show_host, |row| match task.pages.len() {
                0 | 1 if host.is_empty() => row,
                0 | 1 => row.detail(host),
                count => row.chip(ui::chip(format!("{count} pages"), theme)),
            })
            .when(task.saved && self.section != Section::Saved, |row| {
                row.status(ui::icon(icons::BOOKMARK, theme.ink_3))
            })
            .when(task.later.is_some() && !waiting, |row| {
                row.status(ui::icon(Section::Later.icon(), theme.ink_3))
            })
            .when_some(meta, |row, meta| row.meta(meta))
            .selected(selected)
            .end(
                IconButton::new(("task-pages", id as usize), pages_icon, pages_label, theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_expanded(id, cx))),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = Some(id);
                this.call(cx, move |shell, cx| shell.open_task(id, cx));
            }));
        self.task_actions(row, task, cx).into_any_element()
    }

    fn task_actions(&self, row: Row, task: &Task, cx: &mut Context<Self>) -> Row {
        let theme = &self.data.theme;
        let id = task.id;
        let key = id as usize;
        let (open_icon, open_label) = if task.later.is_some() {
            (icons::OPEN, "Open now")
        } else {
            (icons::RESTORE, "Restore")
        };
        let save_label = if task.saved {
            "Remove from Saved"
        } else {
            "Save"
        };
        row.action(
            IconButton::new(("task-open", key), open_icon, open_label, theme).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.call(cx, move |shell, cx| shell.open_task(id, cx));
                }),
            ),
        )
        .when(task.later.is_none(), |row| {
            row.action(self.later_button(LaterFor::Task(id), key, cx))
        })
        .action(
            IconButton::new(("task-save", key), icons::BOOKMARK, save_label, theme).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.call(cx, move |shell, cx| shell.toggle_task_saved(id, cx));
                }),
            ),
        )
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

    /// Right shows the selected task's pages, Left hides them.
    pub(super) fn expand_selected(&mut self, expand: bool, cx: &mut Context<Self>) {
        let Some(id) = self.current().map(|task| task.id) else {
            return;
        };
        if self.in_history() || self.expanded.contains(&id) == expand {
            return;
        }
        self.selected = Some(id);
        self.toggle_expanded(id, cx);
    }

    /// Unfolds a task's pages, or folds them away: they stay on screen for
    /// the moment the fold takes.
    fn toggle_expanded(&mut self, id: Id, cx: &mut Context<Self>) {
        self.folding.retain(|each| *each != id);
        match self.expanded.iter().position(|each| *each == id) {
            Some(at) => {
                self.expanded.remove(at);
                self.folding.push(id);
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(motion::duration(motion::CLOSE.duration))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        // Unfolded again meanwhile, it is no longer folding.
                        this.folding.retain(|each| *each != id);
                        cx.notify();
                    });
                })
                .detach();
            }
            None => self.expanded.push(id),
        }
        cx.notify();
    }

    /// Under an unfolded task: when and where it was open, a way to rename
    /// it, and its pages, the last one open first. `folding` plays it
    /// leaving.
    fn render_task_pages(&self, task: &Task, folding: bool, cx: &mut Context<Self>) -> AnyElement {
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
                Row::new(
                    SharedString::from(format!("task-{id}-page-{index}")),
                    page.title.clone(),
                    theme,
                )
                .leading(self.page_favicon(&page.url))
                .matching(&self.query_text)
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
        let height = sizes::CONTROL + pages.len() as f32 * sizes::ROW + space::S2;
        // Indented so the pages' icons line up with the task's title, with
        // a line down from the task's own icon, as a folder's tabs have in
        // the sidebar.
        let inner = div()
            .relative()
            .h(px(height))
            .pl(px(sizes::ICON + space::S3))
            .flex()
            .flex_col()
            .child(
                div()
                    .absolute()
                    .left(px(space::S2 + sizes::ICON / 2.))
                    .top(px(space::S1))
                    .bottom(px(space::S3))
                    // A border is one device pixel at any scale; a 1 px box
                    // is two at 125%.
                    .border_l_1()
                    .border_color(theme.line_strong),
            )
            .child(self.task_facts(task, cx))
            .children(pages);
        let (name, preset) = if folding {
            ("task-fold", motion::CLOSE)
        } else {
            ("task-unfold", motion::OPEN)
        };
        div()
            .flex_none()
            .overflow_hidden()
            .child(inner)
            .with_animation((name, id as usize), preset.animation(), move |pages, t| {
                // Height stays off the spring: an overshoot would push the
                // rows below down and back.
                let shown = if folding {
                    1. - preset.ease(t)
                } else {
                    motion::ease_out(t)
                };
                pages.h(px(height * shown)).opacity(shown)
            })
            .into_any_element()
    }

    /// "Today, 8:44 – 8:58 AM · 14 min · Work" and Rename, or the name
    /// being typed.
    fn task_facts(&self, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        if let Some((_, input)) = self.renaming.as_ref().filter(|(id, _)| *id == task.id) {
            return div()
                .h(px(sizes::CONTROL))
                .flex_none()
                .mx(px(space::S2))
                .px(px(space::S2))
                .flex()
                .items_center()
                .rounded(px(radius::MEDIUM))
                .bg(theme.fill)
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
            .flex_none()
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

    fn start_rename(&mut self, task: &Task, window: &mut Window, cx: &mut Context<Self>) {
        let theme = &self.data.theme;
        let id = task.id;
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                "Name",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(task.title.clone(), cx);
            input.select_all_text(cx);
            input
        });
        window.focus(&input.focus_handle(cx));
        self._subscriptions.push(cx.subscribe_in(
            &input,
            window,
            move |this: &mut Self, _, event, window, cx| match event {
                TextInputEvent::Submit(text) => {
                    let text = text.clone();
                    this.renaming = None;
                    this.call(cx, move |shell, cx| shell.rename_task(id, &text, cx));
                    window.focus(&this.focus_handle);
                }
                TextInputEvent::Cancel => {
                    this.renaming = None;
                    window.focus(&this.focus_handle);
                    cx.notify();
                }
                TextInputEvent::Changed(_) => {}
            },
        ));
        self.renaming = Some((id, input));
        cx.notify();
    }
}
