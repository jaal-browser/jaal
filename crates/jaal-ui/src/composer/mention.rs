//! `@` in the composer: give open tabs to the thread as context. The list
//! stays open for several picks: This tab, then Today, then pinned, then
//! all of Today at once.

use crate::bar_model::{self, Block, OpenTab, Pick, Results};
use jaal_engine::Tab;

/// The most tabs one Ask carries: jaal-ai gives the model no more
/// (`ai/main.ts`).
pub(crate) const MAX_TABS: usize = 8;

/// The words after an `@` that starts the field's last word, while it is
/// being typed: "summarize @git" is "git", "a@b.c" is nothing.
pub(crate) fn mention_query(text: &str) -> Option<&str> {
    text.rsplit(char::is_whitespace).next()?.strip_prefix('@')
}

/// The field without the `@word` being typed.
pub(crate) fn without_mention(text: &str) -> String {
    match mention_query(text) {
        Some(query) => text[..text.len() - query.len() - 1].trim_end().to_owned(),
        None => text.to_owned(),
    }
}

/// What Enter sends when the `@` list found no tab: a bare `@` drops, and
/// an `@word` is the user's own ("what did @jack say") and stays.
pub(crate) fn typed_prompt(text: &str) -> String {
    match mention_query(text) {
        Some("") => without_mention(text),
        _ => text.trim().to_owned(),
    }
}

/// How well `query` finds `text`: at the start, at a word, anywhere, or as
/// letters in order. None when it doesn't.
fn score(text: &str, query: &str) -> Option<u32> {
    if query.is_empty() {
        return Some(0);
    }
    let text = text.to_lowercase();
    if text.starts_with(query) {
        return Some(400);
    }
    if let Some(at) = text.find(query) {
        let word = text[..at].ends_with(|c: char| !c.is_alphanumeric());
        return Some(if word { 300 } else { 200 });
    }
    let mut letters = text.chars();
    query
        .chars()
        .all(|wanted| letters.any(|c| c == wanted))
        .then_some(100)
}

fn row(open: &OpenTab, title: Option<&str>) -> Block {
    let mut row = bar_model::tab_row(open);
    if let Some(title) = title {
        row.detail = row.title.clone();
        row.title = title.into();
    }
    row.pick = Pick::Mention(open.tab);
    row.kind = String::new();
    row.fill = String::new();
    Block::Row(row)
}

