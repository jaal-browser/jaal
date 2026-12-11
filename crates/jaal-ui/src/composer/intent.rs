use super::{
    answers,
    bangs::{self, KeywordEngine},
    learning::Learning,
};
use crate::{
    bar_model::{self, Block, Command, Lead, MAX_ROWS, OpenTab, Pick, Results, Row, Run},
    icons,
    library_view::Section,
};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    History,
    Bookmark,
    Later,
    Favorite,
    Pinned,
    Journal,
    Download,
}

#[derive(Clone)]
pub(crate) struct Entry {
    source: Source,
    /// The words at the row's right end, such as "Closed 4:20 PM" or
    /// "Later · tomorrow"; the source's name when not set.
    label: Option<String>,
    title: String,
    url: String,
    title_key: String,
    address_key: String,
    site_key: String,
    pick: Pick,
    visits: u32,
    last_visit: i64,
}

impl Entry {
    pub fn new(
        source: Source,
        title: String,
        url: String,
        pick: Pick,
        visits: u32,
        last_visit: i64,
    ) -> Self {
        let address_key = bar_model::plain_address(&url).to_lowercase();
        let site_key = url::Url::parse(&url)
            .ok()
            .and_then(|url| {
                let host = url.host_str()?;
                let host = host.strip_prefix("www.").unwrap_or(host);
                Some(host.split('.').next()?.to_owned())
            })
            .unwrap_or_default();
        Self {
            source,
            label: None,
            title_key: title.to_lowercase(),
            address_key,
            site_key,
            title,
            url,
            pick,
            visits,
            last_visit,
        }
    }

    pub fn with_label(mut self, label: String) -> Self {
        self.label = Some(label);
        self
    }

    /// A Library task, rather than a page Chrome remembers or a favorite.
    pub fn is_task(&self) -> bool {
        matches!(self.pick, Pick::Reopen(_))
    }

    /// Kept by the Library, so it leads the Library row's counts.
    pub fn in_library(&self) -> bool {
        self.is_task() || self.source == Source::Download
    }

    pub fn source(&self) -> Source {
        self.source
    }

    /// Every typed word is in the title or the address, as the Library's
    /// own search matches.
    pub fn matches_words(&self, words: &[String]) -> bool {
        words
            .iter()
            .all(|word| self.title_key.contains(word) || self.address_key.contains(word))
    }

