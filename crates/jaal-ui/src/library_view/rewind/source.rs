//! Where the Rewind page reads from: the profile's store, or the scripted
//! week in the mock.
//!
//! The store (crate::rewind) has no read calls yet; A7c adds `Store::day`,
//! `Store::capture`, `Store::search` and `Store::usage`. Until then this
//! reads A7a's tables itself, read-only, and each call below is the one to
//! swap for the store's. It already follows a tab across navigations when
//! `visits.tab` exists, and shows nothing for what the store doesn't keep:
//! threads in a checkpoint, past pauses, when recording started or paused.
//!
//! Every call blocks: run them on a background thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, OpenFlags, params};

use super::fixture::{self, Week};
use super::model::{Checkpoint, Day, HOUR, Hit, MARK_END, MARK_START, MINUTE, Visit};

/// Search lists at most this many moments.
pub const HITS: usize = 50;

#[derive(Clone)]
pub struct Source(Arc<Kind>);

enum Kind {
    /// The profile folder; its store is `jaal-rewind/rewind.sqlite`.
    Store(PathBuf),
    Fixture {
        week: Week,
        /// Pictures for the fixture's pages, by `capture_name`.
        captures: Option<PathBuf>,
        paused_since: i64,
        recording_since: i64,
    },
}

/// What the status line says besides on or paused.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    /// When this device started recording ("Recording since 9:12 AM").
    pub since: Option<i64>,
    pub paused_since: Option<i64>,
    /// The store's size on disk.
    pub bytes: Option<u64>,
}

impl Source {
    pub fn store(profile: PathBuf) -> Self {
        Self(Arc::new(Kind::Store(profile)))
    }

    /// The scripted week, ending today. `JAAL_REWIND_CAPTURES` names a
    /// folder of pictures for its pages, as `rewind-fixture` takes them.
    pub fn fixture(now: i64, offset: i64) -> Self {
        let today = super::model::day_start(super::model::day_of(now, offset), offset);
        Self(Arc::new(Kind::Fixture {
            week: fixture::week(now, offset),
            captures: std::env::var_os("JAAL_REWIND_CAPTURES").map(PathBuf::from),
            paused_since: (today + 14 * HOUR + 10 * MINUTE).min(now - HOUR),
            recording_since: today + 9 * HOUR + 12 * MINUTE,
        }))
    }

    /// Nothing recorded yet: the first day.
    pub fn empty_fixture(now: i64, offset: i64) -> Self {
        let today = super::model::day_start(super::model::day_of(now, offset), offset);
        Self(Arc::new(Kind::Fixture {
            week: Week {
                days: Vec::new(),
                texts: Vec::new(),
                today: super::model::day_of(now, offset),
            },
            captures: None,
            paused_since: now,
            recording_since: (today + 9 * HOUR + 12 * MINUTE).min(now),
        }))
    }

    pub fn is_fixture(&self) -> bool {
        matches!(*self.0, Kind::Fixture { .. })
    }

    /// The records from `start` to `end`, with the checkpoint before.
    pub fn day(&self, start: i64, end: i64, paused: bool) -> Day {
        match &*self.0 {
            Kind::Store(profile) => read(profile, |db| store_day(db, start, end))
                .unwrap_or_else(|| empty(start, end)),
            Kind::Fixture {
                week, paused_since, ..
            } => {
                let mut day = empty(start, end);
                for each in &week.days {
                    if each.start < end && each.end > start {
                        day.visits.extend(each.visits.iter().cloned());
                        day.checkpoints.extend(each.checkpoints.iter().cloned());
                        day.names.extend(each.names.iter().cloned());
                    }
                }
                let before = week
                    .days
                    .iter()
                    .flat_map(|each| &each.checkpoints)
                    .filter(|point| point.at < start)
                    .max_by_key(|point| point.at);
                if let Some(before) = before {
                    day.checkpoints.insert(0, before.clone());
                }
                day.visits
                    .retain(|visit| visit.started >= start && visit.started < end);
                day.checkpoints
                    .retain(|point| point.at < end && (point.at >= start || Some(point) == before));
                if paused && *paused_since < end {
                    day.visits.retain(|visit| visit.started < *paused_since);
                    day.pauses.push((*paused_since, end));
                }
                day
            }
        }
    }

