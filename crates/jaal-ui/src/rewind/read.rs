use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde::Serialize;

use super::{RecordingPolicy, Store};

#[derive(Debug, Serialize)]
pub struct Excerpt {
    pub visit: i64,
    pub time: i64,
    pub space: Option<u64>,
    pub title: String,
    pub url: String,
    pub excerpt: String,
}

#[derive(Debug, Serialize)]
pub struct Day {
    pub visits: Vec<DayVisit>,
    pub checkpoints: Vec<(i64, i64, Vec<i64>)>,
    pub pauses: Vec<(i64, Option<i64>)>,
}

#[derive(Debug, Serialize)]
pub struct DayVisit {
    pub id: i64,
    pub tab: Option<String>,
    pub space: Option<u64>,
    pub url: String,
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub active_ms: i64,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Serialize)]
pub struct Usage {
    pub activity: i64,
    pub text: i64,
    pub pictures: i64,
    pub total: i64,
}

fn space(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<u64>> {
    Ok(row
        .get::<_, Option<String>>(column)?
        .and_then(|value| value.strip_prefix("id:")?.parse().ok()))
}

fn excerpt(row: &Row<'_>) -> rusqlite::Result<Excerpt> {
    Ok(Excerpt {
        visit: row.get(0)?,
        time: row.get(1)?,
        space: space(row, 2)?,
        title: row.get(3)?,
        url: row.get(4)?,
        excerpt: row.get(5)?,
    })
}

fn day_visit(row: &Row<'_>) -> rusqlite::Result<DayVisit> {
    Ok(DayVisit {
        id: row.get(0)?,
        tab: row.get(1)?,
        space: space(row, 2)?,
        url: row.get(3)?,
        title: row.get(4)?,
        start: row.get(5)?,
        end: row.get(6)?,
        active_ms: row.get(7)?,
        x: row.get(8)?,
        y: row.get(9)?,
    })
}

fn keywords(query: &str) -> String {
    const COMMON: &[&str] = &[
        "about", "been", "could", "find", "from", "have", "reading", "show", "that", "the", "this",
        "was", "were", "what", "when", "where", "which", "with", "would", "you",
    ];
    query
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| word.chars().count() >= 2)
        .map(str::to_lowercase)
        .filter(|word| !COMMON.contains(&word.as_str()))
        .take(5)
        .map(|word| {
            let word = word
                .strip_suffix('s')
                .filter(|stem| stem.len() >= 3)
                .unwrap_or(&word);
            format!("\"{word}\"*")
        })
        .collect::<Vec<_>>()
        .join(" OR ")
}

const EXCLUDE: &str = "NOT EXISTS (
    SELECT 1 FROM json_each(?4) skip
    WHERE v.site = skip.value OR substr(v.site, -length(skip.value)-1) = '.' || skip.value
)";

fn skipped_sites(policy: &RecordingPolicy) -> String {
    let skips = policy
        .skipped_sites
        .iter()
        .map(|site| site.trim_end_matches('.').to_ascii_lowercase())
        .collect::<Vec<_>>();
    serde_json::to_string(&skips).unwrap_or_else(|_| "[]".into())
}

