//! Rewind's days as the page reads them: visits, the stretches they make,
//! the moment under the playhead, and the hours and words the timeline
//! shows. Nothing here draws, so it is tested without a window.
//!
//! Times are Unix milliseconds. `offset` is how far local time is ahead of
//! UTC, in seconds, as `library::local_offset` gives it.

use std::ops::Range;

use crate::library;

pub const MINUTE: i64 = 60_000;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;
/// A gap longer than this between one visit's end and the next one's start
/// ends a stretch (the A7b spec, "Stretches and their names").
const STRETCH_GAP: i64 = 10 * MINUTE;
/// The track never covers less than 8 AM to 8 PM.
const EARLIEST_LAST_HOUR: i64 = 20;
const LATEST_FIRST_HOUR: i64 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub started: i64,
    pub ended: i64,
    pub active_ms: i64,
    pub scroll: (i32, i32),
    /// The space as the store keeps it: its name until the store keeps a
    /// stable id (A7c).
    pub space: Option<String>,
    /// A key that stays the same while a tab navigates, once the store
    /// records it (A7c). Without it a moment can't follow a tab that moved
    /// on after its checkpoint.
    pub tab: Option<i64>,
}

impl Visit {
    pub fn host(&self) -> String {
        crate::shell::split_url(&self.url).0
    }

    pub fn label(&self) -> String {
        crate::shell::tab_label(&self.title, &self.url)
    }
}

/// The tabs open at one time: the sidebar's order, by each tab's visit then.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    pub at: i64,
    pub tabs: Vec<Visit>,
    /// Threads open in Today then, by title. The store has no column for
    /// them yet, so only the fixture lists any.
    pub threads: Vec<String>,
}

/// A stretch's name and one line about it, from the small model (A7c).
#[derive(Clone, Debug, PartialEq)]
pub struct AiName {
    /// The first visit of the stretch it names.
    pub visit: i64,
    pub name: String,
    pub recap: String,
}

/// One local day's records, or a week's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub start: i64,
    pub end: i64,
    /// By start.
    pub visits: Vec<Visit>,
    /// By time; the first may be from before `start`, the tabs then.
    pub checkpoints: Vec<Checkpoint>,
    /// When recording was paused, as start and end.
    pub pauses: Vec<(i64, i64)>,
    pub names: Vec<AiName>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    pub visits: Range<usize>,
    pub start: i64,
    pub end: i64,
    pub space: Option<String>,
    /// The search that started it, in quotes, or the page with the most
    /// active time.
    pub rule_name: String,
    pub from_search: bool,
    pub ai: Option<(String, String)>,
    /// One page a site, the site with the most active time first.
    pub sites: Vec<String>,
}

impl Stretch {
    pub fn name(&self, ai_on: bool) -> &str {
        match &self.ai {
            Some((name, _)) if ai_on => name,
            _ => &self.rule_name,
        }
    }

    pub fn recap(&self, ai_on: bool) -> Option<&str> {
        self.ai
            .as_ref()
            .filter(|_| ai_on)
            .map(|(_, recap)| recap.as_str())
    }

    pub fn pages(&self) -> usize {
        self.visits.len()
    }

    pub fn contains(&self, at: i64) -> bool {
        self.start <= at && at < self.end
    }
}

/// Runs of visits in one space with no gap over ten minutes.
pub fn stretches(day: &Day) -> Vec<Stretch> {
    let mut out = Vec::new();
    let mut first = 0;
    for index in 1..=day.visits.len() {
        let breaks = day.visits.get(index).is_none_or(|next| {
            let previous = &day.visits[index - 1];
            next.space != previous.space || next.started - previous.ended > STRETCH_GAP
        });
        if breaks && index > first {
            out.push(stretch(day, first..index));
            first = index;
        }
    }
    out
}

