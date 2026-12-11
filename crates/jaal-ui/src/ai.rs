//! Profile-local AI threads. Chromium owns the pages underneath this UI.
pub(crate) mod model_menu;
pub(crate) mod providers;
#[cfg(windows)]
mod windows;

use std::path::{Path, PathBuf};

use futures::channel::oneshot;
use serde_json::{Value, json};

#[derive(Clone)]
pub(crate) struct PageAttachment {
    pub url: String,
    pub title: String,
}

pub(crate) fn ask_request(
    thread: &str,
    space: u64,
    run: &str,
    prompt: &str,
    choice: &providers::Choice,
    page: Option<(&PageAttachment, Option<&Value>)>,
) -> Value {
    let mut request = json!({
        "method": "ask", "threadId": thread, "space": space, "runId": run,
        "text": prompt, "provider": choice.provider, "model": choice.model,
    });
    if let Some((page, snapshot)) = page {
        request["page"] = page_json(page, snapshot);
    }
    request
}

/// Several tabs for one Ask, as `@` and the This tab chip give them, each
/// with the readable text of its snapshot.
pub(crate) fn attach_pages(request: &mut Value, pages: &[(PageAttachment, Option<Value>)]) {
    request["pages"] = pages
        .iter()
        .map(|(page, snapshot)| page_json(page, snapshot.as_ref()))
        .collect();
}

fn page_json(page: &PageAttachment, snapshot: Option<&Value>) -> Value {
    let mut text = String::new();
    let nodes = snapshot.and_then(|snapshot| snapshot["nodes"].as_array());
    for node in nodes.into_iter().flatten() {
        // StaticText carries the readable words without the duplicate
        // InlineTextBox fragments or the values of form controls.
        if node["role"] != "StaticText" {
            continue;
        }
        let Some(name) = node["name"].as_str() else {
            continue;
        };
        let remaining = 12_000usize.saturating_sub(text.len());
        if remaining < 5 {
            break;
        }
        let end = name.floor_char_boundary(remaining - 1);
        let line = name[..end].split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&line);
        }
    }
    json!({ "url": page.url, "title": page.title, "text": text })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Thread {
    pub id: String,
    pub space: u64,
    pub title: String,
    pub provider: String,
    pub closed: bool,
}

impl Thread {
    pub fn owner_key(&self) -> Option<[u8; 16]> {
        u128::from_str_radix(&self.id.replace('-', ""), 16)
            .ok()
            .map(u128::to_be_bytes)
    }
}

#[derive(Default)]
pub(crate) struct Transcript {
    pub messages: Vec<(String, String)>,
    pub approvals: Vec<Approval>,
    pub browser: Vec<crate::thread_browser_view::TabWork>,
    pub browser_step: Option<String>,
    pub status: String,
    pub error: Option<String>,
}

/// One run's outcome, without the rest of its thread.
#[cfg(windows)]
pub(crate) struct RunResult {
    pub status: String,
    pub error: Option<String>,
    /// The agent's replies in this run.
    pub text: String,
}

pub(crate) struct Approval {
    pub id: String,
    pub title: String,
    pub detail: String,
}

pub(crate) struct Ai {
    profile: Option<PathBuf>,
    #[cfg(all(test, feature = "mock-test"))]
    pub(crate) requests: Option<std::cell::RefCell<Vec<Value>>>,
    /// The event streams of runs the test backend accepted. jaal-ai keeps
    /// each open until its run ends, and a run whose stream closes ends.
    #[cfg(all(test, feature = "mock-test"))]
    pub(crate) browser_events:
        std::cell::RefCell<Vec<futures::channel::mpsc::UnboundedSender<Value>>>,
    #[cfg(windows)]
    db: Option<rusqlite::Connection>,
    #[cfg(windows)]
    revision: i64,
    pub threads: Vec<Thread>,
    /// An Ask sent with no provider; it goes once Settings closes with one.
    pub pending_ask: Option<(String, crate::command_bar::ask::AskContext)>,
    /// The thread page New thread opened, by id, with what its first ask
    /// takes; it starts when its prompt is sent.
    pub unstarted: Option<(String, crate::command_bar::ask::AskContext)>,
}

pub(crate) fn id() -> String {
    #[cfg(windows)]
    return uuid::Uuid::new_v4().to_string();
    #[cfg(not(windows))]
    String::new()
}

