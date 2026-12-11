//! `@` in the thread page's prompt: open tabs, then pages from the
//! Library, then a file or all of Today. Each pick becomes a chip in the
//! text.

use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, SharedString, div, prelude::*, px, relative};

use super::ThreadView;
use crate::{
    composer::mention_score as score,
    icons,
    prompt_input::{Attachment, Source},
    theme::{TypeScale, radius, size, space},
};

/// The most pages one prompt carries: jaal-ai gives the model no more
/// (`ai/main.ts`).
pub(crate) const MAX_PAGES: usize = 8;
const MAX_TABS: usize = 6;
const MAX_LIBRARY: usize = 3;

/// An open tab the `@` list can offer.
#[derive(Clone)]
pub(crate) struct MentionTab {
    pub tab: jaal_engine::Tab,
    pub title: String,
    pub url: String,
    pub pinned: bool,
    pub icon: Option<Arc<RenderImage>>,
}

impl MentionTab {
    pub fn attachment(&self) -> Attachment {
        Attachment {
            source: Source::Tab(self.tab),
            url: self.url.clone(),
            title: self.title.clone(),
            icon: self.icon.clone(),
        }
    }
}

pub(super) enum Item {
    Tab(Attachment),
    /// A page from the Library, with the section it is in.
    Library(Attachment, &'static str),
    File,
    AllOfToday(Vec<Attachment>),
}

pub(super) struct Mention {
    pub items: Vec<Item>,
    pub selected: usize,
    /// "From the Library" opened it: only Library pages.
    pub library_only: bool,
}

/// The rows for `query`. `given` are the prompt's chips; `library` the
/// Library pages that match, best first.
pub(super) fn items(
    query: &str,
    tabs: &[MentionTab],
    given: &[Attachment],
    library: Vec<(Attachment, &'static str)>,
    library_only: bool,
) -> Vec<Item> {
    let room = MAX_PAGES.saturating_sub(given.len());
    if room == 0 {
        return Vec::new();
    }
    let query = query.to_lowercase();
    let taken = |source: &Source| given.iter().any(|chip| chip.source == *source);
    let mut found: Vec<(u32, &MentionTab)> = tabs
        .iter()
        .filter(|open| !taken(&Source::Tab(open.tab)) && crate::ai::is_web_page(&open.url))
        .filter_map(|open| {
            let by_title = score(&open.title, &query);
            let by_address =
                score(crate::bar_model::plain_address(&open.url), &query).map(|s| s / 2);
            by_title.max(by_address).map(|score| (score, open))
        })
        .collect();
    // Best match first; Today before pinned, then the window's order.
    found.sort_by_key(|(score, open)| (std::cmp::Reverse(*score), open.pinned));
    let mut items = Vec::new();
    if !library_only {
        items.extend(
            found
                .iter()
                .take(MAX_TABS.min(room))
                .map(|(_, open)| Item::Tab(open.attachment())),
        );
    }
    items.extend(
        library
            .into_iter()
            .filter(|(page, _)| !given.iter().any(|chip| chip.url == page.url))
            .take(MAX_LIBRARY)
            .map(|(page, section)| Item::Library(page, section)),
    );
    if library_only {
        return items;
    }
    items.push(Item::File);
    let today: Vec<Attachment> = tabs
        .iter()
        .filter(|open| {
            !open.pinned && !taken(&Source::Tab(open.tab)) && crate::ai::is_web_page(&open.url)
        })
        .take(room)
        .map(MentionTab::attachment)
        .collect();
    if query.is_empty() && today.len() > 1 {
        items.push(Item::AllOfToday(today));
    }
    items
}

impl ThreadView {
    /// One flat list, as T3 Code's: each row says where its page is.
    pub(super) fn render_mention(&self, mention: &Mention, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let mut rows: Vec<AnyElement> = mention
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| self.mention_row(index, item, index == mention.selected, cx))
            .collect();
        if mention.items.is_empty() {
            rows.push(
                div()
                    .px(px(space::S2))
                    .py(px(space::S2))
                    .text_color(theme.ink_3)
                    .child(if mention.library_only {
                        "No Library page matches".to_owned()
                    } else {
                        format!("A prompt takes {MAX_PAGES} pages at most")
                    })
                    .into_any_element(),
            );
        }
        div()
            .id("thread-mention-list")
            .flex()
            .flex_col()
            .max_h(px(320.))
            .overflow_y_scroll()
            .children(rows)
            .child(
                div()
                    .h(px(size::CONTROL))
                    .px(px(space::S2))
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .caption()
                    .text_color(theme.ink_3)
                    .child(crate::ui::keycap("Enter", theme))
                    .child("add")
                    .child(crate::ui::keycap("Esc", theme))
                    .child("close"),
            )
            .into_any_element()
    }

    fn mention_row(
        &self,
        index: usize,
        item: &Item,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let ground = crate::favicons::Ground::of(theme);
        let address = |url: &str| {
            let (host, path) = crate::shell::split_url(url);
            format!("{host}{path}")
        };
        let (lead, title, address, source): (AnyElement, String, String, String) = match item {
            Item::Tab(page) => (
                crate::favicons::render(page.icon.as_ref(), ground, size::ICON),
                page.title.clone(),
                address(&page.url),
                "Tab".into(),
            ),
            Item::Library(page, section) => (
                crate::favicons::render(page.icon.as_ref(), ground, size::ICON),
                page.title.clone(),
                address(&page.url),
                (*section).to_owned(),
            ),
            Item::File => (
                crate::ui::icon(icons::FILE, theme.ink_3).into_any_element(),
                "A file\u{2026}".to_owned(),
                String::new(),
                "Ctrl U".into(),
            ),
            Item::AllOfToday(tabs) => (
                crate::ui::icon(icons::SPACES, theme.ink_3).into_any_element(),
                "All of Today".to_owned(),
                String::new(),
                format!("{} tabs", tabs.len()),
            ),
        };
        div()
            .id(SharedString::from(format!("mention-row-{index}")))
            .relative()
            .children(super::trace(format!("mention-row-{index}")))
            .h(px(size::CONTROL + 2.))
            .flex_none()
            .px(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S2 + 2.))
            .rounded(px(radius::MEDIUM))
            .cursor_pointer()
            .when(selected, |row| row.bg(theme.selected))
            .hover(|row| row.bg(theme.fill_hover))
            .child(lead)
            .child(
                div()
                    .flex_none()
                    .max_w(relative(0.45))
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(address),
            )
            .child(
                div()
                    .flex_none()
                    .caption()
                    .text_color(theme.ink_3)
                    .child(source),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.pick_mention(index, window, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(slot: u32, title: &str, url: &str, pinned: bool) -> MentionTab {
        MentionTab {
            tab: jaal_engine::Tab::from_raw(jaal_engine::sys::jaal_handle {
                slot,
                generation: 1,
            }),
            title: title.into(),
            url: url.into(),
            pinned,
            icon: None,
        }
    }

    fn names(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                Item::Tab(page) => page.title.clone(),
                Item::Library(page, section) => format!("{} ({section})", page.title),
                Item::File => "A file".into(),
                Item::AllOfToday(tabs) => format!("All of Today ({})", tabs.len()),
            })
            .collect()
    }

    fn tabs() -> Vec<MentionTab> {
        vec![
            open(
                1,
                "How Much to Save for Retirement",
                "https://nytimes.com/save",
                false,
            ),
            open(
                2,
                "Ask HN: Index funds in 2026?",
                "https://news.ycombinator.com/item",
                false,
            ),
            open(3, "GitHub", "https://github.com/", true),
            open(4, "Settings", "chrome://settings/", false),
        ]
    }

    fn library() -> Vec<(Attachment, &'static str)> {
        vec![(
            Attachment {
                source: Source::Page,
                url: "https://nysaves.org/".into(),
                title: "NY State 529 plan".into(),
                icon: None,
            },
            "Archive",
        )]
    }

    #[test]
    fn tabs_then_library_then_a_file_and_all_of_today() {
        assert_eq!(
            names(&items("", &tabs(), &[], library(), false)),
            [
                "How Much to Save for Retirement",
                "Ask HN: Index funds in 2026?",
                "GitHub",
                "NY State 529 plan (Archive)",
                "A file",
                "All of Today (2)",
            ],
            "browser pages are never offered"
        );
    }

    #[test]
    fn typing_finds_tabs_by_title_or_address_and_drops_all_of_today() {
        assert_eq!(
            names(&items("ny", &tabs(), &[], Vec::new(), false)),
            [
                "How Much to Save for Retirement",
                "Ask HN: Index funds in 2026?",
                "A file"
            ],
            "letters in order find news.ycombinator.com, lower"
        );
    }

    #[test]
    fn a_given_page_is_not_offered_again_and_a_full_prompt_offers_nothing() {
        let given = [tabs()[0].attachment()];
        let found = names(&items("", &tabs(), &given, library(), false));
        assert!(!found.contains(&"How Much to Save for Retirement".to_owned()));
        let full: Vec<Attachment> = (0..MAX_PAGES as u32)
            .map(|slot| open(10 + slot, "Tab", "https://t.test/", false).attachment())
            .collect();
        assert!(items("", &tabs(), &full, library(), false).is_empty());
    }

    #[test]
    fn from_the_library_lists_only_library_pages() {
        assert_eq!(
            names(&items("", &tabs(), &[], library(), true)),
            ["NY State 529 plan (Archive)"]
        );
    }
}
