//! A recorded day as Rewind shows it: its stretches of work, the moment
//! under the playhead, and where the arrow keys go. Times are Unix
//! milliseconds, as the store keeps them.

use std::collections::HashMap;
use std::ops::Range;

use crate::library;
use crate::rewind::{Day, DayVisit};

/// Visits in one space with no gap longer than this are one stretch.
const GAP_MS: i64 = 10 * 60 * 1_000;
pub(super) const HOUR_MS: i64 = 60 * 60 * 1_000;
pub(super) const DAY_MS: i64 = 24 * HOUR_MS;
/// The track always shows at least 8 AM to 8 PM.
const EARLIEST: i64 = 8 * HOUR_MS;
const LATEST: i64 = 20 * HOUR_MS;

pub(in crate::library_view) struct Stretch {
    pub start: i64,
    pub end: i64,
    pub space: Option<u64>,
    pub visits: Range<usize>,
    /// One page per site, the site with the most active time first.
    pub sites: Vec<String>,
    /// The search that started it, or the page with the most active time.
    pub name: String,
    pub searched: bool,
    /// Its first visit, which names it to the AI's recap.
    pub key: i64,
}

pub(in crate::library_view) struct DayModel {
    /// Local midnight.
    pub start: i64,
    pub visits: Vec<DayVisit>,
    /// Visits before the day that its first checkpoint lists.
    earlier: HashMap<i64, DayVisit>,
    by_id: HashMap<i64, usize>,
    pub checkpoints: Vec<(i64, Vec<i64>)>,
    pub pauses: Vec<(i64, Option<i64>)>,
    pub stretches: Vec<Stretch>,
    /// The earliest visit kept, on any day.
    pub first: Option<i64>,
}

impl DayModel {
    pub fn new(start: i64, day: Day, earlier: Vec<DayVisit>) -> Self {
        let by_id = day
            .visits
            .iter()
            .enumerate()
            .map(|(index, visit)| (visit.id, index))
            .collect();
        Self {
            start,
            stretches: stretches(&day.visits),
            earlier: earlier.into_iter().map(|visit| (visit.id, visit)).collect(),
            by_id,
            visits: day.visits,
            checkpoints: day
                .checkpoints
                .into_iter()
                .map(|(_, at, visits)| (at, visits))
                .collect(),
            pauses: day.pauses,
            first: None,
        }
    }

    /// The hours the track covers: the day's first visit to its last,
    /// rounded out to whole hours, never less than 8 AM to 8 PM, and on
    /// today at least an hour past now.
    pub fn hours(&self, now: i64) -> (i64, i64) {
        let local = |at: i64| at - self.start;
        let first = self
            .visits
            .first()
            .map_or(EARLIEST, |visit| local(visit.start));
        let mut last = self.visits.last().map_or(LATEST, |visit| local(visit.end));
        if (0..DAY_MS).contains(&local(now)) {
            last = last.max(local(now) + HOUR_MS);
        }
        let from = first.min(EARLIEST).div_euclid(HOUR_MS) * HOUR_MS;
        let to = (last.max(LATEST) + HOUR_MS - 1).div_euclid(HOUR_MS) * HOUR_MS;
        (self.start + from.max(0), self.start + to.min(DAY_MS))
    }

    /// The page in front at `at`: the last visit that started by then.
    pub fn front(&self, at: i64) -> Option<usize> {
        self.visits
            .partition_point(|visit| visit.start <= at)
            .checked_sub(1)
    }

    pub fn stretch_of(&self, visit: usize) -> Option<&Stretch> {
        self.stretches
            .iter()
            .find(|stretch| stretch.visits.contains(&visit))
    }

    fn visit(&self, id: i64) -> Option<&DayVisit> {
        self.by_id
            .get(&id)
            .map(|index| &self.visits[*index])
            .or_else(|| self.earlier.get(&id))
    }

    /// The tabs open in the front page's space at `at`, in sidebar order,
    /// each at the page it showed then. The latest checkpoint gives the
    /// tabs; tabs that showed a page after it are new, and new tabs open at
    /// the top.
    pub fn tabs_at(&self, at: i64) -> Vec<&DayVisit> {
        let Some(front) = self.front(at) else {
            return Vec::new();
        };
        let space = self.visits[front].space;
        let key = |visit: &DayVisit| visit.tab.clone().unwrap_or(format!("visit {}", visit.id));
        let checkpoint = self.checkpoints.iter().rev().find(|(when, _)| *when <= at);
        let since = checkpoint.map_or_else(
            || {
                self.stretch_of(front)
                    .map_or(at, |stretch| stretch.start - 1)
            },
            |(when, _)| *when,
        );
        let mut order: Vec<(String, &DayVisit)> = Vec::new();
        if let Some((_, ids)) = checkpoint {
            for visit in ids.iter().filter_map(|id| self.visit(*id)) {
                if !order.iter().any(|(each, _)| *each == key(visit)) {
                    order.push((key(visit), visit));
                }
            }
        }
        for visit in self.visits[..=front].iter().filter(|v| v.start > since) {
            if !order.iter().any(|(each, _)| *each == key(visit)) {
                order.insert(0, (key(visit), visit));
            }
        }
        order
            .into_iter()
            .map(|(tab, first)| {
                self.visits[..=front]
                    .iter()
                    .rev()
                    .find(|visit| key(visit) == tab)
                    .unwrap_or(first)
            })
            .filter(|visit| space.is_none() || visit.space == space)
            .collect()
    }

