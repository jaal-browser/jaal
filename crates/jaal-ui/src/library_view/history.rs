//! The Library's History: Chrome's history, a row a page, by day.

use gpui::{
    AnyElement, App, ClickEvent, Context, ParentElement, Styled, Window, div, prelude::*, px,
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
        let query = self.query_text.trim().to_lowercase();
        self.data
            .history
            .iter()
            .filter(|visit| {
                query.is_empty()
                    || visit.title.to_lowercase().contains(&query)
                    || visit.url.to_lowercase().contains(&query)
            })
            .take(HISTORY_SHOWN)
            .collect()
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
        for (index, visit) in pages.iter().enumerate() {
            let heading = library::day_label(visit.at, now, offset);
            if heading != last_header {
                children.push(ui::section_header(heading.clone(), &theme).into_any_element());
                last_header = heading;
            }
            if self.picked_page == Some(index) {
                picked = Some(children.len());
            }
            children.push(self.history_row(index, visit, show_host, cx));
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

    /// One page: favicon, title, host and time, with Open in new tab, Save
    /// and Later at its end.
    fn history_row(
        &self,
        index: usize,
        visit: &Visit,
        show_host: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        let picked =
            self.picked_page == Some(index) || self.later_for == Some(LaterFor::Page(index));
        let (url, page_title) = (visit.url.clone(), visit.title.clone());
        ListRow::new(("history-page", index), title, theme)
            .leading(self.page_favicon(&visit.url))
            .when(show_host && !host.is_empty(), |row| row.detail(host))
            .when(saved, |row| {
                row.trailing(ui::icon(icons::BOOKMARK, theme.ink_3))
            })
            .meta(library::clock_12(visit.at, library::local_offset()))
            .selected(picked)
            .action(
                IconButton::new(
                    ("history-open", index),
                    icons::OPEN,
                    "Open in new tab",
                    theme,
                )
                .on_click(Self::open_page(index, &visit.url, cx)),
            )
            .action(
                IconButton::new(
                    ("history-save", index),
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
            .action(self.later_button(LaterFor::Page(index), cx))
            .on_click(Self::open_page(index, &visit.url, cx))
            .into_any_element()
    }

    fn open_page(index: usize, url: &str, cx: &mut Context<Self>) -> OpenPage {
        let url = url.to_string();
        Box::new(cx.listener(move |this, _, _, cx| {
            this.picked_page = Some(index);
            let url = url.clone();
            this.call(cx, move |shell, cx| shell.open_history_page(&url, cx));
        }))
    }
}
