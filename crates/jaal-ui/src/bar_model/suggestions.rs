use super::{
    Block, Chip, Lead, MAX_CHIPS, MAX_ROWS, OpenTab, Pick, Results, Row, host, plain_address,
};
use crate::icons;
use jaal_engine::{Suggestion, Suggestions};

/// How much an open tab outranks Chrome's own suggestion of the same page:
/// switching to it beats opening it a second time.
const TAB_BOOST: i32 = 100;
/// What Chrome would give an open tab it doesn't suggest itself, such as a
/// page it keeps out of history: about a good history match when a word of
/// its title or its address starts with the text, less when the text is
/// only somewhere inside.
const TAB_PREFIX_RELEVANCE: i32 = 1200;
const TAB_INSIDE_RELEVANCE: i32 = 800;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TabMatch {
    Prefix,
    Contains,
}

pub(crate) fn same_page(a: &str, b: &str) -> bool {
    !a.is_empty() && plain_address(a) == plain_address(b)
}

fn starts_a_word(text: &str, needle: &str) -> bool {
    text.starts_with(needle)
        || text
            .match_indices(needle)
            .any(|(at, _)| !text[..at].ends_with(|c: char| c.is_alphanumeric()))
}

/// The completion to show after `typed`, selected: what Chrome inlines for
/// its default suggestion, once its suggestions are for exactly this text.
pub fn inline_completion(typed: &str, suggestions: &Suggestions) -> String {
    if typed.is_empty() || suggestions.text != typed {
        return String::new();
    }
    suggestions
        .matches
        .iter()
        .find(|found| found.default)
        .map(|found| found.inline.clone())
        .unwrap_or_default()
}

/// What is left of a shown completion once more was typed. Typing the next
/// letters of it keeps the rest selected while Chrome works out its new
/// suggestions, so the completion doesn't flicker away and back.
pub fn carry_completion(typed: &str, completion: &str, now: &str) -> String {
    let full = format!("{typed}{completion}");
    if completion.is_empty()
        || now.len() <= typed.len()
        || now.len() >= full.len()
        || !full.is_char_boundary(now.len())
        || !full[..now.len()].eq_ignore_ascii_case(now)
    {
        return String::new();
    }
    full[now.len()..].to_string()
}

fn suggestion_row(found: &Suggestion) -> Row {
    let (kind, icon) = match found.kind.as_str() {
        "history" => ("History", icons::CLOCK),
        "bookmark" => ("Bookmark", icons::BOOKMARK),
        "open_tab" => ("Tab", icons::LINK),
        "address" => ("Go", icons::LINK),
        "search" => ("Search", icons::SEARCH),
        "answer" => ("Answer", icons::SPARKLE),
        _ => ("Open", icons::LINK),
    };
    let page = matches!(found.kind.as_str(), "history" | "bookmark" | "open_tab");
    let (title, detail) = if page && !found.description.is_empty() {
        (found.description.clone(), host(&found.url))
    } else {
        (found.contents.clone(), found.description.clone())
    };
    Row {
        pick: Pick::Go(found.url.clone()),
        lead: if page {
            Lead::Page {
                url: found.url.clone(),
                tab: None,
            }
        } else {
            Lead::Glyph(icon)
        },
        title,
        detail,
        kind: kind.into(),
        keys: "",
        fill: found.fill.clone(),
    }
}

pub(crate) fn tab_row(tab: &OpenTab) -> Row {
    Row {
        pick: Pick::SwitchTo(tab.tab),
        lead: Lead::Page {
            url: tab.url.clone(),
            tab: Some(tab.tab),
        },
        title: if tab.title.is_empty() {
            plain_address(&tab.url).to_string()
        } else {
            tab.title.clone()
        },
        detail: host(&tab.url),
        kind: if tab.pinned { "Pinned" } else { "Tab" }.into(),
        keys: "",
        fill: plain_address(&tab.url).to_string(),
    }
}

pub(crate) fn typed_row(query: &str) -> Row {
    let is_search = jaal_shared::address_url(query).is_none();
    Row {
        pick: Pick::Go(query.to_string()),
        lead: Lead::Glyph(if is_search {
            icons::SEARCH
        } else {
            icons::LINK
        }),
        title: query.to_string(),
        detail: String::new(),
        kind: if is_search { "Search" } else { "Go" }.into(),
        keys: "",
        fill: String::new(),
    }
}

pub(crate) fn top_hit(mut row: Row, completed: bool, this_tab: bool) -> Row {
    let what = row.kind.clone();
    row.kind = match &row.pick {
        Pick::SwitchTo(_) => "Switch".into(),
        _ if what == "Search" => "Search".into(),
        _ if this_tab => "Load here".into(),
        _ => "Go".into(),
    };
    row.detail = match what.as_str() {
        "Tab" => format!("Open tab \u{b7} {}", row.detail),
        "Pinned" => format!("Pinned tab \u{b7} {}", row.detail),
        "Search" => "Search the web".into(),
        "Go" => "Go to this address".into(),
        _ if completed => format!("{what} \u{b7} {}", row.title),
        _ if row.detail.is_empty() => what,
        _ => format!("{what} \u{b7} {}", row.detail),
    };
    // With the address completed in the field, the top hit shows the same
    // address, so the field and the row agree.
    if completed && let Pick::Go(url) = &row.pick {
        row.title = plain_address(url).to_string();
    }
    row
}