    /// Where Left and Right go from `at`: the previous or next visit's
    /// start, or with `by_stretch` the previous or next stretch's.
    pub fn step(&self, at: i64, forward: bool, by_stretch: bool) -> Option<i64> {
        let starts: Vec<i64> = if by_stretch {
            self.stretches.iter().map(|stretch| stretch.start).collect()
        } else {
            self.visits.iter().map(|visit| visit.start).collect()
        };
        if forward {
            starts.into_iter().find(|start| *start > at)
        } else {
            starts.into_iter().rev().find(|start| *start < at)
        }
    }

    /// `at`, or a visit's start when one is within `reach`.
    pub fn snap(&self, at: i64, reach: i64) -> i64 {
        self.visits
            .iter()
            .map(|visit| visit.start)
            .min_by_key(|start| (start - at).abs())
            .filter(|start| (start - at).abs() <= reach)
            .unwrap_or(at)
    }

    /// The time spent in the day's stretches.
    pub fn total(&self) -> i64 {
        self.stretches
            .iter()
            .map(|stretch| stretch.end - stretch.start)
            .sum()
    }

    /// Whether `at` falls in a time Rewind was paused.
    pub fn paused_at(&self, at: i64, now: i64) -> bool {
        self.pauses
            .iter()
            .any(|(start, end)| *start <= at && at < end.unwrap_or(now))
    }
}

fn stretches(visits: &[DayVisit]) -> Vec<Stretch> {
    let mut runs: Vec<(Range<usize>, i64)> = Vec::new();
    for (index, visit) in visits.iter().enumerate() {
        match runs.last_mut() {
            Some((run, end))
                if visits[run.start].space == visit.space && visit.start - *end <= GAP_MS =>
            {
                run.end = index + 1;
                *end = (*end).max(visit.end);
            }
            _ => runs.push((index..index + 1, visit.end)),
        }
    }
    runs.into_iter()
        .map(|(run, _)| stretch(&visits[run.clone()], run))
        .collect()
}

fn stretch(visits: &[DayVisit], range: Range<usize>) -> Stretch {
    let mut sites: Vec<(&str, i64, &str)> = Vec::new();
    for visit in visits {
        let host = host(&visit.url);
        match sites.iter_mut().find(|(each, _, _)| *each == host) {
            Some(site) => site.1 += visit.active_ms,
            None => sites.push((host, visit.active_ms, &visit.url)),
        }
    }
    sites.sort_by_key(|(_, active, _)| -active);
    let (name, searched) = match visits
        .iter()
        .find_map(|visit| library::search_query(&visit.url))
    {
        Some(query) => (format!("\u{201c}{query}\u{201d}"), true),
        None => {
            let longest = visits
                .iter()
                .filter(|visit| library::search_query(&visit.url).is_none())
                .fold(None::<&DayVisit>, |best, visit| match best {
                    Some(best) if best.active_ms >= visit.active_ms => Some(best),
                    _ => Some(visit),
                });
            let name = longest.map_or_else(String::new, |visit| match visit.title.trim() {
                "" => host(&visit.url).to_string(),
                title => title.to_string(),
            });
            (name, false)
        }
    };
    Stretch {
        start: visits[0].start,
        end: visits
            .iter()
            .map(|visit| visit.end)
            .max()
            .unwrap_or(visits[0].end),
        space: visits[0].space,
        visits: range,
        sites: sites
            .into_iter()
            .map(|(_, _, url)| url.to_string())
            .collect(),
        name,
        searched,
        key: visits[0].id,
    }
}

pub(super) fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

/// "1 h 12 min", "12 min", or "under a minute".
pub(super) fn duration(ms: i64) -> String {
    let minutes = ms / 60_000;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "under a minute".into(),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// "Tuesday, Dec 8", local.
pub(super) fn date(at: i64, offset: i64) -> String {
    let days = (at / 1_000 + offset).div_euclid(DAY_MS / 1_000);
    let (_, month, day) = library::civil_from_days(days);
    let weekday = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ][(days + 4).rem_euclid(7) as usize];
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{weekday}, {} {day}", months[month as usize - 1])
}