fn stretch(day: &Day, range: Range<usize>) -> Stretch {
    let visits = &day.visits[range.clone()];
    let search = visits
        .iter()
        .find_map(|visit| library::search_query(&visit.url));
    let rule_name = match &search {
        Some(query) => format!("“{query}”"),
        None => visits
            .iter()
            .filter(|visit| library::search_query(&visit.url).is_none())
            .max_by_key(|visit| visit.active_ms)
            .map_or_else(String::new, Visit::label),
    };
    let mut by_site: Vec<(String, String, i64)> = Vec::new();
    for visit in visits {
        let host = visit.host();
        match by_site.iter_mut().find(|(site, ..)| *site == host) {
            Some((_, _, time)) => *time += visit.active_ms,
            None => by_site.push((host, visit.url.clone(), visit.active_ms)),
        }
    }
    by_site.sort_by_key(|(_, _, time)| std::cmp::Reverse(*time));
    let first_id = visits.first().map(|visit| visit.id);
    Stretch {
        start: visits.first().map_or(0, |visit| visit.started),
        end: visits.iter().map(|visit| visit.ended).max().unwrap_or(0),
        space: visits.first().and_then(|visit| visit.space.clone()),
        from_search: search.is_some(),
        rule_name,
        ai: day
            .names
            .iter()
            .find(|name| Some(name.visit) == first_id)
            .map(|name| (name.name.clone(), name.recap.clone())),
        sites: by_site.into_iter().map(|(_, url, _)| url).collect(),
        visits: range,
    }
}

/// What the playhead shows: the page in front, the tabs open in its space
/// then, in sidebar order, and the threads beside them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    /// Into `Day::visits`.
    pub front: Option<usize>,
    pub tabs: Vec<Visit>,
    pub threads: Vec<String>,
}

impl Moment {
    /// The row of the page in front, among the tabs.
    pub fn front_row(&self, day: &Day) -> Option<usize> {
        let front = &day.visits[self.front?];
        self.tabs.iter().position(|tab| tab.id == front.id)
    }
}

pub fn moment(day: &Day, at: i64) -> Moment {
    let front = day.visits.iter().rposition(|visit| visit.started <= at);
    let Some(front_index) = front else {
        return Moment::default();
    };
    let front_visit = &day.visits[front_index];
    let checkpoint = day.checkpoints.iter().rev().find(|point| point.at <= at);
    let mut tabs: Vec<Visit> = checkpoint.map(|point| point.tabs.clone()).unwrap_or_default();
    // Each tab moves on to its latest page; a tab opened since the
    // checkpoint joins at the top, where new tabs open in Today.
    let since = checkpoint.map_or(i64::MIN, |point| point.at);
    for visit in day
        .visits
        .iter()
        .filter(|visit| visit.started > since && visit.started <= at)
    {
        let Some(key) = visit.tab else { continue };
        match tabs.iter().position(|tab| tab.tab == Some(key)) {
            Some(row) => tabs[row] = visit.clone(),
            None => tabs.insert(0, visit.clone()),
        }
    }
    // Without tab keys the page in front still shows, at the top.
    if !tabs.iter().any(|tab| tab.id == front_visit.id) {
        tabs.insert(0, front_visit.clone());
    }
    tabs.retain(|tab| tab.space == front_visit.space);
    Moment {
        front: Some(front_index),
        tabs,
        threads: checkpoint.map(|point| point.threads.clone()).unwrap_or_default(),
    }
}

/// The start of the next (`step` 1) or previous (-1) visit from `at`.
pub fn step_visit(day: &Day, at: i64, step: i32) -> Option<i64> {
    let mut starts = day.visits.iter().map(|visit| visit.started);
    if step > 0 {
        starts.find(|start| *start > at)
    } else {
        starts.rfind(|start| *start < at)
    }
}

pub fn step_stretch(stretches: &[Stretch], at: i64, step: i32) -> Option<i64> {
    let mut starts = stretches.iter().map(|stretch| stretch.start);
    if step > 0 {
        starts.find(|start| *start > at)
    } else {
        starts.rfind(|start| *start < at)
    }
}

