//! What the peek lists, apart from how it draws it: its panes, the rows the
//! keyboard moves through, search across the whole Library, and today's
//! Rewind as stretches of work.

use crate::icons;
use crate::library::{Library, Task};
use crate::library_view::{Section, Visit};
use crate::rewind::DayVisit;
use crate::sidebar::Id;
use jaal_engine::{Download, DownloadState};

/// How many of each the Recent pane shows.
pub const RECENT_DOWNLOADS: usize = 4;
pub const RECENT_LATER: usize = 2;
pub const RECENT_CLOSED: usize = 2;
/// How many matches each group of a search shows.
pub const SEARCH_GROUP: usize = 3;
/// A pane lists at most this many rows; the Library has the rest.
pub const PANE_ROWS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Recent,
    History,
    Archive,
    Rewind,
    Later,
    Downloads,
}

impl Pane {
    pub const ALL: [Pane; 6] = [
        Pane::Recent,
        Pane::History,
        Pane::Archive,
        Pane::Rewind,
        Pane::Later,
        Pane::Downloads,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Pane::Recent => "Recent",
            Pane::History => "History",
            Pane::Archive => "Archive",
            Pane::Rewind => "Rewind",
            Pane::Later => "Later",
            Pane::Downloads => "Downloads",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Pane::Recent => icons::RECENT,
            Pane::History => icons::CLOCK,
            Pane::Archive => icons::ARCHIVE,
            Pane::Rewind => icons::REWIND,
            Pane::Later => icons::CALENDAR,
            Pane::Downloads => icons::DOWNLOAD,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Pane::Recent => "peek-recent",
            Pane::History => "peek-history",
            Pane::Archive => "peek-archive",
            Pane::Rewind => "peek-rewind",
            Pane::Later => "peek-later",
            Pane::Downloads => "peek-downloads",
        }
    }

    /// The Library section that "Open Library" grows this pane into.
    pub fn section(self) -> Section {
        match self {
            Pane::Recent | Pane::History => Section::History,
            Pane::Archive => Section::Archive,
            Pane::Rewind => Section::Rewind,
            Pane::Later => Section::Later,
            Pane::Downloads => Section::Downloads,
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Pane::Recent => "Search the Library",
            Pane::History => "Search history",
            Pane::Archive => "Search the archive",
            Pane::Rewind => "Search anything you saw",
            Pane::Later => "Search Later",
            Pane::Downloads => "Search downloads",
        }
    }
}

/// A row the keyboard can land on.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Download(u32),
    /// A tab in Archive or Later: Enter brings it back.
    Task(Id),
    /// A page from History or Rewind: Enter opens it in a new tab.
    Page(String),
    /// A stretch of today's Rewind, by its first visit.
    Stretch(i64),
}

/// A titled group of a search's matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Archive,
    Later,
    Rewind,
    History,
    Downloads,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Archive => "Archive",
            Group::Later => "Later",
            Group::Rewind => "Rewind",
            Group::History => "History",
            Group::Downloads => "Downloads",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Group::Archive => Pane::Archive.icon(),
            Group::Later => Pane::Later.icon(),
            Group::Rewind => Pane::Rewind.icon(),
            Group::History => Pane::History.icon(),
            Group::Downloads => Pane::Downloads.icon(),
        }
    }
}

