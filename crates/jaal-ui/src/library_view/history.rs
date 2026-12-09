//! The Library's History: Chrome's history, a row a page, by day.

use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, ParentElement, Styled, Window, div,
    prelude::*, px,
};

use super::{HOST_FROM, LaterFor, LibraryView, Visit};
use crate::icons;
use crate::library;
use crate::shell::split_url;
use crate::theme::{TypeScale, space};
use crate::ui::{self, EmptyState, IconButton, ListRow};

/// History shows this many of the newest pages, or of the matches while
/// searching; drawing ten thousand rows would stall a frame.
const HISTORY_SHOWN: usize = 300;

type OpenPage = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl LibraryView {
    /// History's pages: the newest, or those matching the search.
    pub(super) fn pages(&self) -> Vec<&Visit> {
        self.matching_pages().take(HISTORY_SHOWN).collect()
    }

    fn matching_pages(&self) -> impl Iterator<Item = &Visit> {
        let query = self.query_text.trim().to_lowercase();
        self.data.history.iter().filter(move |visit| {
            query.is_empty()
                || visit.title.to_lowercase().contains(&query)
                || visit.url.to_lowercase().contains(&query)
        })
    }

    /// Chrome's history by day: one row a page, newest first. A click
    /// opens the page in a new tab.
    pub(super) fn render_history(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.data.theme.clone();
        let show_host = width >= HOST_FROM;
        let now = library::now();
        let offset = library::local_offset();
        let pages: Vec<Visit> = self.pages().into_iter().cloned().collect();
        if pages.is_empty() {
            return self.empty_list(self.no_history());
        }
        let mut children: Vec<AnyElement> = Vec::new();
        let mut last_header = String::new();
        let mut picked = None;
        let shown = pages.len();
        for visit in &pages {
            let heading = library::day_label(visit.at, now, offset);
            if heading != last_header {
                children.push(ui::section_header(heading.clone(), &theme).into_any_element());
                last_header = heading;
            }
            if self.picked_page.as_ref() == Some(&visit.url) {
                picked = Some(children.len());
            }
            children.push(self.history_row(visit, show_host, cx));
        }
        if shown == HISTORY_SHOWN {
            children.push(
                div()
                    .px(px(space::S2))
                    .pt(px(space::S4))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(if self.searching() {
                        format!("The newest {HISTORY_SHOWN} matches. Search for more words to narrow it.")
                    } else {
                        format!("The newest {HISTORY_SHOWN} pages. Search to find older ones.")
                    })
                    .into_any_element(),
            );
        }
        self.scroll_list(children, picked)
    }

    fn no_history(&self) -> EmptyState {
        if self.searching() {
            EmptyState::new(
                icons::SEARCH,
                "No pages match",
                format!("No page you visited matches “{}”.", self.query_text.trim()),
                &self.data.theme,
            )
        } else {
            EmptyState::new(
                icons::CLOCK,
                "No history yet",
                "Every page you visit shows up here by day.",
                &self.data.theme,
            )
        }
    }

    /// One page: favicon, title, host and time, with Open in new tab, Save,
    /// Later and Remove from history at its end.
    fn history_row(&self, visit: &Visit, show_host: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let (host, _) = split_url(&visit.url);
        let title = if visit.title.trim().is_empty() {
            crate::bar_model::plain_address(&visit.url).to_string()
        } else {
            visit.title.clone()
        };
        let saved = self
            .data
            .library
            .kept(&visit.url)
            .is_some_and(|task| task.saved);
        let later = LaterFor::Page(visit.url.clone());
        let picked = self.picked_page.as_ref() == Some(&visit.url)
            || self.later_for.as_ref() == Some(&later);
        let (url, page_title) = (visit.url.clone(), visit.title.clone());
        // An incoming catalog can reorder the rows while the mouse is down.
        ListRow::new(
            (ElementId::from("history-page"), visit.url.clone()),
            title,
            theme,
        )
        .leading(self.page_favicon(&visit.url))
        .when(show_host && !host.is_empty(), |row| row.detail(host))
        .when(saved, |row| {
            row.trailing(ui::icon(icons::BOOKMARK, theme.ink_3))
        })
        .meta(library::clock_12(visit.at, library::local_offset()))
        .selected(picked)
        .action(
            IconButton::new("history-open", icons::OPEN, "Open in new tab", theme)
                .on_click(Self::open_page(&visit.url, cx)),
        )
        .action(
            IconButton::new(
                "history-save",
                icons::BOOKMARK,
                if saved { "Remove from Saved" } else { "Save" },
                theme,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let (url, title) = (url.clone(), page_title.clone());
                this.call(cx, move |shell, cx| {
                    shell.toggle_page_saved(&url, &title, cx)
                });
            })),
        )
        .action(self.later_button(later, cx))
        .action(
            IconButton::new("history-delete", icons::TRASH, "Remove from history", theme)
                .danger_on_hover(theme)
                .on_click({
                    let url = visit.url.clone();
                    cx.listener(move |this, _, _, cx| this.delete_page(url.clone(), cx))
                }),
        )
        .on_click(Self::open_page(&visit.url, cx))
        .into_any_element()
    }

    /// Deletes a page from Chrome's history. When it was the picked row and
    /// the engine took it out, the next one down takes its place, as Delete
    /// does for tasks; a refused delete leaves the pick on the page it named.
    pub(super) fn delete_page(&mut self, url: String, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        // The page past the drawn rows slides up into view, so the next
        // pick comes from every match, not only the drawn ones.
        let urls: Vec<&str> = self
            .matching_pages()
            .map(|visit| visit.url.as_str())
            .collect();
        let next = urls.iter().position(|each| *each == url).and_then(|at| {
            urls.get(at + 1)
                .or_else(|| urls.get(at.checked_sub(1)?))
                .map(|next| (*next).to_string())
        });
        let shell = self.shell.clone();
        let view = cx.entity().downgrade();
        // Deferred like `call`: the shell pushes the new Library back into
        // this view, which can't happen while this view is being updated.
        cx.defer(move |cx| {
            let deleted = shell
                .update(cx, |shell, cx| shell.delete_history_page(&url, cx))
                .unwrap_or(false);
            if deleted {
                let _ = view.update(cx, |this, cx| {
                    if this.picked_page.as_ref() == Some(&url) {
                        this.picked_page = next;
                    }
                    if matches!(&this.later_for, Some(LaterFor::Page(page)) if page == &url) {
                        this.later_for = None;
                    }
                    cx.notify();
                });
            }
        });
    }

    fn open_page(url: &str, cx: &mut Context<Self>) -> OpenPage {
        let url = url.to_string();
        Box::new(cx.listener(move |this, _, _, cx| {
            this.picked_page = Some(url.clone());
            let url = url.clone();
            this.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
        }))
    }
}