    fn row(&self) -> Row {
        let (kind, icon) = match self.source {
            Source::History => ("History", icons::CLOCK),
            Source::Bookmark => ("Bookmark", icons::BOOKMARK),
            Source::Later => ("Later", icons::CLOCK),
            Source::Favorite => ("Favorite", icons::BOOKMARK),
            Source::Pinned => ("Pinned", icons::BOOKMARK),
            Source::Journal => ("Closed", icons::CLOCK),
            // A file, never a page's favicon.
            Source::Download => ("Download", icons::FILE),
        };
        Row {
            pick: self.pick.clone(),
            lead: if self.url.is_empty() {
                Lead::Glyph(icon)
            } else {
                Lead::Page {
                    url: self.url.clone(),
                    tab: None,
                }
            },
            title: if self.title.is_empty() {
                bar_model::plain_address(&self.url).into()
            } else {
                self.title.clone()
            },
            detail: crate::shell::split_url(&self.url).0,
            kind: self.label.clone().unwrap_or_else(|| kind.into()),
            keys: "",
            fill: bar_model::plain_address(&self.url).into(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub pages: Vec<Entry>,
    pub engines: Vec<KeywordEngine>,
}

impl Catalog {
    /// Chrome's history, newest visit first: what the Library's History
    /// lists. Bookmarks are left out.
    pub fn visits(&self) -> Vec<crate::library_view::Visit> {
        let mut visits: Vec<_> = self
            .pages
            .iter()
            .filter(|page| page.source == Source::History && !page.url.is_empty())
            .filter_map(|page| {
                Some(crate::library_view::Visit {
                    url: page.url.clone(),
                    title: crate::library_view::visits::shown_title(&page.url, &page.title)?,
                    at: page.last_visit,
                })
            })
            .collect();
        visits.sort_by_key(|visit| std::cmp::Reverse(visit.at));
        visits
    }

    pub fn from_engine(json: &str) -> Result<Self, serde_json::Error> {
        #[derive(serde::Deserialize)]
        struct CatalogJson {
            pages: Vec<Page>,
            engines: Vec<KeywordEngine>,
        }
        #[derive(serde::Deserialize)]
        struct Page {
            url: String,
            title: String,
            kind: String,
            visits: u32,
            last_visit: f64,
        }
        let catalog: CatalogJson = serde_json::from_str(json)?;
        let pages = catalog
            .pages
            .into_iter()
            .map(|page| {
                Entry::new(
                    if page.kind == "bookmark" {
                        Source::Bookmark
                    } else {
                        Source::History
                    },
                    page.title,
                    page.url.clone(),
                    Pick::Go(page.url),
                    page.visits,
                    page.last_visit as i64,
                )
            })
            .collect();
        Ok(Self {
            pages,
            engines: catalog.engines,
        })
    }
}

pub(crate) struct Query<'a> {
    pub text: &'a str,
    pub tabs: &'a [OpenTab],
    pub close_targets: &'a [OpenTab],
    pub commands: &'a [Command],
    pub catalog: &'a Catalog,
    pub library: &'a [Entry],
    pub learning: &'a Learning,
    pub this_tab: bool,
    pub allow_ask: bool,
    pub now: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BangChip {
    pub text: String,
    pub site: String,
    pub url: String,
}

pub(crate) struct Ranked {
    pub results: Results,
    pub bang: Option<BangChip>,
    pub can_promote_chrome: bool,
}

// Exact tab matches, local answers and commands take precedence over typed routes.
const EXACT_TAB: i32 = 1_500;
const EXACT_URL: i32 = 1_400;
const COMMAND: i32 = 1_250;
const BANG: i32 = 1_600;
const ASK: i32 = 1_240;
const SEARCH: i32 = 500;

enum Hit<'a> {
    Row(Row),
    Tab(&'a OpenTab),
    Page(&'a Entry),
}

impl Hit<'_> {
    fn row(self) -> Row {
        match self {
            Self::Row(row) => row,
            Self::Tab(tab) => bar_model::tab_row(tab),
            Self::Page(page) => page.row(),
        }
    }

    fn in_library(&self) -> bool {
        matches!(self, Self::Page(page) if page.in_library())
    }

    fn url(&self) -> Option<&str> {
        match self {
            Self::Tab(tab) => Some(tab.url.as_str()),
            Self::Page(page) => Some(page.url.as_str()),
            Self::Row(Row {
                lead: Lead::Page { url, .. },
                ..
            }) => Some(url.as_str()),
            _ => None,
        }
        .filter(|url| !url.is_empty())
    }
}

fn offer<'a>(hits: &mut Vec<(i32, Hit<'a>)>, mut score: i32, hit: Hit<'a>) {
    if hits.len() == MAX_ROWS + 2 && hits.last().is_some_and(|(last, _)| *last >= score) {
        return;
    }
    if let Some(url) = hit.url()
        && let Some(at) = hits
            .iter()
            .position(|(_, old)| old.url().is_some_and(|old| bar_model::same_page(old, url)))
    {
        // One row per page, at the better of the two scores. An open tab
        // keeps it, so Enter switches to the tab instead of reopening a
        // copy; then a Library entry, with its own kind and pick.
        let rank = |hit: &Hit<'_>| match hit {
            Hit::Tab(_) => 2,
            hit if hit.in_library() => 1,
            _ => 0,
        };
        let (old_score, old_rank, new_rank) = (hits[at].0, rank(&hits[at].1), rank(&hit));
        if old_rank > new_rank {
            if old_score < score {
                let (_, old) = hits.remove(at);
                offer(hits, score, old);
            }
            return;
        }
        if old_rank < new_rank {
            score = score.max(hits.remove(at).0);
        } else if old_score >= score {
            return;
        } else {
            hits.remove(at);
        }
    }
    let at = hits.partition_point(|(old, _)| *old >= score);
    if at <= MAX_ROWS + 1 {
        if hits.len() == MAX_ROWS + 2 {
            hits.pop();
        }
        hits.insert(at, (score, hit));
    }
}