    /// The picture of a visit, as stored: WebP, or PNG from the fixture.
    pub fn capture(&self, visit: &Visit) -> Option<Vec<u8>> {
        match &*self.0 {
            Kind::Store(profile) => read(profile, |db| {
                db.query_row(
                    "SELECT webp FROM visit_captures WHERE visit = ?",
                    [visit.id],
                    |row| row.get(0),
                )
            }),
            Kind::Fixture { captures, .. } => {
                std::fs::read(captures.as_ref()?.join(capture_name(&visit.url))).ok()
            }
        }
    }

    /// Visits whose text holds the query's words, newest first.
    pub fn search(&self, typed: &str) -> Vec<Hit> {
        let Some(query) = super::model::fts_query(typed) else {
            return Vec::new();
        };
        match &*self.0 {
            Kind::Store(profile) => read(profile, |db| store_search(db, &query)).unwrap_or_default(),
            Kind::Fixture { week, .. } => fixture_search(week, typed),
        }
    }

    /// When the first visit was recorded, if any was.
    pub fn first_visit(&self) -> Option<i64> {
        match &*self.0 {
            Kind::Store(profile) => read(profile, |db| {
                db.query_row("SELECT min(started_at) FROM visits", [], |row| row.get(0))
            })
            .flatten(),
            Kind::Fixture { week, .. } => week
                .days
                .iter()
                .flat_map(|day| &day.visits)
                .map(|visit| visit.started)
                .min(),
        }
    }

    pub fn recording(&self) -> Recording {
        match &*self.0 {
            Kind::Store(profile) => {
                let folder = profile.join("jaal-rewind");
                let bytes = ["rewind.sqlite", "rewind.sqlite-wal"]
                    .iter()
                    .filter_map(|name| std::fs::metadata(folder.join(name)).ok())
                    .map(|file| file.len())
                    .sum::<u64>();
                Recording {
                    since: None,
                    paused_since: None,
                    bytes: (bytes > 0).then_some(bytes),
                }
            }
            Kind::Fixture {
                week,
                paused_since,
                recording_since,
                ..
            } => Recording {
                since: Some(*recording_since),
                paused_since: Some(*paused_since),
                bytes: (!week.days.is_empty()).then_some(412 * 1024 * 1024),
            },
        }
    }
}

fn empty(start: i64, end: i64) -> Day {
    Day {
        start,
        end,
        ..Day::default()
    }
}