/// Local midnight of the day `at` falls in, as Unix milliseconds.
pub(super) fn midnight(at: i64, offset: i64) -> i64 {
    (at + offset * 1_000).div_euclid(DAY_MS) * DAY_MS - offset * 1_000
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn visit(id: i64, tab: &str, url: &str, start: i64, minutes: i64) -> DayVisit {
        DayVisit {
            id,
            tab: Some(tab.into()),
            space: Some(1),
            url: url.into(),
            title: format!("Page {id}"),
            start: start * MIN,
            end: (start + minutes) * MIN,
            active_ms: minutes * MIN,
            x: 0,
            y: 0,
        }
    }

    fn model(visits: Vec<DayVisit>, checkpoints: Vec<(i64, i64, Vec<i64>)>) -> DayModel {
        DayModel::new(
            0,
            Day {
                visits,
                checkpoints,
                pauses: Vec::new(),
            },
            Vec::new(),
        )
    }

    #[test]
    fn a_gap_over_ten_minutes_or_a_new_space_starts_a_stretch() {
        let mut other = visit(4, "c", "https://docs.rs/", 50, 5);
        other.space = Some(2);
        let day = model(
            vec![
                visit(1, "a", "https://www.google.com/search?q=tlb+reach", 0, 2),
                visit(2, "a", "https://en.wikipedia.org/wiki/TLB", 2, 20),
                visit(3, "b", "https://github.com/", 33, 5),
                other,
            ],
            Vec::new(),
        );
        let names: Vec<_> = day.stretches.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["\u{201c}tlb reach\u{201d}", "Page 3", "Page 4"]);
        assert!(day.stretches[0].searched);
        assert_eq!(
            day.stretches[0].sites[0],
            "https://en.wikipedia.org/wiki/TLB"
        );
        assert_eq!(day.stretches[0].end, 22 * MIN);
        assert_eq!(day.total(), 32 * MIN);
    }

    #[test]
    fn the_moment_follows_each_checkpointed_tab_to_its_latest_page() {
        let day = model(
            vec![
                visit(1, "a", "https://a.test/1", 0, 5),
                visit(2, "b", "https://b.test/1", 5, 5),
                visit(3, "a", "https://a.test/2", 10, 5),
                visit(4, "c", "https://c.test/1", 15, 5),
            ],
            vec![(1, 6 * MIN, vec![1, 2])],
        );
        let urls = |at: i64| -> Vec<String> {
            day.tabs_at(at * MIN)
                .iter()
                .map(|visit| visit.url.clone())
                .collect()
        };
        assert_eq!(urls(7), ["https://a.test/1", "https://b.test/1"]);
        assert_eq!(urls(12), ["https://a.test/2", "https://b.test/1"]);
        assert_eq!(
            urls(16),
            ["https://c.test/1", "https://a.test/2", "https://b.test/1"]
        );
        assert_eq!(day.visits[day.front(12 * MIN).unwrap()].id, 3);
    }

    #[test]
    fn arrows_step_by_visit_or_stretch_and_a_press_snaps_to_a_start() {
        let day = model(
            vec![
                visit(1, "a", "https://a.test/", 0, 5),
                visit(2, "a", "https://b.test/", 5, 5),
                visit(3, "a", "https://c.test/", 60, 5),
            ],
            Vec::new(),
        );
        assert_eq!(day.step(2 * MIN, true, false), Some(5 * MIN));
        assert_eq!(day.step(2 * MIN, true, true), Some(60 * MIN));
        assert_eq!(day.step(5 * MIN, false, false), Some(0));
        assert_eq!(day.step(65 * MIN, true, false), None);
        assert_eq!(day.snap(6 * MIN, 2 * MIN), 5 * MIN);
        assert_eq!(day.snap(30 * MIN, 2 * MIN), 30 * MIN);
    }

    #[test]
    fn the_track_covers_eight_to_eight_and_runs_past_now_on_today() {
        let day = model(
            vec![visit(1, "a", "https://a.test/", 7 * 60 + 30, 5)],
            Vec::new(),
        );
        assert_eq!(day.hours(-HOUR_MS), (7 * HOUR_MS, 20 * HOUR_MS));
        assert_eq!(
            day.hours(21 * HOUR_MS + 10 * MIN),
            (7 * HOUR_MS, 23 * HOUR_MS)
        );
    }

    #[test]
    fn dates_and_durations_read_as_the_page_shows_them() {
        // 2026-12-08 was a Tuesday.
        let tuesday = 20_795 * DAY_MS + 15 * HOUR_MS;
        assert_eq!(date(tuesday, 0), "Tuesday, Dec 8");
        assert_eq!(midnight(tuesday, 3_600), 20_795 * DAY_MS - HOUR_MS);
        assert_eq!(duration(72 * MIN), "1 h 12 min");
        assert_eq!(duration(12 * MIN), "12 min");
        assert_eq!(host("https://www.github.com/a?b"), "github.com");
    }
}