/// The open tabs `query` finds, without those already given. `tabs` are
/// the window's tabs in Today's order, newest first; `this_tab` is the
/// page the bar opened over.
pub(crate) fn mention_rows(
    query: &str,
    tabs: &[OpenTab],
    given: &[Tab],
    this_tab: Option<Tab>,
) -> Results {
    if given.len() >= MAX_TABS {
        return Results {
            blocks: vec![
                Block::Section("Add tabs to this thread"),
                Block::Note(format!("A thread takes {MAX_TABS} tabs at most")),
            ],
        };
    }
    let query = query.to_lowercase();
    let found = |open: &&OpenTab| {
        !given.contains(&open.tab)
            && !open.url.is_empty()
            && !open.url.starts_with("chrome://")
            && score(&open.title, &query)
                .or_else(|| score(bar_model::plain_address(&open.url), &query))
                .is_some()
    };
    let ranked = |pinned: bool| {
        let mut list: Vec<&OpenTab> = tabs
            .iter()
            .filter(|open| open.pinned == pinned && Some(open.tab) != this_tab)
            .filter(found)
            .collect();
        // Best match first; Today's own order among equals.
        list.sort_by_key(|open| {
            std::cmp::Reverse(
                score(&open.title, &query)
                    .max(score(bar_model::plain_address(&open.url), &query).map(|s| s / 2)),
            )
        });
        list
    };
    let today = ranked(false);
    let pinned = ranked(true);
    let mut blocks = vec![Block::Section("Add tabs to this thread")];
    if let Some(open) = this_tab
        .and_then(|tab| tabs.iter().find(|open| open.tab == tab))
        .filter(|open| found(open))
    {
        blocks.push(row(open, Some("This tab")));
    }
    blocks.extend(
        today
            .iter()
            .take(bar_model::MAX_ROWS)
            .map(|open| row(open, None)),
    );
    if !pinned.is_empty() {
        blocks.push(Block::Section("Pinned"));
        blocks.extend(pinned.iter().take(3).map(|open| row(open, None)));
    }
    let mut all: Vec<Tab> = tabs
        .iter()
        .filter(|open| !open.pinned && !given.contains(&open.tab))
        .map(|open| open.tab)
        .collect();
    let today_count = all.len();
    all.truncate(MAX_TABS - given.len());
    if query.is_empty() && all.len() > 1 {
        blocks.push(Block::Row(bar_model::Row {
            detail: if all.len() < today_count {
                format!("The first {} of {today_count} tabs", all.len())
            } else {
                format!("{today_count} tabs")
            },
            pick: Pick::MentionAll(all),
            lead: bar_model::Lead::Glyph(crate::icons::SPACES),
            title: "All of Today".into(),
            kind: String::new(),
            keys: "",
            fill: String::new(),
        }));
    }
    if blocks.len() == 1 {
        blocks.push(Block::Note(if query.is_empty() {
            "No other open tabs".into()
        } else {
            format!("No open tab matches \u{201c}{query}\u{201d}")
        }));
    }
    Results { blocks }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(slot: u32, title: &str, url: &str, pinned: bool) -> OpenTab {
        OpenTab {
            tab: Tab::from_raw(jaal_engine::sys::jaal_handle {
                slot,
                generation: 1,
            }),
            title: title.into(),
            url: url.into(),
            pinned,
        }
    }

    fn titles(results: &Results) -> Vec<String> {
        results
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Row(row) => Some(row.title.clone()),
                Block::Section(title) => Some(format!("[{title}]")),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_at_sign_starting_the_last_word_asks_for_a_tab() {
        assert_eq!(mention_query("compare @git"), Some("git"));
        assert_eq!(mention_query("@"), Some(""));
        assert_eq!(mention_query("mail me@example.com"), None);
        assert_eq!(mention_query("compare @git and"), None);
        assert_eq!(without_mention("compare these @git"), "compare these");
    }

    #[test]
    fn an_at_word_no_tab_matched_is_sent_as_typed() {
        assert_eq!(typed_prompt("what did @jack say"), "what did @jack say");
        assert_eq!(
            typed_prompt("summarize posts by @jack"),
            "summarize posts by @jack"
        );
        assert_eq!(typed_prompt("compare these @"), "compare these");
        assert_eq!(typed_prompt("  plain words "), "plain words");
    }

    #[test]
    fn this_tab_then_today_then_pinned_then_all_of_today() {
        let tabs = [
            open(1, "Pricing · Vercel", "https://vercel.com/pricing", false),
            open(
                2,
                "Workers pricing",
                "https://developers.cloudflare.com/workers/",
                false,
            ),
            open(3, "GitHub", "https://github.com/", true),
            open(
                4,
                "studi · vercel.json",
                "https://github.com/studi/vercel.json",
                false,
            ),
        ];
        assert_eq!(
            titles(&mention_rows("", &tabs, &[], Some(tabs[3].tab))),
            [
                "[Add tabs to this thread]",
                "This tab",
                "Pricing · Vercel",
                "Workers pricing",
                "[Pinned]",
                "GitHub",
                "All of Today",
            ]
        );
        // Typed words find tabs by title or address, best first.
        assert_eq!(
            titles(&mention_rows("pric", &tabs, &[], None)),
            [
                "[Add tabs to this thread]",
                "Pricing · Vercel",
                "Workers pricing"
            ]
        );
        // Letters in order still find a tab.
        assert_eq!(
            titles(&mention_rows("wkrs", &tabs, &[], None))[1],
            "Workers pricing"
        );
        // A tab already given isn't offered again.
        let given = [tabs[0].tab, tabs[1].tab, tabs[3].tab];
        assert_eq!(
            titles(&mention_rows("", &tabs, &given, None)),
            ["[Add tabs to this thread]", "[Pinned]", "GitHub"]
        );
    }

    #[test]
    fn wide_whitespace_before_an_at_sign_still_finds_the_word() {
        // A no-break space pasted from a page is two bytes; an ideographic
        // space is three.
        assert_eq!(mention_query("summarize\u{a0}@git"), Some("git"));
        assert_eq!(mention_query("要約\u{3000}@git"), Some("git"));
        assert_eq!(mention_query("foo\u{a0}bar"), None);
    }

    #[test]
    fn all_of_today_offers_only_as_many_tabs_as_a_thread_takes() {
        let tabs: Vec<OpenTab> = (0..20)
            .map(|slot| {
                open(
                    slot,
                    &format!("Tab {slot}"),
                    &format!("https://t{slot}.test/"),
                    false,
                )
            })
            .collect();
        let given = [tabs[0].tab, tabs[1].tab];
        let results = mention_rows("", &tabs, &given, None);
        let Some(Block::Row(all)) = results.blocks.last() else {
            panic!("no All of Today row");
        };
        assert_eq!(all.title, "All of Today");
        assert_eq!(all.detail, "The first 6 of 18 tabs");
        assert!(matches!(&all.pick, Pick::MentionAll(picked) if picked.len() == MAX_TABS - 2));
        // A thread with all it takes offers nothing more.
        let full: Vec<Tab> = tabs.iter().take(MAX_TABS).map(|open| open.tab).collect();
        assert_eq!(
            mention_rows("", &tabs, &full, None).blocks.last(),
            Some(&Block::Note(format!(
                "A thread takes {MAX_TABS} tabs at most"
            )))
        );
    }
}
