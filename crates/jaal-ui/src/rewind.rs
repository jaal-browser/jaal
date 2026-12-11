use std::collections::HashSet;
use std::path::Path;

use rusqlite::{Connection, params};
use url::Url;

mod read;
pub use read::{Day, DayVisit, Excerpt, Usage};

const TEXT_LIMIT: usize = 20_000;
const CHECKPOINT_INTERVAL_MS: i64 = 15 * 60 * 1_000;
const RETENTION_MS: i64 = 90 * 24 * 60 * 60 * 1_000;
const CONTENT_BUDGET: i64 = 2_000_000_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1_000;
const DAILY_CAPTURE_BUDGET: i64 = 25_000_000;
const DEFAULT_SKIPPED_SITES: &[&str] = &[
    "mail.google.com",
    "outlook.live.com",
    "outlook.office.com",
    "mail.yahoo.com",
    "slack.com",
    "discord.com",
    "web.whatsapp.com",
    "bankofamerica.com",
    "chase.com",
    "wellsfargo.com",
];

pub struct Visit<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub started_at: i64,
    pub ended_at: i64,
    pub active_ms: i64,
    pub scroll: (i32, i32),
    pub space: Option<u64>,
    pub tab: Option<&'a str>,
    pub opener: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct RecordingPolicy {
    pub enabled: bool,
    pub paused: bool,
    pub paused_since: Option<i64>,
    pub enabled_at: Option<i64>,
    pub index_text: bool,
    pub save_capture: bool,
    pub skipped_sites: HashSet<String>,
}

impl Default for RecordingPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            paused: false,
            paused_since: None,
            enabled_at: None,
            index_text: true,
            save_capture: true,
            skipped_sites: DEFAULT_SKIPPED_SITES
                .iter()
                .map(|site| (*site).into())
                .collect(),
        }
    }
}

#[derive(Clone, Copy)]
pub enum DocumentPrivacy {
    Cleared,
    Private,
    Agent,
    Sensitive,
    Unknown,
}

impl RecordingPolicy {
    pub(crate) fn permits_url(&self, raw: &str) -> bool {
        Url::parse(raw).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none()
                && url
                    .host_str()
                    .is_some_and(|site| self.permits(site, DocumentPrivacy::Cleared))
        })
    }

    fn permits(&self, site: &str, privacy: DocumentPrivacy) -> bool {
        self.enabled
            && !self.paused
            && matches!(privacy, DocumentPrivacy::Cleared)
            && self.allows_site(site)
    }

    pub(crate) fn allows_site(&self, site: &str) -> bool {
        let site = site.trim_end_matches('.');
        !self.skipped_sites.iter().any(|skipped| {
            let skipped = skipped.trim_end_matches('.').to_ascii_lowercase();
            site == skipped
                || site
                    .strip_suffix(&skipped)
                    .is_some_and(|prefix| prefix.ends_with('.'))
        })
    }
}

#[derive(Clone, Copy)]
pub enum TabEvent {
    Open,
    Close,
    Move,
    Activate,
}

pub enum Delete<'a> {
    Site(&'a str),
    TimeRange { start: i64, end: i64 },
}

/// The local SQLite store. Open and use it on a background thread only,
/// after the profile opts in. Accept only engine-approved visits and text.
pub struct Store(Connection);