/// `at`, or the visit start nearest it within `within` ms.
pub fn snap(day: &Day, at: i64, within: i64) -> i64 {
    day.visits
        .iter()
        .map(|visit| visit.started)
        .min_by_key(|start| (start - at).abs())
        .filter(|start| (start - at).abs() <= within)
        .unwrap_or(at)
}

// Days and hours ----------------------------------------------------------

/// The local day `at` falls on, counted from 1970-01-01.
pub fn day_of(at: i64, offset: i64) -> i64 {
    (at.div_euclid(1000) + offset).div_euclid(86_400)
}

/// When local day `day` starts, in Unix ms.
pub fn day_start(day: i64, offset: i64) -> i64 {
    (day * 86_400 - offset) * 1000
}

/// The hours a track covers, as hours of the local day: from the first
/// visit's hour to the last one's rounded up, never less than 8 AM to 8 PM,
/// and on today to at least an hour past now.
pub fn hour_range(days: &[&Day], now: i64) -> (i64, i64) {
    let (mut first, mut last) = (LATEST_FIRST_HOUR, EARLIEST_LAST_HOUR);
    for day in days {
        for visit in &day.visits {
            first = first.min((visit.started - day.start).div_euclid(HOUR));
            last = last.max((visit.ended - day.start + HOUR - 1).div_euclid(HOUR));
        }
        if (day.start..day.end).contains(&now) {
            last = last.max((now - day.start + 2 * HOUR - 1).div_euclid(HOUR));
        }
    }
    (first.clamp(0, 23), last.clamp(1, 24))
}

/// Where `at` sits on a track `width` wide that covers hours `range` of
/// the day starting at `start`.
pub fn x_of(at: i64, start: i64, range: (i64, i64), width: f32) -> f32 {
    let from = start + range.0 * HOUR;
    let span = ((range.1 - range.0) * HOUR) as f32;
    ((at - from) as f32 / span * width).clamp(0., width)
}

/// The time at `x` on such a track.
pub fn at_x(x: f32, start: i64, range: (i64, i64), width: f32) -> i64 {
    let span = ((range.1 - range.0) * HOUR) as f32;
    start + range.0 * HOUR + ((x / width).clamp(0., 1.) * span) as i64
}

/// The hour labels under a track: every 2 hours when an hour is under 90
/// wide, every hour above that, none closer than 16 to either end.
pub fn hour_labels(range: (i64, i64), width: f32) -> Vec<(f32, String)> {
    let hours = (range.1 - range.0).max(1);
    let each = width / hours as f32;
    let step = if each > 90. { 1 } else { 2 };
    (range.0..=range.1)
        .step_by(step)
        .filter_map(|hour| {
            let x = (hour - range.0) as f32 * each;
            (x >= 16. && x <= width - 16.).then(|| (x, hour_label(hour)))
        })
        .collect()
}

fn hour_label(hour: i64) -> String {
    let shown = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{shown} {}", if hour % 24 < 12 { "AM" } else { "PM" })
}

/// How many favicons fit in a block `width` wide with `sites` sites, and
/// whether its name fits after them: up to three icons, then the name when
/// 88 or more is left for it.
pub fn block_contents(width: f32, sites: usize, named: bool) -> (usize, bool) {
    let shown = sites.min(3);
    let room = width - 16. - shown as f32 * 16. - shown.saturating_sub(1) as f32 * 6.;
    if named && shown > 0 && room - 8. >= 88. {
        return (shown, true);
    }
    let fit = ((width - 16. + 6.) / 22.).floor().max(0.) as usize;
    (sites.min(fit), false)
}

// Words ---------------------------------------------------------------------

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn weekday(day: i64) -> &'static str {
    WEEKDAYS[(day + 4).rem_euclid(7) as usize]
}

fn month_day(day: i64) -> (u32, &'static str) {
    let (_, month, date) = library::civil_from_days(day);
    (date, MONTHS[month as usize - 1])
}

/// "Tuesday, Dec 8", or "Today, Dec 9".
pub fn day_title(day: i64, today: i64) -> String {
    let (date, month) = month_day(day);
    let name = if day == today { "Today" } else { weekday(day) };
    format!("{name}, {month} {date}")
}

