//! The Library's History: Chrome's history, a row a page, by day.

use std::collections::HashMap;

use gpui::{
    AnyElement, App, ClickEvent, Context, ParentElement, Styled, Window, div, prelude::*, px,
};

use super::row::{self, Row};
use super::{HOST_FROM, LaterFor, LibraryView, Visit};
use crate::icons;
use crate::library;
use crate::shell::split_url;
use crate::theme::{TypeScale, space};
use crate::ui::{self, IconButton};

/// History shows this many of the newest pages, or of the matches while
/// searching; drawing ten thousand rows would stall a frame.
const HISTORY_SHOWN: usize = 300;

type OpenPage = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl LibraryView {
    /// Every page in History that matches the search, newest first.
    fn matching_pages(&self) -> impl Iterator<Item = &Visit> {
        let query = self.query_text.trim().to_lowercase();
        self.data.history.iter().filter(move |visit| {
            query.is_empty()
                || visit.title.to_lowercase().contains(&query)
                || visit.url.to_lowercase().contains(&query)
        })
    }

    /// History's pages: the newest, or those matching the search.
    pub(super) fn pages(&self) -> Vec<&Visit> {
        self.matching_pages().take(HISTORY_SHOWN).collect()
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
        // A day's count is of all its pages, shown or not.
        let mut in_day: HashMap<i64, usize> = HashMap::new();
        for visit in self.matching_pages() {
            *in_day.entry(row::day_of(visit.at, offset)).or_default() += 1;
        }
        let (one, many) = if self.searching() {
            ("match", "matches")
        } else {
            ("page", "pages")
        };
        let list = self.list_key();
        let mut children: Vec<AnyElement> = Vec::new();
        let mut last_day = None;
        let mut picked = None;
        let shown = pages.len();
        for (index, visit) in pages.iter().enumerate() {
            let day = row::day_of(visit.at, offset);
            if last_day != Some(day) {
                last_day = Some(day);
                let count = in_day.get(&day).copied().unwrap_or(0);
                let header = row::day_header(
                    library::day_label(visit.at, now, offset),
                    Some(library::day_date(visit.at, now, offset)),
                    Some(row::counted(count, one, many)),
                    &theme,
                );
                children.push(row::arriving(
                    header.into_any_element(),
                    list,
                    children.len(),
                ));
            }
            if self.picked_page.as_ref() == Some(&visit.url) {
                picked = Some(children.len());
            }
            let page = self.history_row(index, visit, show_host, cx);
            children.push(row::arriving(page, list, children.len()));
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
        self.scroll_list(children, picked, width)
    }

    fn no_history(&self) -> gpui::Div {
        let theme = &self.data.theme;
        if self.searching() {
            row::empty(
                icons::SEARCH,
                "No pages match",
                format!("No page you visited matches “{}”.", self.query_text.trim()),
                None,
                theme,
            )
        } else {
            row::empty(
                icons::CLOCK,
                "No history yet",
                "Every page you visit shows up here by day.",
                None,
                theme,
            )
        }
    }

    /// One page: favicon, title, host and time, with Open in new tab, Later
    /// and Save in the time's place.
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
        let later = LaterFor::Page(visit.url.clone());
        let picked = self.picked_page.as_ref() == Some(&visit.url)
            || self.later_for.as_ref() == Some(&later);
        let (url, page_title) = (visit.url.clone(), visit.title.clone());
        Row::new(("history-page", index), title, theme)
            .leading(self.page_favicon(&visit.url))
            .matching(&self.query_text)
            .when(show_host && !host.is_empty(), |row| row.detail(host))
            .when(saved, |row| {
                row.status(ui::icon(icons::BOOKMARK, theme.ink_3))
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
                .on_click(Self::open_page(&visit.url, cx)),
            )
            .action(self.later_button(later, index, cx))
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
            .on_click(Self::open_page(&visit.url, cx))
            .into_any_element()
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