impl Store {
    pub fn open(profile: &Path) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let folder = profile.join("jaal-rewind");
        std::fs::create_dir_all(&folder)?;
        let db = Connection::open(folder.join("rewind.sqlite"))?;
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        Ok(Self::new(db)?)
    }

    fn new(mut db: Connection) -> rusqlite::Result<Self> {
        let auto_vacuum: i64 = db.pragma_query_value(None, "auto_vacuum", |row| row.get(0))?;
        if auto_vacuum == 0 {
            db.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;")?;
        }
        db.execute_batch(include_str!("rewind.sql"))?;
        let migration = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let tab_column: bool = migration.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('visits') WHERE name='tab')",
            [],
            |row| row.get(0),
        )?;
        if !tab_column {
            migration.execute_batch("ALTER TABLE visits ADD COLUMN tab TEXT;")?;
        }
        migration.commit()?;
        // FTS segments can retain deleted tokens without this setting.
        db.execute(
            "INSERT INTO visit_text(visit_text, rank) VALUES ('secure-delete', 1)",
            [],
        )?;
        Ok(Self(db))
    }

    pub fn record_visit(
        &mut self,
        policy: &RecordingPolicy,
        privacy: DocumentPrivacy,
        visit: &Visit<'_>,
        text: Option<&str>,
        redacted_webp: Option<&[u8]>,
        events: &[(i64, TabEvent)],
    ) -> rusqlite::Result<Option<i64>> {
        let Ok(url) = Url::parse(visit.url) else {
            return Ok(None);
        };
        let Some(site) = url
            .host_str()
            .filter(|_| matches!(url.scheme(), "http" | "https"))
            .map(|host| host.trim_end_matches('.'))
        else {
            return Ok(None);
        };
        if !policy.permits(site, privacy) || !url.username().is_empty() || url.password().is_some()
        {
            return Ok(None);
        }
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO visits
             (site, url, title, started_at, ended_at, active_ms, scroll_x, scroll_y, space, opener, tab)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                site,
                visit.url,
                visit.title,
                visit.started_at,
                visit.ended_at,
                visit.active_ms,
                visit.scroll.0,
                visit.scroll.1,
                visit.space.map(|space| format!("id:{space}")),
                visit.opener,
                visit.tab,
            ],
        )?;
        let id = tx.last_insert_rowid();
        if let Some(text) = text.filter(|text| policy.index_text && !text.is_empty()) {
            let text = &text[..text.floor_char_boundary(TEXT_LIMIT)];
            tx.execute(
                "INSERT INTO visit_text(rowid, body) VALUES (?, ?)",
                params![id, text],
            )?;
        }
        if let Some(webp) = redacted_webp.filter(|bytes| policy.save_capture && !bytes.is_empty()) {
            tx.execute(
                "INSERT INTO visit_captures VALUES (?, ?)",
                params![id, webp],
            )?;
        }
        for &(at, event) in events {
            Self::insert_event(&tx, id, at, event)?;
        }
        Self::trim_content_to(&tx, visit.ended_at, CONTENT_BUDGET)?;
        Self::trim_disk_to(&tx, CONTENT_BUDGET)?;
        tx.commit()?;
        Ok(Some(id))
    }

    pub fn record_event(&self, visit: i64, at: i64, event: TabEvent) -> rusqlite::Result<()> {
        Self::insert_event(&self.0, visit, at, event)
    }

    fn insert_event(db: &Connection, visit: i64, at: i64, event: TabEvent) -> rusqlite::Result<()> {
        let kind = match event {
            TabEvent::Open => "open",
            TabEvent::Close => "close",
            TabEvent::Move => "move",
            TabEvent::Activate => "activate",
        };
        db.execute(
            "INSERT INTO tab_events VALUES (?, ?, ?)",
            params![visit, at, kind],
        )?;
        Ok(())
    }

    pub fn checkpoint(
        &mut self,
        at: i64,
        big_change: bool,
        visits: &[i64],
    ) -> rusqlite::Result<bool> {
        let tx = self.0.transaction()?;
        let previous: Option<i64> =
            tx.query_row("SELECT max(at) FROM checkpoints", [], |row| row.get(0))?;
        if previous.is_some_and(|previous| {
            at <= previous || (!big_change && at - previous < CHECKPOINT_INTERVAL_MS)
        }) {
            return Ok(false);
        }
        tx.execute("INSERT INTO checkpoints(at) VALUES (?)", [at])?;
        let checkpoint = tx.last_insert_rowid();
        for (position, visit) in visits.iter().enumerate() {
            tx.execute(
                "INSERT INTO checkpoint_tabs VALUES (?, ?, ?)",
                params![checkpoint, visit, position],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn delete(&self, scope: Delete<'_>) -> rusqlite::Result<usize> {
        let deleted = match scope {
            Delete::Site(site) => self.0.execute("DELETE FROM visits WHERE site = ?", [site]),
            Delete::TimeRange { start, end } => self.0.execute(
                "DELETE FROM visits WHERE started_at >= ? AND started_at < ?",
                [start, end],
            ),
        }?;
        self.0.execute_batch("PRAGMA incremental_vacuum;")?;
        Ok(deleted)
    }

    fn trim_content_to(tx: &Connection, now: i64, bytes: i64) -> rusqlite::Result<()> {
        let cutoff = now.saturating_sub(RETENTION_MS);
        tx.execute(
            "DELETE FROM visit_captures WHERE visit IN
             (SELECT id FROM visits WHERE started_at < ?)",
            [cutoff],
        )?;
        tx.execute(
            "DELETE FROM visit_text WHERE rowid IN
             (SELECT id FROM visits WHERE started_at < ?)",
            [cutoff],
        )?;
        if Self::allocated_bytes(tx)? <= bytes {
            return Ok(());
        }
        let text_bytes: i64 = tx.query_row(
            "SELECT coalesce(sum(length(CAST(body AS BLOB))), 0) FROM visit_text",
            [],
            |row| row.get(0),
        )?;
        tx.execute(
            "DELETE FROM visit_captures WHERE visit IN (
                SELECT visit FROM (
                    SELECT visit, sum(length(webp)) OVER (
                        ORDER BY started_at DESC, visit DESC
                    ) AS bytes
                    FROM visits JOIN visit_captures ON visit_captures.visit = visits.id
                ) WHERE bytes > ?
             )",
            [bytes.saturating_sub(text_bytes).max(0)],
        )?;
        tx.execute(
            "DELETE FROM visit_text WHERE rowid IN (
                SELECT id FROM (
                    SELECT visits.id, sum(length(CAST(body AS BLOB))) OVER (
                        ORDER BY started_at DESC, visits.id DESC
                    ) AS bytes
                    FROM visits JOIN visit_text ON visit_text.rowid = visits.id
                ) WHERE bytes > ?
             )",
            [bytes],
        )?;
        Ok(())
    }

    fn trim_disk_to(db: &Connection, limit: i64) -> rusqlite::Result<()> {
        if Self::allocated_bytes(db)? <= limit {
            return Ok(());
        }
        while Self::content_disk_bytes(db)? > limit {
            let captures = db.execute(
                "DELETE FROM visit_captures WHERE visit IN (
                    SELECT id FROM visits JOIN visit_captures ON visit = id
                    ORDER BY started_at, id LIMIT 64
                 )",
                [],
            )?;
            if captures > 0 {
                continue;
            }
            let texts = db.execute(
                "DELETE FROM visit_text WHERE rowid IN (
                    SELECT id FROM visits JOIN visit_text ON visit_text.rowid = id
                    ORDER BY started_at, id LIMIT 64
                 )",
                [],
            )?;
            if texts == 0 {
                break;
            }
            db.execute("INSERT INTO visit_text(visit_text) VALUES ('optimize')", [])?;
        }
        db.execute_batch("PRAGMA incremental_vacuum;")
    }

    fn allocated_bytes(db: &Connection) -> rusqlite::Result<i64> {
        db.query_row(
            "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
            [],
            |row| row.get(0),
        )
    }

    fn content_disk_bytes(db: &Connection) -> rusqlite::Result<i64> {
        db.query_row(
            "SELECT coalesce(sum(pgsize), 0) FROM dbstat
             WHERE name = 'visit_captures' OR name GLOB 'visit_text_*'",
            [],
            |row| row.get(0),
        )
    }

    pub(crate) fn capture_width_for(&self, now: i64, ceiling: u32) -> rusqlite::Result<u32> {
        let today = now.div_euclid(DAY_MS) * DAY_MS;
        self.0.execute(
            "INSERT OR IGNORE INTO rewind_capture_policy VALUES (?1,?1,?2)",
            params![ceiling, today],
        )?;
        let (width, since): (u32, i64) = self.0.query_row(
            "SELECT width, measured_since FROM rewind_capture_policy WHERE ceiling=?",
            [ceiling],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let budget = DAILY_CAPTURE_BUDGET.min(CONTENT_BUDGET / 90);
        if width > 480 && self.capture_over_budget(now, since, budget)? {
            let lower = if width == 960 { 640 } else { 480 };
            self.0.execute(
                "UPDATE rewind_capture_policy SET width=?1, measured_since=?2 WHERE ceiling=?3",
                params![lower, today, ceiling],
            )?;
            return Ok(lower);
        }
        Ok(width)
    }

    #[cfg(test)]
    fn capture_width_with_limit(&self, now: i64, bytes: i64) -> rusqlite::Result<u32> {
        Ok(if self.capture_over_budget(now, 0, bytes)? {
            480
        } else {
            640
        })
    }

    fn capture_over_budget(&self, now: i64, since: i64, bytes: i64) -> rusqlite::Result<bool> {
        self.0.query_row(
            "SELECT count(*) = 3 AND max(bytes) > ?2
             FROM (
                SELECT visits.started_at / ?1 AS day,
                       sum(coalesce(length(visit_captures.webp), 0) +
                           coalesce(length(CAST(visit_text.body AS BLOB)), 0)) AS bytes
                FROM visits
                LEFT JOIN visit_captures ON visit_captures.visit = visits.id
                LEFT JOIN visit_text ON visit_text.rowid = visits.id
                WHERE visits.started_at < ?3 AND visits.started_at >= ?4
                GROUP BY day ORDER BY day DESC LIMIT 3
             )",
            params![DAY_MS, bytes, now.div_euclid(DAY_MS) * DAY_MS, since],
            |row| row.get(0),
        )
    }

    pub fn search(&self, query: &str) -> rusqlite::Result<Vec<(i64, String)>> {
        let mut statement = self.0.prepare(
            "SELECT rowid, substr(snippet(visit_text, 0, '', '', '…', 24), 1, 300)
             FROM visit_text WHERE visit_text MATCH ? ORDER BY rank LIMIT 8",
        )?;
        statement
            .query_map([query], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(store: &mut Store, url: &str, now: i64, text: &str) -> i64 {
        store
            .record_visit(
                &RecordingPolicy {
                    enabled: true,
                    ..RecordingPolicy::default()
                },
                DocumentPrivacy::Cleared,
                &Visit {
                    url,
                    title: "Fixture",
                    started_at: now,
                    ended_at: now + 1,
                    active_ms: 1,
                    scroll: (0, 8),
                    space: Some(1),
                    tab: Some("session-tab"),
                    opener: None,
                },
                Some(text),
                Some(b"fixture capture"),
                &[],
            )
            .unwrap()
            .unwrap()
    }

    #[test]
    fn ask_ranks_matching_excerpts_and_excludes_previously_recorded_sites() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        let kept = visit(
            &mut store,
            "https://example.test/tlb",
            12,
            "TLBs cache page translations.",
        );
        visit(
            &mut store,
            "https://excluded.test/tlb",
            13,
            "TLBs in excluded text.",
        );
        let mut policy = RecordingPolicy::default();
        policy.skipped_sites.insert("excluded.test".into());
        let hits = store
            .ranked(
                Some("What was I reading about TLBs?"),
                (0, 100),
                None,
                8,
                0,
                &policy,
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].visit, kept);
        assert_eq!(hits[0].space, Some(1));
        assert!(hits[0].excerpt.contains("cache page translations."));
        let recap = store.ranked(None, (0, 100), None, 8, 0, &policy).unwrap();
        assert_eq!(recap[0].excerpt, "TLBs cache page translations.");
    }

    #[test]
    fn a_page_search_lists_each_page_once_past_the_visits_one_read_returns() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        let text = "Sourdough needs flour and time.";
        visit(&mut store, "https://example.test/rolls", 1, text);
        for now in 2..300 {
            visit(&mut store, "https://example.test/bread", now, text);
        }
        let pages = store
            .pages("sourdough", 3, &RecordingPolicy::default())
            .unwrap();
        let urls: Vec<&str> = pages.iter().map(|(url, _)| url.as_str()).collect();
        assert_eq!(
            urls,
            ["https://example.test/bread", "https://example.test/rolls"]
        );
    }

    #[test]
    fn a_day_exposes_tab_identity_checkpoints_and_pause_history() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        let first = visit(&mut store, "https://example.test/tlb", 12, "TLBs");
        store.checkpoint(13, true, &[first]).unwrap();
        store.record_pause(14, true).unwrap();
        store.record_pause(19, false).unwrap();
        let day = store.day(10, 20).unwrap();
        assert_eq!(day.visits[0].tab.as_deref(), Some("session-tab"));
        assert_eq!(day.checkpoints[0].2, vec![first]);
        assert_eq!(day.pauses, vec![(14, Some(19))]);
        assert_eq!(
            store.capture(first).unwrap().as_deref(),
            Some(&b"fixture capture"[..])
        );
        assert!(store.usage().unwrap().pictures > 0);
    }

    #[test]
    fn deletes_visits_events_checkpoint_entries_and_search_hits() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        let first = visit(&mut store, "https://first.test/article", 1, "torque");
        let second = visit(&mut store, "https://second.test/article", 2, "torque");
        for event in [
            TabEvent::Open,
            TabEvent::Activate,
            TabEvent::Move,
            TabEvent::Close,
        ] {
            store.record_event(first, 1, event).unwrap();
        }
        assert!(store.checkpoint(10, false, &[first, second]).unwrap());
        assert!(!store.checkpoint(11, false, &[second]).unwrap());
        assert!(store.checkpoint(12, true, &[second]).unwrap());
        assert!(
            store
                .checkpoint(12 + CHECKPOINT_INTERVAL_MS, false, &[second])
                .unwrap()
        );
        assert_eq!(store.search("torque").unwrap().len(), 2);
        assert_eq!(store.delete(Delete::Site("first.test")).unwrap(), 1);
        assert_eq!(
            store.search("torque").unwrap(),
            vec![(second, "torque".into())]
        );
        assert_eq!(
            store
                .0
                .query_row("SELECT count(*) FROM tab_events", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            store
                .0
                .query_row(
                    "SELECT count(*) FROM checkpoint_tabs WHERE visit = ?",
                    [first],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
        assert_eq!(
            store
                .delete(Delete::TimeRange { start: 2, end: 3 })
                .unwrap(),
            1
        );
        assert!(store.search("torque").unwrap().is_empty());
    }

    #[test]
    fn retention_and_budget_remove_captures_before_text() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        let now = RETENTION_MS + 10;
        visit(&mut store, "https://first.test/", 1, "expired");
        visit(&mut store, "https://first.test/", now - 2, "oldest");
        let kept = visit(&mut store, "https://first.test/", now - 1, "latest");
        Store::trim_content_to(&store.0, now, 12).unwrap();
        assert_eq!(store.search("oldest").unwrap().len(), 1);
        assert_eq!(
            store
                .0
                .query_row("SELECT count(*) FROM visit_captures", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        Store::trim_content_to(&store.0, now, 6).unwrap();
        assert!(store.search("expired OR oldest").unwrap().is_empty());
        assert_eq!(
            store.search("latest").unwrap(),
            vec![(kept, "latest".into())]
        );
        assert_eq!(store.delete(Delete::Site("first.test")).unwrap(), 3);
    }

    #[test]
    fn disk_eviction_counts_sqlite_pages_and_keeps_searchable_text() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        let id = visit(&mut store, "https://first.test/", 1, "retained");
        let limit = Store::content_disk_bytes(&store.0).unwrap();
        store
            .0
            .execute("UPDATE visit_captures SET webp = zeroblob(262144)", [])
            .unwrap();
        assert!(Store::content_disk_bytes(&store.0).unwrap() > limit);
        Store::trim_disk_to(&store.0, limit).unwrap();
        assert!(Store::content_disk_bytes(&store.0).unwrap() <= limit);
        assert_eq!(
            store.search("retained").unwrap(),
            vec![(id, "retained".into())]
        );
    }

    #[test]
    fn capture_width_uses_three_completed_days() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        for day in 1..=3 {
            visit(&mut store, "https://first.test/", day * DAY_MS, "sample");
        }
        assert_eq!(store.capture_width_with_limit(3 * DAY_MS, 1).unwrap(), 640);
        assert_eq!(store.capture_width_with_limit(4 * DAY_MS, 1).unwrap(), 480);
        assert_eq!(
            store.capture_width_with_limit(4 * DAY_MS, 1_000).unwrap(),
            640
        );
    }

    #[test]
    fn text_limit_preserves_utf8() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        let text = format!("{}é tail", "0".repeat(TEXT_LIMIT - 1));
        let id = visit(&mut store, "https://first.test/", 1, &text);
        let stored: String = store
            .0
            .query_row("SELECT body FROM visit_text WHERE rowid = ?", [id], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(stored, &text[..TEXT_LIMIT - 1]);
    }

    #[test]
    fn filters_disallowed_visits_before_writing() {
        let mut store = Store::new(Connection::open_in_memory().unwrap()).unwrap();
        let mut policy = RecordingPolicy::default();
        let visit = Visit {
            url: "https://first.test/article",
            title: "Fixture",
            started_at: 1,
            ended_at: 2,
            active_ms: 1,
            scroll: (0, 0),
            space: None,
            tab: None,
            opener: None,
        };
        let mut record = |policy: &RecordingPolicy, privacy| {
            store
                .record_visit(
                    policy,
                    privacy,
                    &visit,
                    Some("torque"),
                    Some(b"capture"),
                    &[],
                )
                .unwrap()
        };
        assert_eq!(record(&policy, DocumentPrivacy::Cleared), None);
        policy.enabled = true;
        for privacy in [
            DocumentPrivacy::Private,
            DocumentPrivacy::Agent,
            DocumentPrivacy::Sensitive,
            DocumentPrivacy::Unknown,
        ] {
            assert_eq!(record(&policy, privacy), None);
        }
        policy.paused = true;
        assert_eq!(record(&policy, DocumentPrivacy::Cleared), None);
        policy.paused = false;
        policy.skipped_sites.insert("first.test".into());
        assert_eq!(record(&policy, DocumentPrivacy::Cleared), None);
        assert!(store.search("torque").unwrap().is_empty());
        assert_eq!(
            store
                .0
                .query_row("SELECT count(*) FROM visit_captures", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(store.delete(Delete::Site("first.test")).unwrap(), 0);
    }

    #[test]
    fn default_skips_cover_subdomains_and_are_editable() {
        let mut policy = RecordingPolicy {
            enabled: true,
            ..RecordingPolicy::default()
        };
        assert!(!policy.permits("work.slack.com", DocumentPrivacy::Cleared));
        assert!(!policy.permits("work.slack.com.", DocumentPrivacy::Cleared));
        assert!(policy.permits("notslack.com", DocumentPrivacy::Cleared));
        policy.skipped_sites.remove("slack.com");
        assert!(policy.permits("work.slack.com", DocumentPrivacy::Cleared));
    }
}