/// "Tue, Dec 8", or "Today": a week lane's label.
pub fn lane_title(day: i64, today: i64) -> String {
    if day == today {
        return "Today".into();
    }
    let (date, month) = month_day(day);
    format!("{}, {month} {date}", &weekday(day)[..3])
}

/// "Tuesday, Dec 8", or "Today": the moment's day. It names the day, so a
/// past one never reads "Today".
pub fn moment_day(day: i64, today: i64) -> String {
    if day == today {
        return "Today".into();
    }
    let (date, month) = month_day(day);
    format!("{}, {month} {date}", weekday(day))
}

/// "Dec 3 – 9", or "Nov 30 – Dec 6" across months.
pub fn week_title(first: i64, last: i64) -> String {
    let ((from, from_month), (to, to_month)) = (month_day(first), month_day(last));
    if from_month == to_month {
        format!("{from_month} {from} – {to}")
    } else {
        format!("{from_month} {from} – {to_month} {to}")
    }
}

/// "1 h 12 min", "12 min".
pub fn duration(ms: i64) -> String {
    let minutes = (ms + MINUTE / 2) / MINUTE;
    if minutes >= 60 {
        format!("{} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

pub fn clock(at: i64, offset: i64) -> String {
    library::clock_12(at.div_euclid(1000), offset)
}

/// "3:09 – 4:21 PM", or "11:40 AM – 12:10 PM" across noon.
pub fn time_range(start: i64, end: i64, offset: i64) -> String {
    super::super::time_range(start.div_euclid(1000), end.div_euclid(1000), offset)
}

/// "3:09 – 4:21 PM · 1 h 12 min · 14 pages".
pub fn span_line(stretch: &Stretch, offset: i64) -> String {
    let pages = stretch.pages();
    format!(
        "{} · {} · {pages} {}",
        time_range(stretch.start, stretch.end, offset),
        duration(stretch.end - stretch.start),
        if pages == 1 { "page" } else { "pages" }
    )
}

/// The time the day's stretches cover.
pub fn total(stretches: &[Stretch]) -> i64 {
    stretches
        .iter()
        .map(|stretch| stretch.end - stretch.start)
        .sum()
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

// Search ----------------------------------------------------------------------

/// Marks the store's snippet puts around a match: private-use characters,
/// which page text never holds.
pub const MARK_START: char = '\u{E000}';
pub const MARK_END: char = '\u{E001}';

/// A match: the visit, and its excerpt as runs, `true` for the matched
/// words.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub visit: Visit,
    pub excerpt: Vec<(String, bool)>,
}

/// A snippet with marks, as runs. FTS5 marks each matched word alone, so
/// words of a phrase separated only by spaces join into one run.
pub fn runs(snippet: &str) -> Vec<(String, bool)> {
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut marked = false;
    let mut text = String::new();
    for ch in snippet.chars() {
        if ch == MARK_START
            && text.chars().all(char::is_whitespace)
            && out.last().is_some_and(|(_, last)| *last)
            && let Some((last, _)) = out.pop()
        {
            text = last + &text;
            marked = true;
        } else if ch == MARK_START || ch == MARK_END {
            if !text.is_empty() {
                out.push((std::mem::take(&mut text), marked));
            }
            marked = ch == MARK_START;
        } else {
            text.push(ch);
        }
    }
    if !text.is_empty() {
        out.push((text, marked));
    }
    out
}

/// The words of a typed query as an FTS5 query: each word quoted, so
/// punctuation can't break it, the last one also matching as a prefix.
pub fn fts_query(typed: &str) -> Option<String> {
    let words: Vec<String> = typed
        .split_whitespace()
        .map(|word| word.replace('"', ""))
        .filter(|word| !word.is_empty())
        .collect();
    let (last, rest) = words.split_last()?;
    let mut query: Vec<String> = rest.iter().map(|word| format!("\"{word}\"")).collect();
    query.push(format!("\"{last}\"*"));
    Some(query.join(" "))
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