/// Opens the store read-only and runs `query`; None when there is no store
/// yet or it can't be read.
fn read<T>(profile: &Path, query: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Option<T> {
    let path = profile.join("jaal-rewind").join("rewind.sqlite");
    if !path.exists() {
        return None;
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let _ = db.busy_timeout(std::time::Duration::from_secs(2));
    query(&db)
        .map_err(|error| crate::log(&format!("rewind: could not read the store: {error}")))
        .ok()
}

/// The columns a Visit reads, with `tab` when the store has it.
fn columns(db: &Connection) -> rusqlite::Result<&'static str> {
    let tab: i64 = db.query_row(
        "SELECT count(*) FROM pragma_table_info('visits') WHERE name = 'tab'",
        [],
        |row| row.get(0),
    )?;
    Ok(if tab > 0 {
        "v.id, v.url, v.title, v.started_at, v.ended_at, v.active_ms, v.scroll_x, v.scroll_y, v.space, v.tab"
    } else {
        "v.id, v.url, v.title, v.started_at, v.ended_at, v.active_ms, v.scroll_x, v.scroll_y, v.space, NULL"
    })
}

fn visit_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Visit> {
    Ok(Visit {
        id: row.get(0)?,
        url: row.get(1)?,
        title: row.get(2)?,
        started: row.get(3)?,
        ended: row.get(4)?,
        active_ms: row.get(5)?,
        scroll: (row.get(6)?, row.get(7)?),
        space: row.get(8)?,
        tab: row.get(9)?,
    })
}

fn store_day(db: &Connection, start: i64, end: i64) -> rusqlite::Result<Day> {
    let columns = columns(db)?;
    let visits = db
        .prepare(&format!(
            "SELECT {columns} FROM visits v WHERE v.started_at >= ?1 AND v.started_at < ?2
             ORDER BY v.started_at, v.id"
        ))?
        .query_map([start, end], visit_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let points: Vec<(i64, i64)> = db
        .prepare(
            "SELECT id, at FROM checkpoints
             WHERE at >= (SELECT coalesce(max(at), 0) FROM checkpoints WHERE at < ?1) AND at < ?2
             ORDER BY at",
        )?
        .query_map([start, end], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut tabs = db.prepare(&format!(
        "SELECT {columns} FROM checkpoint_tabs c JOIN visits v ON v.id = c.visit
         WHERE c.checkpoint = ? ORDER BY c.position"
    ))?;
    let checkpoints = points
        .into_iter()
        .map(|(id, at)| {
            Ok(Checkpoint {
                at,
                tabs: tabs
                    .query_map([id], visit_row)?
                    .collect::<rusqlite::Result<_>>()?,
                threads: Vec::new(),
            })
        })
        .collect::<rusqlite::Result<_>>()?;
    Ok(Day {
        start,
        end,
        visits,
        checkpoints,
        ..Day::default()
    })
}

fn store_search(db: &Connection, query: &str) -> rusqlite::Result<Vec<Hit>> {
    let columns = columns(db)?;
    db.prepare(&format!(
        "SELECT {columns}, snippet(visit_text, 0, ?2, ?3, '…', 14)
         FROM visit_text JOIN visits v ON v.id = visit_text.rowid
         WHERE visit_text MATCH ?1 ORDER BY v.started_at DESC LIMIT ?4"
    ))?
    .query_map(
        params![
            query,
            MARK_START.to_string(),
            MARK_END.to_string(),
            HITS as i64
        ],
        |row| {
            Ok(Hit {
                visit: visit_row(row)?,
                excerpt: super::model::runs(&row.get::<_, String>(10)?),
            })
        },
    )?
    .collect()
}

/// The fixture's search: every word of the query in the page's text, the
/// excerpt around the first.
fn fixture_search(week: &Week, typed: &str) -> Vec<Hit> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<Hit> = week
        .days
        .iter()
        .flat_map(|day| &day.visits)
        .filter_map(|visit| {
            let text = &week.texts.iter().find(|(id, _)| *id == visit.id)?.1;
            let lower = text.to_lowercase();
            if !words.iter().all(|word| lower.contains(word.as_str())) {
                return None;
            }
            let phrase = typed.trim().to_lowercase();
            let (at, len) = lower
                .find(&phrase)
                .map(|at| (at, phrase.len()))
                .or_else(|| lower.find(&words[0]).map(|at| (at, words[0].len())))?;
            let from = text[..at].char_indices().rev().nth(60).map_or(0, |(i, _)| i);
            let mut excerpt = Vec::new();
            if from > 0 {
                excerpt.push((format!("…{}", &text[from..at]), false));
            } else if at > 0 {
                excerpt.push((text[..at].to_string(), false));
            }
            excerpt.push((text[at..at + len].to_string(), true));
            excerpt.push((text[at + len..].to_string(), false));
            Some(Hit {
                visit: visit.clone(),
                excerpt,
            })
        })
        .collect();
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.visit.started));
    hits.truncate(HITS);
    hits
}

/// A fixture picture's file name: the page's address with every character
/// that isn't a letter or digit made a dash, then `.png`.
pub fn capture_name(url: &str) -> String {
    let slug: String = url
        .trim_start_matches("https://")
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    format!("{slug}.png")
}