/// True when every word of `query` is somewhere in one of `texts`, in any
/// case.
pub fn matches<'a>(query: &str, texts: impl IntoIterator<Item = &'a str>) -> bool {
    let text = texts
        .into_iter()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

/// Archive as the peek lists it: tabs that left, newest first. Tabs put off
/// to Later are in Later.
pub fn archive(library: &Library) -> Vec<&Task> {
    library
        .archived()
        .into_iter()
        .filter(|task| task.later.is_none())
        .collect()
}

/// Downloads newest first. Older engines don't say when one started; their
/// list is already newest first.
pub fn downloads_by_age(downloads: &[Download]) -> Vec<&Download> {
    let mut sorted: Vec<&Download> = downloads.iter().collect();
    sorted.sort_by(|a, b| b.started.total_cmp(&a.started));
    sorted
}

fn task_matches(task: &Task, query: &str) -> bool {
    matches(
        query,
        std::iter::once(task.title.as_str()).chain(
            task.pages
                .iter()
                .flat_map(|page| [page.title.as_str(), page.url.as_str()]),
        ),
    )
}

fn visit_matches(visit: &Visit, query: &str) -> bool {
    matches(query, [visit.title.as_str(), visit.url.as_str()])
}

/// Adds a visit a Rewind search found to its pages, best first, until there
/// are [`SEARCH_GROUP`]. A page is there once, however often it was read and
/// whichever of its headings the visit was at. The title tells those from
/// the pages of an app that keeps its address after the #.
pub fn add_page(pages: &mut Vec<(String, String)>, url: String, title: String) {
    let page = |url: &str| url.split('#').next().map(str::to_owned);
    let seen = pages
        .iter()
        .any(|(other, name)| *name == title && page(other) == page(&url));
    if !seen && pages.len() < SEARCH_GROUP {
        pages.push((url, title));
    }
}

/// The block that holds row `selected`, when each block holds `rows`.
pub fn block_of(selected: usize, rows: impl IntoIterator<Item = usize>) -> Option<usize> {
    let mut end = 0;
    rows.into_iter().position(|count| {
        end += count;
        selected < end
    })
}

/// The rows a pane lists, with `query` narrowing them. Recent lists
/// nothing here: it is sections, and searching from it is [`search`].
/// `rewind` is the Rewind store's matches for the query, which the Rewind
/// pane lists under today's stretches.
pub fn pane_items(
    pane: Pane,
    library: &Library,
    downloads: &[Download],
    history: &[Visit],
    stretches: &[Stretch],
    rewind: &[String],
    query: &str,
) -> Vec<Item> {
    let items: Vec<Item> = match pane {
        Pane::Recent => Vec::new(),
        Pane::History => history
            .iter()
            .filter(|visit| visit_matches(visit, query))
            .map(|visit| Item::Page(visit.url.clone()))
            .collect(),
        Pane::Archive => archive(library)
            .into_iter()
            .filter(|task| task_matches(task, query))
            .map(|task| Item::Task(task.id))
            .collect(),
        Pane::Later => library
            .waiting()
            .into_iter()
            .filter(|task| task_matches(task, query))
            .map(|task| Item::Task(task.id))
            .collect(),
        Pane::Downloads => downloads_by_age(downloads)
            .into_iter()
            .filter(|download| matches(query, [download.name.as_str(), download.host.as_str()]))
            .map(|download| Item::Download(download.id))
            .collect(),
        Pane::Rewind => stretches
            .iter()
            .rev()
            .filter(|stretch| matches(query, [stretch.title.as_str()]))
            .map(|stretch| Item::Stretch(stretch.key))
            .chain(rewind.iter().map(|url| Item::Page(url.clone())))
            .collect(),
    };
    items.into_iter().take(PANE_ROWS).collect()
}

/// The rows of the Recent pane, top to bottom.
pub fn recent_items(library: &Library, downloads: &[Download], stretches: &[Stretch]) -> Vec<Item> {
    let files = downloads_by_age(downloads)
        .into_iter()
        .take(RECENT_DOWNLOADS)
        .map(|download| Item::Download(download.id));
    let later = library
        .waiting()
        .into_iter()
        .take(RECENT_LATER)
        .map(|task| Item::Task(task.id));
    let closed = archive(library)
        .into_iter()
        .take(RECENT_CLOSED)
        .map(|task| Item::Task(task.id));
    let rewind = stretches.last().map(|stretch| Item::Stretch(stretch.key));
    files.chain(later).chain(closed).chain(rewind).collect()
}

/// A search from Recent: the matches in each part of the Library, the
/// groups people reach for first on top. `rewind` is the Rewind store's
/// own matches, which only the shell can read.
pub fn search(
    library: &Library,
    downloads: &[Download],
    history: &[Visit],
    rewind: &[String],
    query: &str,
) -> Vec<(Group, Vec<Item>)> {
    let tasks = |list: Vec<&Task>| -> Vec<Item> {
        list.into_iter()
            .filter(|task| task_matches(task, query))
            .take(SEARCH_GROUP)
            .map(|task| Item::Task(task.id))
            .collect()
    };
    // Rewind recorded most pages that are also in history; each shows
    // once, under Rewind, which found it by what was on it.
    let history = history
        .iter()
        .filter(|visit| visit_matches(visit, query) && !rewind.contains(&visit.url))
        .take(SEARCH_GROUP + 1)
        .map(|visit| Item::Page(visit.url.clone()))
        .collect();
    let downloads = downloads_by_age(downloads)
        .into_iter()
        .filter(|download| matches(query, [download.name.as_str()]))
        .take(SEARCH_GROUP)
        .map(|download| Item::Download(download.id))
        .collect();
    let rewind = rewind
        .iter()
        .take(SEARCH_GROUP)
        .map(|url| Item::Page(url.clone()))
        .collect();
    [
        (Group::Archive, tasks(archive(library))),
        (Group::Later, tasks(library.waiting())),
        (Group::Rewind, rewind),
        (Group::History, history),
        (Group::Downloads, downloads),
    ]
    .into_iter()
    .filter(|(_, items)| !items.is_empty())
    .collect()
}

/// Where the Downloads pane's "Earlier" starts, in its rows: the first
/// download that started before `today_start`. `None` when the list is all
/// one day, or when a start is unknown, as from engines before Dec 2026.
pub fn earlier_from(items: &[Item], downloads: &[Download], today_start: i64) -> Option<usize> {
    let started = |item: &Item| match item {
        Item::Download(id) => downloads
            .iter()
            .find(|download| download.id == *id)
            .map(|download| download.started),
        _ => None,
    };
    let starts: Vec<f64> = items.iter().map(started).collect::<Option<_>>()?;
    if starts.iter().any(|started| *started <= 0.) {
        return None;
    }
    let first = starts
        .iter()
        .position(|started| *started < today_start as f64)?;
    (first > 0).then_some(first)
}

/// Whether a finished download is recent enough to wear the new dot.
/// Engines don't send when a download finished, so this counts from when
/// it started.
pub fn is_new(download: &Download, now: i64) -> bool {
    const NEW_FOR: f64 = 10. * 60.;
    download.state == DownloadState::Complete
        && download.started > 0.
        && (now as f64 - download.started) < NEW_FOR
}

// Rewind ---------------------------------------------------------------------

/// Visits with no gap longer than this are one stretch.
const GAP_MS: i64 = 10 * 60 * 1_000;
const HOUR_MS: i64 = 60 * 60 * 1_000;
/// The strip always shows at least 8 AM to 8 PM.
const EARLIEST: i64 = 8 * HOUR_MS;
const LATEST: i64 = 20 * HOUR_MS;
/// Favicons a stretch shows on the strip, at most.
const STRETCH_SITES: usize = 3;

/// A run of work on today's strip. Times are Unix milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    /// Its first visit's id.
    pub key: i64,
    pub start: i64,
    pub end: i64,
    /// One page per site, the site with the most active time first.
    pub urls: Vec<String>,
    /// The page with the most active time.
    pub title: String,
    pub url: String,
    pub active_ms: i64,
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// Today's visits, in the order they started, as stretches of work.
pub fn stretches(visits: &[DayVisit]) -> Vec<Stretch> {
    let mut runs: Vec<Vec<&DayVisit>> = Vec::new();
    for visit in visits {
        match runs.last_mut() {
            Some(run)
                if run
                    .iter()
                    .map(|visit| visit.end)
                    .max()
                    .is_some_and(|end| visit.start - end <= GAP_MS) =>
            {
                run.push(visit);
            }
            _ => runs.push(vec![visit]),
        }
    }
    runs.into_iter()
        .filter_map(|run| {
            let first = run.first()?;
            let mut by_site: Vec<(&str, &DayVisit, i64)> = Vec::new();
            for visit in &run {
                match by_site
                    .iter_mut()
                    .find(|(site, _, _)| *site == host(&visit.url))
                {
                    Some((_, top, active)) => {
                        *active += visit.active_ms;
                        if visit.active_ms > top.active_ms {
                            *top = visit;
                        }
                    }
                    None => by_site.push((host(&visit.url), visit, visit.active_ms)),
                }
            }
            by_site.sort_by_key(|(_, _, active)| std::cmp::Reverse(*active));
            let top = run.iter().max_by_key(|visit| visit.active_ms)?;
            Some(Stretch {
                key: first.id,
                start: first.start,
                end: run.iter().map(|visit| visit.end).max()?,
                urls: by_site
                    .iter()
                    .take(STRETCH_SITES)
                    .map(|(_, visit, _)| visit.url.clone())
                    .collect(),
                title: if top.title.is_empty() {
                    host(&top.url).to_string()
                } else {
                    top.title.clone()
                },
                url: top.url.clone(),
                active_ms: run.iter().map(|visit| visit.active_ms).sum(),
            })
        })
        .collect()
}

/// The hours the strip covers, from local midnight `day_start`: the first
/// stretch to an hour past now, rounded out to whole hours and never less
/// than 8 AM to 8 PM.
pub fn strip_hours(day_start: i64, stretches: &[Stretch], now: i64) -> (i64, i64) {
    let local = |at: i64| at - day_start;
    let first = stretches
        .first()
        .map_or(EARLIEST, |stretch| local(stretch.start));
    let last = stretches
        .iter()
        .map(|stretch| local(stretch.end))
        .max()
        .unwrap_or(LATEST)
        .max(local(now) + HOUR_MS);
    let from = first.min(EARLIEST).div_euclid(HOUR_MS) * HOUR_MS;
    let to = (last.max(LATEST) + HOUR_MS - 1).div_euclid(HOUR_MS) * HOUR_MS;
    (day_start + from.max(0), day_start + to.min(24 * HOUR_MS))
}

/// "6 h 40 min", "25 min".
pub fn duration(ms: i64) -> String {
    let minutes = ms / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

#[cfg(test)]
mod tests;