impl Store {
    pub fn open_read(profile: &Path) -> rusqlite::Result<Option<Self>> {
        let path = profile.join("jaal-rewind").join("rewind.sqlite");
        if !path.is_file() {
            return Ok(None);
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        Ok(Some(Self(db)))
    }

    pub fn ranked(
        &self,
        query: Option<&str>,
        range: (i64, i64),
        site: Option<&str>,
        limit: u32,
        offset: u32,
        policy: &RecordingPolicy,
    ) -> rusqlite::Result<Vec<Excerpt>> {
        let skips = skipped_sites(policy);
        let (filter, order, text, match_query) = match query.map(keywords) {
            Some(query) if query.is_empty() => return Ok(Vec::new()),
            Some(query) => (
                "AND visit_text MATCH ?5",
                "bm25(visit_text), v.started_at DESC",
                "snippet(visit_text, 0, char(57344), char(57345), '...', 36)",
                Some(query),
            ),
            None => (
                "AND ?5 IS NULL",
                "v.active_ms DESC, v.started_at",
                "visit_text.body",
                None,
            ),
        };
        let sql = format!(
            "SELECT v.id,v.started_at,v.space,v.title,v.url,substr({text},1,300)
             FROM visit_text JOIN visits v ON v.id=visit_text.rowid
             WHERE v.started_at >= ?1 AND v.started_at < ?2
             AND (?3 IS NULL OR v.site=?3) AND {EXCLUDE} {filter}
             ORDER BY {order},v.id LIMIT ?6 OFFSET ?7"
        );
        self.0
            .prepare(&sql)?
            .query_map(
                params![
                    range.0,
                    range.1,
                    site,
                    skips,
                    match_query,
                    limit.min(200),
                    offset
                ],
                excerpt,
            )?
            .collect()
    }

    /// The pages whose text matches `query`, best first and newest on a
    /// tie, each once. Grouped here rather than after a read of visits: a
    /// page read hundreds of times would fill that read and hide the rest.
    pub fn pages(
        &self,
        query: &str,
        limit: u32,
        policy: &RecordingPolicy,
    ) -> rusqlite::Result<Vec<(String, String)>> {
        let query = keywords(query);
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let exclude = EXCLUDE.replace("?4", "?1");
        // FTS5 scores a match only while it reads it, never inside GROUP BY,
        // so the scores are kept first. Each page's title is one of its
        // visits' titles, which SQLite picks.
        let sql = format!(
            "WITH hits AS MATERIALIZED (
                 SELECT v.url,v.title,v.started_at,bm25(visit_text) AS score
                 FROM visit_text JOIN visits v ON v.id=visit_text.rowid
                 WHERE {exclude} AND visit_text MATCH ?2)
             SELECT url,title FROM hits
             GROUP BY url ORDER BY min(score),max(started_at) DESC,url LIMIT ?3"
        );
        self.0
            .prepare(&sql)?
            .query_map(params![skipped_sites(policy), query, limit], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect()
    }

    pub fn day(&self, start: i64, end: i64) -> rusqlite::Result<Day> {
        let visits = self
            .0
            .prepare(
                "SELECT id,tab,space,url,title,started_at,ended_at,active_ms,scroll_x,scroll_y
             FROM visits WHERE started_at >= ?1 AND started_at < ?2 ORDER BY started_at,id",
            )?
            .query_map(params![start, end], day_visit)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut entries = self
            .0
            .prepare("SELECT visit FROM checkpoint_tabs WHERE checkpoint=? ORDER BY position")?;
        let checkpoints = self
            .0
            .prepare(
                "SELECT id,at FROM checkpoints WHERE at < ?2 AND
             (at >= ?1 OR at = (SELECT max(at) FROM checkpoints WHERE at < ?1)) ORDER BY at",
            )?
            .query_map(params![start, end], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
            })?
            .map(|row| {
                let (id, at) = row?;
                Ok((
                    id,
                    at,
                    entries
                        .query_map([id], |row| row.get(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?,
                ))
            })
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let pauses = self.0.prepare(
            "SELECT start,end FROM pauses WHERE start < ?2 AND (end IS NULL OR end > ?1) ORDER BY start",
        )?.query_map(params![start,end], |row| Ok((row.get(0)?,row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        Ok(Day {
            visits,
            checkpoints,
            pauses,
        })
    }

    /// When the earliest visit kept started, which ends the days to go
    /// back through.
    pub fn first_visit(&self) -> rusqlite::Result<Option<i64>> {
        self.0
            .query_row("SELECT min(started_at) FROM visits", [], |row| row.get(0))
    }

    /// Visits by ID, such as the ones a day's first checkpoint lists from
    /// the day before.
    pub fn visits(&self, ids: &[i64]) -> rusqlite::Result<Vec<DayVisit>> {
        let mut statement = self.0.prepare(
            "SELECT id,tab,space,url,title,started_at,ended_at,active_ms,scroll_x,scroll_y
             FROM visits WHERE id=?",
        )?;
        let mut visits = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(visit) = statement.query_row([id], day_visit).optional()? {
                visits.push(visit);
            }
        }
        Ok(visits)
    }

    pub fn capture(&self, visit: i64) -> rusqlite::Result<Option<Vec<u8>>> {
        self.0
            .query_row(
                "SELECT webp FROM visit_captures WHERE visit=?",
                [visit],
                |row| row.get(0),
            )
            .optional()
    }

    pub fn usage(&self) -> rusqlite::Result<Usage> {
        let (text, pictures): (i64, i64) = self.0.query_row(
            "SELECT coalesce(sum(CASE WHEN name GLOB 'visit_text*' THEN pgsize END),0),
             coalesce(sum(CASE WHEN name='visit_captures' THEN pgsize END),0) FROM dbstat",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let total = Self::allocated_bytes(&self.0)?;
        Ok(Usage {
            activity: total.saturating_sub(text + pictures),
            text,
            pictures,
            total,
        })
    }

    pub(crate) fn record_pause(&self, at: i64, paused: bool) -> rusqlite::Result<()> {
        if paused {
            self.0.execute(
                "INSERT OR IGNORE INTO pauses(start) SELECT ? WHERE NOT EXISTS
                 (SELECT 1 FROM pauses WHERE end IS NULL)",
                [at],
            )?;
        } else {
            self.0
                .execute("UPDATE pauses SET end=max(start,?) WHERE end IS NULL", [at])?;
        }
        Ok(())
    }

    pub(crate) fn visit_link(&self, id: i64) -> rusqlite::Result<Option<(String, String)>> {
        self.0
            .query_row("SELECT site,url FROM visits WHERE id=?", [id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()
    }
}