/// Writes the scripted week, ending at `now`, into the store of the
/// profile at `profile`, through the store's own writes. Pictures come from
/// `captures` by `capture_name`, as PNG, and are stored as WebP. Returns how
/// many visits it wrote.
pub fn write_fixture(
    profile: &Path,
    now: i64,
    offset: i64,
    captures: Option<&Path>,
) -> Result<usize, Box<dyn std::error::Error + Send + Sync>> {
    use crate::rewind::{DocumentPrivacy, RecordingPolicy, Store, Visit as Record};
    let week = fixture::week(now, offset);
    let mut store = Store::open(profile)?;
    let policy = RecordingPolicy {
        enabled: true,
        skipped_sites: Default::default(),
        ..RecordingPolicy::default()
    };
    let mut ids = std::collections::HashMap::new();
    for day in &week.days {
        let mut points = day.checkpoints.iter().peekable();
        for visit in &day.visits {
            while let Some(point) = points.next_if(|point| point.at <= visit.started) {
                let tabs: Vec<i64> = point.tabs.iter().filter_map(|tab| ids.get(&tab.id).copied()).collect();
                store.checkpoint(point.at, true, &tabs)?;
            }
            let text = week.texts.iter().find(|(id, _)| *id == visit.id).map(|(_, text)| text.as_str());
            let webp = captures.and_then(|folder| webp(&folder.join(capture_name(&visit.url))));
            let record = Record {
                url: &visit.url,
                title: &visit.title,
                started_at: visit.started,
                ended_at: visit.ended,
                active_ms: visit.active_ms,
                scroll: visit.scroll,
                space: visit.space.as_deref(),
                opener: None,
            };
            if let Some(id) = store.record_visit(&policy, DocumentPrivacy::Cleared, &record, text, webp.as_deref(), &[])? {
                ids.insert(visit.id, id);
            }
        }
        for point in points {
            let tabs: Vec<i64> = point.tabs.iter().filter_map(|tab| ids.get(&tab.id).copied()).collect();
            store.checkpoint(point.at, true, &tabs)?;
        }
    }
    Ok(ids.len())
}

/// A PNG file as lossless WebP.
fn webp(png: &Path) -> Option<Vec<u8>> {
    let image = image::open(png).ok()?.into_rgba8();
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .encode(&image, image.width(), image.height(), image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_view::rewind::model::DAY;

    #[test]
    fn the_store_reads_back_the_fixture_it_was_written_with() {
        let dir = std::env::temp_dir().join(format!("jaal-rewind-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let now = 20_000 * DAY + 16 * HOUR;
        let written = write_fixture(&dir, now, 0, None).unwrap();
        let source = Source::store(dir.clone());
        let yesterday = super::super::model::day_start(19_999, 0);
        let day = source.day(yesterday, yesterday + DAY, false);
        let fixture = Source::fixture(now, 0).day(yesterday, yesterday + DAY, false);
        assert!(written > 100);
        assert_eq!(day.visits.len(), fixture.visits.len());
        assert_eq!(
            day.visits.iter().map(|visit| &visit.url).collect::<Vec<_>>(),
            fixture.visits.iter().map(|visit| &visit.url).collect::<Vec<_>>()
        );
        let hits = source.search("tlb miss");
        assert!(hits.iter().any(|hit| hit.visit.url == fixture::MOMENT_URL
            && hit.excerpt.iter().any(|(text, marked)| *marked && text.eq_ignore_ascii_case("tlb miss"))));
        assert!(source.first_visit().is_some());
        assert!(source.recording().bytes.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_store_reads_as_nothing_recorded() {
        let source = Source::store(std::env::temp_dir().join("jaal-rewind-none"));
        assert_eq!(source.first_visit(), None);
        assert!(source.day(0, DAY, false).visits.is_empty());
        assert!(source.search("anything").is_empty());
    }
}