#[expect(clippy::too_many_lines, reason = "predates the slop gates")]
pub(crate) fn rank(input: Query<'_>) -> Ranked {
    let text = input.text.trim();
    if !input.allow_ask
        && let Some(filter) = text.strip_prefix('@')
    {
        let filter = filter.trim_start().to_lowercase();
        let blocks = input
            .tabs
            .iter()
            .filter(|tab| {
                tab.title.to_lowercase().contains(&filter)
                    || tab.url.to_lowercase().contains(&filter)
            })
            .take(MAX_ROWS)
            .map(|tab| Block::Row(bar_model::tab_row(tab)))
            .collect();
        return Ranked {
            results: Results { blocks },
            bang: None,
            can_promote_chrome: false,
        };
    }
    let needle = text.to_lowercase();
    let mut hits = Vec::with_capacity(MAX_ROWS + 2);
    let mut bang = None;
    let answer = answers::answer(text, &needle, input.now);
    let address = (answer.is_none() && !text.contains(char::is_whitespace))
        .then(|| jaal_shared::address_url(text))
        .flatten();
    let explicit_url = address.is_some();
    let has_scheme = text.contains("://");
    let can_complete_url = address
        .and_then(|address| url::Url::parse(&address).ok())
        .is_some_and(|url| {
            if !matches!(url.scheme(), "http" | "https")
                || text.ends_with('/')
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return false;
            }
            let partial_host = url.domain().is_some_and(|host| {
                (has_scheme && !host.contains('.') && host != "localhost")
                    || host.rsplit_once('.').is_some_and(|(_, label)| {
                        label.len() == 1 && label.as_bytes()[0].is_ascii_alphabetic()
                    })
            });
            partial_host || url.path() != "/"
        });
    let ask = input.allow_ask && !explicit_url && bar_model::is_question(text);
    let learned = input.learning.scores(&needle, input.now);
    let boost = |action: &str| {
        learned
            .iter()
            .find(|(name, _)| name == action)
            .map_or(0, |(_, score)| *score)
    };

    for tab in input.tabs {
        let url = bar_model::plain_address(&tab.url).to_lowercase();
        let title = tab.title.to_lowercase();
        let score = if url == needle || tab.url.eq_ignore_ascii_case(text) || title == needle {
            EXACT_TAB
        } else if url.starts_with(&needle) || title.starts_with(&needle) {
            900 + boost(&tab.url)
        } else if url.contains(&needle) || title.contains(&needle) {
            540 + boost(&tab.url)
        } else {
            continue;
        };
        offer(&mut hits, score, Hit::Tab(tab));
    }
    if let Some(site) = bangs::site_query(text, &input.catalog.engines) {
        if let Some(token) = site.bang {
            bang = Some(BangChip {
                text: token.into(),
                site: site.engine.name.into(),
                url: site.engine.home.into(),
            });
        }
        let label = if site.query.is_empty() {
            "Go"
        } else {
            "Search"
        };
        let url = site.url();
        offer(
            &mut hits,
            if site.bang.is_some() {
                BANG
            } else {
                COMMAND + 20
            },
            Hit::Row(Row {
                pick: Pick::Go(url.clone()),
                lead: Lead::Page { url, tab: None },
                title: if site.query.is_empty() {
                    site.engine.name.into()
                } else {
                    site.query
                },
                detail: format!(
                    "{} {}",
                    if label == "Go" { "Open" } else { "Search" },
                    site.engine.name
                ),
                kind: label.into(),
                keys: "",
                fill: String::new(),
            }),
        );
    }
    if let Some(value) = answer {
        offer(
            &mut hits,
            COMMAND + 10,
            Hit::Row(Row {
                pick: Pick::CopyAnswer(value.clone()),
                lead: Lead::Glyph(icons::SPARKLE),
                title: value,
                detail: text.to_owned(),
                kind: "Answer".into(),
                keys: "",
                fill: String::new(),
            }),
        );
    }
    for command in input.commands {
        let title = command.title.to_lowercase();
        let space = title
            .strip_prefix("switch to ")
            .filter(|_| matches!(command.run, Run::SwitchSpace(_)));
        let alias = command
            .words
            .split('|')
            .any(|alias| !alias.is_empty() && alias == needle);
        if title == needle
            || alias
            || space.is_some_and(|space| {
                needle == space || needle.strip_prefix("go to ") == Some(space)
            })
            || (matches!(command.run, Run::ClearToday) && needle == "clear today")
            || (matches!(
                command.run,
                Run::Menu(crate::menu::Action::MoveTabToSpace(..))
            ) && title
                .strip_prefix("move this tab to ")
                .is_some_and(|space| needle.strip_prefix("move this to ") == Some(space)))
        {
            offer(
                &mut hits,
                COMMAND,
                Hit::Row(Row {
                    pick: Pick::Run(command.run.clone()),
                    lead: Lead::Glyph(command.icon),
                    title: command.title.clone(),
                    detail: command.detail.clone(),
                    kind: if space.is_some() { "Space" } else { "Command" }.into(),
                    keys: command.keys,
                    fill: String::new(),
                }),
            );
        }
    }
    if let Some(row) = close_tabs(&needle, input.close_targets) {
        offer(&mut hits, COMMAND, Hit::Row(row));
    }
    if let Some(settings) = bar_model::for_setting(text)
        && let Some(Block::Row(mut row)) = settings.blocks.into_iter().next()
        && !hits
            .iter()
            .any(|(_, hit)| matches!(hit, Hit::Row(current) if current.pick == row.pick))
    {
        row.kind = "Command".into();
        let score = if crate::settings::is_settings_url(text) {
            EXACT_URL + 20
        } else {
            COMMAND - 1
        };
        offer(&mut hits, score, Hit::Row(row));
    }

    for page in input.library.iter().chain(&input.catalog.pages) {
        let exact = (!has_scheme && page.address_key == needle && !page.url.is_empty())
            || page.url.eq_ignore_ascii_case(text);
        let completes = can_complete_url
            && if has_scheme {
                starts_ascii(&page.url, text)
            } else {
                page.address_key.starts_with(&needle)
            };
        let score = if exact {
            EXACT_URL + 20
        } else if completes {
            // A known suffix can fill a partial URL right away. For a
            // path prefix this includes the whole authority and slash.
            EXACT_URL + 10
        } else if page.title_key == needle || page.site_key == needle {
            1_080
        } else if page.address_key.starts_with(&needle) || page.title_key.starts_with(&needle) {
            780
        } else if page.title_key.contains(&needle) || page.address_key.contains(&needle) {
            470
        } else if typo(&needle, &page.site_key) {
            670
        } else if boost(&page.url) > 0 {
            540
        } else {
            continue;
        };
        let days = input.now.saturating_sub(page.last_visit).max(0) / 86_400;
        let frequency = page.visits.max(1).ilog2() as i32 * 14;
        let recency = (45 - days).clamp(0, 45) as i32;
        let relevance = score + (frequency + recency).min(95) + boost(&page.url);
        offer(
            &mut hits,
            if score < EXACT_URL {
                relevance.min(1_230)
            } else {
                score
            },
            Hit::Page(page),
        );
    }
    // Useful even without a previous visit, and as a typo fallback. History
    // still decides which page of a known site to open.
    if !text.contains(char::is_whitespace) {
        const SITES: [&str; 4] = ["youtube", "github", "wikipedia", "reddit"];
        let exact = matches!(needle.as_str(), "yt" | "gh") || SITES.contains(&needle.as_str());
        let known = exact.then_some((needle.as_str(), 900)).or_else(|| {
            SITES.into_iter().find_map(|site| {
                if needle.len() >= 2 && site.starts_with(&needle) {
                    Some((site, 430))
                } else if typo(&needle, site) {
                    Some((site, 575))
                } else {
                    None
                }
            })
        });
        if let Some((site, score)) = known
            && let Some(engine) = bangs::target(site, &input.catalog.engines)
        {
            offer(
                &mut hits,
                score + boost(engine.home),
                Hit::Row(Row {
                    pick: Pick::Go(engine.home.into()),
                    lead: Lead::Page {
                        url: engine.home.into(),
                        tab: None,
                    },
                    title: engine.name.into(),
                    detail: format!("Open {}", engine.name),
                    kind: "Go".into(),
                    keys: "",
                    fill: bar_model::plain_address(engine.home).into(),
                }),
            );
        }
    }

    let mut typed = bar_model::typed_row(text);
    if !explicit_url {
        typed.pick = Pick::Search(text.into());
        typed.kind = "Search".into();
        typed.lead = Lead::Glyph(icons::SEARCH);
    }
    offer(
        &mut hits,
        if explicit_url {
            EXACT_URL
        } else {
            SEARCH + boost("search")
        },
        Hit::Row(bar_model::top_hit(typed, false, input.this_tab)),
    );
    if input.allow_ask {
        offer(
            &mut hits,
            if ask && bang.is_none() {
                ASK
            } else {
                450 + boost("ask")
            },
            Hit::Row(bar_model::ask_row(text, text, "")),
        );
    }
    let can_promote_chrome = hits[0].0 <= SEARCH || (hits[0].0 == EXACT_URL && bang.is_none());
    let library = library_row(text, &hits, input.library);
    // At most three Library rows under the top hit, so the web still shows.
    let mut from_library = 0;
    let hits: Vec<_> = hits
        .into_iter()
        .enumerate()
        .filter(|(i, (_, hit))| {
            if *i == 0 || !hit.in_library() {
                return true;
            }
            from_library += 1;
            from_library <= MAX_LIBRARY_ROWS
        })
        .map(|(_, hit)| hit)
        .collect();
    let mut blocks = Vec::with_capacity(hits.len() + 1);
    for (i, (_, hit)) in hits.into_iter().enumerate() {
        let mut row = hit.row();
        if i == 0 {
            if has_scheme
                && let Lead::Page { url, .. } = &row.lead
                && starts_ascii(url, text)
            {
                row.fill.clone_from(url);
            }
            if matches!(row.pick, Pick::SwitchTo(_)) {
                row = bar_model::top_hit(row, false, input.this_tab);
            }
            blocks.push(if row.kind == "Answer" {
                Block::Answer(row)
            } else {
                Block::TopHit(row)
            });
        } else {
            blocks.push(Block::Row(row));
        }
    }
    blocks.extend(library.map(Block::Library));
    Ranked {
        results: Results { blocks },
        bang,
        can_promote_chrome,
    }
}