#[expect(clippy::too_many_lines, reason = "predates the slop gates")]
pub fn for_typed(
    query: &str,
    tabs: &[OpenTab],
    suggestions: &Suggestions,
    completed: bool,
    this_tab: bool,
) -> Results {
    let query = query.trim();
    let needle = query.to_lowercase();
    let mut tab_hits: Vec<(&OpenTab, TabMatch)> = tabs
        .iter()
        .filter_map(|tab| {
            let title = tab.title.to_lowercase();
            let address = plain_address(&tab.url).to_lowercase();
            let kind = if starts_a_word(&title, &needle) || address.starts_with(&needle) {
                TabMatch::Prefix
            } else if title.contains(&needle) || address.contains(&needle) {
                TabMatch::Contains
            } else {
                return None;
            };
            Some((tab, kind))
        })
        .collect();
    tab_hits.sort_by_key(|&(_, kind)| kind);

    let fresh = suggestions.text.trim() == query && !suggestions.matches.is_empty();
    if !fresh {
        let mut blocks = vec![Block::TopHit(top_hit(typed_row(query), false, this_tab))];
        blocks.extend(
            tab_hits
                .iter()
                .take(MAX_ROWS)
                .map(|(tab, _)| Block::Row(tab_row(tab))),
        );
        return Results { blocks };
    }

    let default = suggestions
        .matches
        .iter()
        .position(|found| found.default && found.kind != "answer")
        .or_else(|| {
            suggestions
                .matches
                .iter()
                .position(|found| found.kind != "answer")
        });
    let open_tab_for = |url: &str| tab_hits.iter().find(|(tab, _)| same_page(&tab.url, url));

    // Every page Chrome suggests, as a row; an open tab takes its page's
    // place, a little higher.
    let mut ranked: Vec<(i32, Row)> = Vec::new();
    let mut chips: Vec<Chip> = Vec::new();
    let mut top: Option<Row> = None;
    let mut card = None;
    for (index, found) in suggestions.matches.iter().enumerate() {
        if found.kind == "answer" {
            // Desktop Chromium sends "expression = result". A cached answer
            // can belong to a different expression than the current query.
            let (expression, value) = found.contents.rsplit_once('=').map_or(
                (query, found.contents.as_str()),
                |(expression, value)| {
                    (
                        if expression.trim().is_empty() {
                            query
                        } else {
                            expression.trim()
                        },
                        value,
                    )
                },
            );
            let value = value.trim();
            if !value.is_empty() && card.is_none() {
                let mut row = suggestion_row(found);
                row.title = value.to_owned();
                row.detail = expression.to_owned();
                row.pick = Pick::CopyAnswer(row.title.clone());
                card = Some(row);
            }
            continue;
        }
        let (relevance, row) = match open_tab_for(&found.url) {
            Some((tab, _)) => (found.relevance + TAB_BOOST, tab_row(tab)),
            None => (found.relevance, suggestion_row(found)),
        };
        if Some(index) == default {
            top = Some(row);
        } else if found.kind == "search" {
            chips.push(Chip {
                pick: Pick::Go(found.url.clone()),
                text: found.contents.clone(),
                fill: found.fill.clone(),
            });
        } else {
            ranked.push((relevance, row));
        }
    }
    for &(tab, kind) in &tab_hits {
        let listed = ranked
            .iter()
            .any(|(_, row)| row.pick == Pick::SwitchTo(tab.tab))
            || top
                .as_ref()
                .is_some_and(|row| row.pick == Pick::SwitchTo(tab.tab));
        if !listed {
            let relevance = match kind {
                TabMatch::Prefix => TAB_PREFIX_RELEVANCE,
                TabMatch::Contains => TAB_INSIDE_RELEVANCE,
            };
            ranked.push((relevance, tab_row(tab)));
        }
    }
    let mut top = top.unwrap_or_else(|| typed_row(query));
    // When Chrome's best is a search, a tab whose title or address starts
    // with the text is the better guess, as in the design: the search moves
    // to the chips.
    if top.kind == "Search"
        && let Some((tab, _)) = tab_hits.iter().find(|(_, kind)| *kind == TabMatch::Prefix)
    {
        if let Pick::Go(url) = &top.pick {
            chips.insert(
                0,
                Chip {
                    pick: Pick::Go(url.clone()),
                    text: top.title.clone(),
                    fill: top.fill.clone(),
                },
            );
        }
        ranked.retain(|(_, row)| row.pick != Pick::SwitchTo(tab.tab));
        top = tab_row(tab);
    }
    ranked.sort_by_key(|(relevance, _)| std::cmp::Reverse(*relevance));
    let mut rows: Vec<Row> = Vec::new();
    for (_, row) in ranked {
        let repeats = |other: &Row| {
            other.pick == row.pick
                || matches!((&other.lead, &row.lead),
                    (Lead::Page { url: a, .. }, Lead::Page { url: b, .. }) if same_page(a, b))
        };
        if rows.len() < MAX_ROWS && !repeats(&top) && !rows.iter().any(repeats) {
            rows.push(row);
        }
    }
    let mut blocks = Vec::new();
    if let Some(answer) = card {
        blocks.push(Block::Answer(answer));
        if top.kind == "Search"
            && let Pick::Go(url) = &top.pick
        {
            chips.insert(
                0,
                Chip {
                    pick: Pick::Go(url.clone()),
                    text: top.title,
                    fill: top.fill,
                },
            );
        } else {
            blocks.push(Block::Row(top));
        }
    } else {
        blocks.push(Block::TopHit(top_hit(top, completed, this_tab)));
    }
    let mut seen = Vec::new();
    chips.retain(|chip| {
        let text = chip.text.to_lowercase();
        let keep = !seen.contains(&text);
        seen.push(text);
        keep
    });
    chips.truncate(MAX_CHIPS);

    blocks.extend(rows.into_iter().map(Block::Row));
    if !chips.is_empty() {
        blocks.push(Block::Chips(chips));
    }
    Results { blocks }
}
