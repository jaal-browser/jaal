//! The vault's activity log: one JSON line per event, kept 30 days, shown
//! in Settings › Passwords › Agent activity and the thread's receipt.
//!
//! An entry holds names only: the agent, the site's origin, the login's
//! username and what happened. No tool reads this file.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Scope, Status};

pub(crate) const KEEP_SECS: i64 = 30 * DAY_SECS;
const DAY_SECS: i64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    /// An agent asked to sign in and the user was asked.
    Asked,
    Approved,
    Denied,
    /// A fill ran; `status` says how it ended.
    Filled,
    /// A request ended without a fill; `status` says why.
    Refused,
    /// A grant ended: it lapsed, was revoked, or its tab, thread or site
    /// went away.
    GrantEnded,
    Locked,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Entry {
    /// Seconds since the Unix epoch.
    pub at: i64,
    pub kind: Kind,
    /// "Codex", "Claude", or an outside agent's paired name.
    pub agent: String,
    /// The site's origin, never a full URL.
    pub site: String,
    /// The login's username, when the event is about one login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
}

pub(crate) struct Log {
    path: Option<PathBuf>,
    /// Recent entries, newest last, so Settings never reads the disk.
    entries: Vec<Entry>,
}

impl Log {
    pub fn path(profile: &Path) -> PathBuf {
        profile.join("jaal-vault-log.jsonl")
    }

    /// Reads the log and drops what is older than 30 days.
    pub fn open(path: PathBuf, now: i64) -> Self {
        let entries = std::fs::read_to_string(&path)
            .map(|text| {
                text.lines()
                    .filter_map(|line| serde_json::from_str::<Entry>(line).ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut log = Self {
            path: Some(path),
            entries,
        };
        log.prune(now);
        log
    }

    pub fn in_memory() -> Self {
        Self {
            path: None,
            entries: Vec::new(),
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Recent activity: what happened in the 30 days before `now`, newest
    /// first.
    pub fn recent(&self, now: i64) -> impl Iterator<Item = &Entry> {
        let newest = self.entries().iter().rev();
        newest.filter(move |entry| now - entry.at <= KEEP_SECS)
    }

    pub fn append(&mut self, entry: Entry) {
        // A browser can stay open for longer than the log keeps. The spare
        // day means one rewrite of the file a day, not one per entry.
        let oldest = self.entries.first().map_or(entry.at, |oldest| oldest.at);
        if entry.at - oldest > KEEP_SECS + DAY_SECS {
            self.prune(entry.at);
        }
        if let Some(path) = &self.path
            && let Ok(line) = serde_json::to_string(&entry)
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
        {
            let _ = writeln!(file, "{line}");
        }
        self.entries.push(entry);
    }

    /// Keeps 30 days. Rewrites the file only when something went.
    pub fn prune(&mut self, now: i64) {
        let before = self.entries.len();
        self.entries.retain(|entry| now - entry.at <= KEEP_SECS);
        if self.entries.len() == before {
            return;
        }
        if let Some(path) = &self.path {
            let text: String = self
                .entries
                .iter()
                .filter_map(|entry| serde_json::to_string(entry).ok())
                .map(|line| line + "\n")
                .collect();
            let temporary = path.with_extension("jsonl.tmp");
            if std::fs::write(&temporary, text).is_ok() {
                let _ = std::fs::rename(&temporary, path);
            }
        }
    }
}