pub(crate) const MAX_LIBRARY_ROWS: usize = 3;

/// The last row once two characters are typed and the Library holds a
/// match: `Search the Library for "rust"`, with what each section would
/// list, opening at the section of the best-ranked Library match.
fn library_row(text: &str, hits: &[(i32, Hit<'_>)], library: &[Entry]) -> Option<Row> {
    if text.chars().count() < 2 {
        return None;
    }
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    // Closed and archived tasks list in Archive; the Library's History is Chrome's.
    let (mut archive, mut later, mut downloads) = (0, 0, 0);
    for entry in library.iter().filter(|entry| entry.in_library()) {
        if !entry.matches_words(&words) {
            continue;
        }
        match entry.source() {
            Source::Download => downloads += 1,
            Source::Later => later += 1,
            _ => archive += 1,
        }
    }
    if archive + later + downloads == 0 {
        return None;
    }
    let best = hits.iter().find_map(|(_, hit)| match hit {
        Hit::Page(page) if page.in_library() => Some(page.source()),
        _ => None,
    });
    let section = match best {
        Some(Source::Later) => Section::Later,
        Some(Source::Download) => Section::Downloads,
        Some(_) => Section::Archive,
        None if archive > 0 => Section::Archive,
        None if later > 0 => Section::Later,
        None => Section::Downloads,
    };
    let counts: Vec<String> = [
        (archive, "Archive"),
        (later, "Later"),
        (downloads, "Downloads"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, name)| format!("{count} in {name}"))
    .collect();
    Some(Row {
        pick: Pick::OpenLibrary(section, text.to_owned()),
        lead: Lead::Glyph(icons::LIBRARY),
        title: format!("Search the Library for \u{201c}{text}\u{201d}"),
        detail: counts.join(" \u{b7} "),
        kind: String::new(),
        keys: "Ctrl Shift Enter",
        fill: String::new(),
    })
}

fn starts_ascii(full: &str, prefix: &str) -> bool {
    full.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

pub(crate) fn suffix<'a>(text: &str, full: &'a str) -> Option<&'a str> {
    let prefix = full.get(..text.len())?;
    (prefix.eq_ignore_ascii_case(text) || prefix.to_lowercase() == text.to_lowercase())
        .then(|| &full[text.len()..])
}

pub(crate) fn close_tabs(needle: &str, tabs: &[OpenTab]) -> Option<Row> {
    let host = needle.strip_prefix("close tabs from ")?.trim();
    let address = url::Url::parse(&format!("https://{host}")).ok()?;
    if !host.contains('.')
        || !address.username().is_empty()
        || address.password().is_some()
        || address.path() != "/"
        || address.query().is_some()
        || address.fragment().is_some()
    {
        return None;
    }
    let host = address.host_str()?.trim_start_matches("www.");
    let tabs: Vec<_> = tabs
        .iter()
        .filter(|tab| matches_domain(&tab.url, host))
        .map(|tab| tab.tab)
        .collect();
    let count = tabs.len();
    (count > 0).then(|| Row {
        pick: Pick::Run(Run::CloseTabs {
            host: host.into(),
            tabs,
        }),
        lead: Lead::Glyph(icons::CLOSE),
        title: format!(
            "Close {count} {} from {host}",
            if count == 1 { "tab" } else { "tabs" }
        ),
        detail: "Press Enter to close".into(),
        kind: "Command".into(),
        keys: "",
        fill: String::new(),
    })
}

pub(crate) fn matches_domain(url: &str, host: &str) -> bool {
    url::Url::parse(url).ok().is_some_and(|url| {
        url.host_str().is_some_and(|name| {
            name == host
                || name
                    .strip_suffix(host)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
    })
}

/// One insertion, deletion, substitution, or adjacent transposition in a
/// short site name. Check bytes only for ASCII, since this is a fallback.
fn typo(typed: &str, site: &str) -> bool {
    if typed.len() < 5
        || site.len().abs_diff(typed.len()) > 1
        || !site.is_ascii()
        || !typed.is_ascii()
        || !typed.bytes().all(|b| b.is_ascii_alphabetic())
    {
        return false;
    }
    let (a, b) = if typed.len() <= site.len() {
        (typed, site)
    } else {
        (site, typed)
    };
    let Some(at) = a.bytes().zip(b.bytes()).position(|(a, b)| a != b) else {
        return a.len() != b.len();
    };
    if a.len() != b.len() {
        return a[at..] == b[at + 1..];
    }
    a[at + 1..] == b[at + 1..]
        || (a.as_bytes().get(at + 1) == b.as_bytes().get(at)
            && a.as_bytes().get(at) == b.as_bytes().get(at + 1)
            && a[at + 2..] == b[at + 2..])
}

pub(crate) fn learning_action(pick: &Pick, kind: &str, tabs: &[OpenTab]) -> Option<String> {
    match pick {
        Pick::Ask(_) => Some("ask".into()),
        Pick::Search(_) => Some("search".into()),
        Pick::Go(_) if kind == "Search" => Some("search".into()),
        Pick::Go(url) | Pick::OpenSite(_, url) => jaal_shared::address_url(url),
        Pick::SwitchTo(tab) => tabs
            .iter()
            .find(|open| open.tab == *tab)
            .map(|open| open.url.clone()),
        _ => None,
    }
}