pub(crate) fn is_web_page(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

impl Ai {
    pub fn new(
        profile: Option<&Path>,
        settings: &crate::settings::AiSettings,
        private: bool,
    ) -> Self {
        let mut this = Self {
            profile: profile.map(Path::to_owned),
            #[cfg(all(test, feature = "mock-test"))]
            requests: None,
            #[cfg(all(test, feature = "mock-test"))]
            browser_events: Default::default(),
            #[cfg(windows)]
            db: None,
            #[cfg(windows)]
            revision: -1,
            threads: Vec::new(),
            pending_ask: None,
            unstarted: None,
        };
        this.refresh();
        if !private
            && this.available()
            && settings.threads_on()
            && settings.is_enabled(&settings.provider)
        {
            drop(this.send(json!({
                "method": "warm", "provider": settings.provider, "model": settings.model(&settings.provider),
            })));
        }
        this
    }

    pub fn available(&self) -> bool {
        #[cfg(all(test, feature = "mock-test"))]
        if self.requests.is_some() {
            return true;
        }
        cfg!(windows) && self.profile.is_some()
    }

    pub fn send(&self, request: Value) -> oneshot::Receiver<Result<Value, String>> {
        #[cfg(all(test, feature = "mock-test"))]
        if let Some(requests) = &self.requests {
            requests.borrow_mut().push(request);
            let (send, receive) = oneshot::channel();
            let _ = send.send(Ok(Value::Null));
            return receive;
        }
        #[cfg(windows)]
        if let Some(profile) = &self.profile {
            return windows::send(profile, request, None);
        }
        let _ = request;
        let (send, receive) = oneshot::channel();
        let _ = send.send(Err("Ask needs a regular Windows profile.".into()));
        receive
    }

    pub fn send_with_browser_events(
        &self,
        request: Value,
        events: futures::channel::mpsc::UnboundedSender<Value>,
    ) -> oneshot::Receiver<Result<Value, String>> {
        #[cfg(windows)]
        if let Some(profile) = &self.profile {
            return windows::send(profile, request, Some(events));
        }
        #[cfg(all(test, feature = "mock-test"))]
        if self.requests.is_some() {
            self.browser_events.borrow_mut().push(events);
            return self.send(request);
        }
        drop(events);
        self.send(request)
    }

    /// Stops jaal-ai when the user turns AI off. A running reply ends as
    /// failed, as when the process exits.
    pub fn stop(&self) {
        #[cfg(windows)]
        if let Some(profile) = &self.profile {
            windows::stop(profile);
        }
    }

    pub fn profile(&self) -> Option<&Path> {
        self.profile.as_deref()
    }

    pub fn refresh(&mut self) -> bool {
        #[cfg(windows)]
        {
            if self.db.is_none()
                && let Some(profile) = &self.profile
            {
                self.db = rusqlite::Connection::open_with_flags(
                    profile.join("jaal-ai").join("jaal-ai.sqlite"),
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .ok();
                if let Some(db) = &self.db {
                    let _ = db.busy_timeout(std::time::Duration::ZERO);
                }
            }
            let Some(db) = &self.db else { return false };
            let Ok(revision) = db.pragma_query_value(None, "data_version", |row| row.get(0)) else {
                return false;
            };
            if self.revision == revision {
                return false;
            }
            let threads = (|| -> rusqlite::Result<Vec<Thread>> {
                let mut query = db.prepare(
                    "SELECT id,space,title,provider,closed FROM threads ORDER BY rowid DESC",
                )?;
                query
                    .query_map([], |row| {
                        Ok(Thread {
                            id: row.get(0)?,
                            space: row.get(1)?,
                            title: row.get(2)?,
                            provider: row.get(3)?,
                            closed: row.get(4)?,
                        })
                    })?
                    .collect()
            })();
            if let Ok(threads) = threads {
                self.revision = revision;
                self.threads = threads;
                return true;
            }
        }
        false
    }

    /// The thread's last run, from whoever started it.
    #[cfg(windows)]
    pub fn latest_run(&self, thread: &str) -> Result<Option<String>, String> {
        let Some(db) = &self.db else { return Ok(None) };
        read_latest_run(db, thread).map_err(|error| error.to_string())
    }

    /// None while jaal-ai hasn't stored the run, or when a read failed.
    #[cfg(windows)]
    pub fn run_result(&self, thread: &str, run: &str) -> Option<RunResult> {
        read_run(self.db.as_ref()?, thread, run).ok()
    }

    pub fn transcript(&self, id: &str) -> Transcript {
        #[cfg(windows)]
        if let Some(db) = &self.db {
            let read = || -> rusqlite::Result<Transcript> {
                let mut messages = db.prepare(
                    "SELECT m.role,m.text FROM messages m JOIN runs r ON r.id=m.run_id
                     WHERE r.thread_id=? ORDER BY m.rowid",
                )?;
                let messages = messages
                    .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                let mut approvals = db.prepare(
                    "SELECT a.id,a.title,a.detail FROM approvals a JOIN runs r ON r.id=a.run_id
                     WHERE r.thread_id=? ORDER BY a.rowid",
                )?;
                let approvals = approvals
                    .query_map([id], |row| {
                        Ok(Approval {
                            id: row.get(0)?,
                            title: row.get(1)?,
                            detail: row.get(2)?,
                        })
                    })?
                    .collect::<rusqlite::Result<_>>()?;
                let (status, error) = db.query_row(
                    "SELECT status,error FROM runs WHERE thread_id=? ORDER BY rowid DESC LIMIT 1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                Ok(Transcript {
                    messages,
                    approvals,
                    browser: Vec::new(),
                    browser_step: None,
                    status,
                    error,
                })
            };
            return read().unwrap_or_default();
        }
        let _ = id;
        Transcript::default()
    }
}

#[cfg(windows)]
fn read_latest_run(db: &rusqlite::Connection, thread: &str) -> rusqlite::Result<Option<String>> {
    db.prepare("SELECT id FROM runs WHERE thread_id=? ORDER BY rowid DESC LIMIT 1")?
        .query_map([thread], |row| row.get(0))?
        .next()
        .transpose()
}

#[cfg(windows)]
fn read_run(db: &rusqlite::Connection, thread: &str, run: &str) -> rusqlite::Result<RunResult> {
    let mut replies =
        db.prepare("SELECT text FROM messages WHERE run_id=? AND role='assistant' ORDER BY rowid")?;
    let replies = replies
        .query_map([run], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    db.query_row(
        "SELECT status,error FROM runs WHERE id=? AND thread_id=?",
        [run, thread],
        |row| {
            Ok(RunResult {
                status: row.get(0)?,
                error: row.get(1)?,
                text: replies.join("\n"),
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(windows)]
    #[test]
    fn a_run_result_leaves_out_the_users_later_replies() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE runs (id TEXT PRIMARY KEY, thread_id TEXT, status TEXT, error TEXT);
             CREATE TABLE messages (run_id TEXT, item_id TEXT, role TEXT, text TEXT);
             INSERT INTO runs VALUES ('z-mine','t','completed',NULL),('a-users','t','running',NULL);
             INSERT INTO messages VALUES ('z-mine','1','user','Find the price'),
               ('z-mine','2','assistant','It is'),('z-mine','3','assistant','$12'),
               ('a-users','4','assistant','Your bank balance');",
        )
        .unwrap();
        let mine = read_run(&db, "t", "z-mine").unwrap();
        assert_eq!(mine.text, "It is\n$12");
        assert_eq!(mine.status, "completed");
        let latest = read_latest_run(&db, "t").unwrap();
        assert_eq!(latest.as_deref(), Some("a-users"), "in order of start");
        assert_eq!(read_latest_run(&db, "another thread").unwrap(), None);
        assert!(read_run(&db, "another thread", "z-mine").is_err());
    }

    #[test]
    fn ask_request_includes_readable_page_content() {
        let snapshot = json!({"nodes": [
            {"role": "heading", "name": "The page heading"},
            {"role": "StaticText", "name": "The page heading"},
            {"role": "InlineTextBox", "name": "The page heading"},
            {"role": "StaticText", "name": "The page's   main text."},
            {"role": "textbox", "value": "Private form input"}
        ]});
        let page = PageAttachment {
            url: "https://example.org/article".into(),
            title: "Example article".into(),
        };
        let choice = providers::Choice {
            provider: "claude".into(),
            model: "test-model".into(),
        };
        let request = ask_request(
            "thread",
            1,
            "run",
            "Summarize this page",
            &choice,
            Some((&page, Some(&snapshot))),
        );

        assert_eq!(request["text"], "Summarize this page");
        assert_eq!(request["provider"], "claude");
        assert_eq!(request["model"], "test-model");
        assert_eq!(request["page"]["url"], "https://example.org/article");
        assert_eq!(request["page"]["title"], "Example article");
        assert_eq!(
            request["page"]["text"],
            "The page heading\nThe page's main text."
        );
    }
}
