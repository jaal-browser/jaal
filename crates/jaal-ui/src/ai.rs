//! Profile-local AI threads. Chromium owns the pages underneath this UI.
#[cfg(feature = "mock")]
pub(crate) mod demo;
pub(crate) mod model_menu;
pub(crate) mod picker;
pub(crate) mod providers;
pub(crate) mod tools;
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

/// One page as the model reads it: its address, title and readable text.
pub(crate) fn page_json(page: &PageAttachment, snapshot: Option<&Value>) -> Value {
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Thread {
    pub id: String,
    pub space: u64,
    pub title: String,
    pub provider: String,
    pub closed: bool,
    /// The model its last run used, empty for the provider's default.
    pub model: String,
    /// The effort its last run was sent with, None when none was kept.
    pub effort: Option<String>,
    pub activity: Activity,
}

/// Where a thread's latest run stands, for its sidebar row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Activity {
    pub run: String,
    /// running, completed, interrupted, cancelled or failed.
    pub status: String,
    /// The step running now, which the row shows under its title.
    pub step: Option<String>,
    /// Approvals and questions waiting for the user.
    pub waiting: usize,
}

impl Activity {
    pub fn running(&self) -> bool {
        self.status == "running"
    }
}

impl Thread {
    pub fn owner_key(&self) -> Option<[u8; 16]> {
        thread_owner(&self.id)
    }
}

pub(crate) fn thread_owner(id: &str) -> Option<[u8; 16]> {
    u128::from_str_radix(&id.replace('-', ""), 16)
        .ok()
        .map(u128::to_be_bytes)
}

#[derive(Default)]
pub(crate) struct Transcript {
    pub turns: Vec<Turn>,
    pub approvals: Vec<Approval>,
    pub browser: Vec<crate::thread_browser_view::TabWork>,
    pub browser_step: Option<String>,
    /// The latest turn's status, empty before the first one starts.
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

/// One run: what the user asked, the steps the agent took, and its reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Turn {
    pub run: String,
    pub prompt: String,
    /// What the user added while it ran.
    pub steers: Vec<String>,
    pub steps: Vec<Step>,
    pub reply: String,
    /// What a tool handed back on the user's behalf: Rewind's pages and
    /// browser actions, each its own row rather than part of the reply.
    pub receipts: Vec<Receipt>,
    pub status: String,
    pub error: Option<String>,
    pub sent: Option<Sent>,
    /// When it started, in Unix milliseconds; 0 in stores older than that.
    pub started: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub title: String,
    pub url: Option<String>,
    /// running, completed or failed.
    pub status: String,
}

/// The exact text that left the device for one run, and the pages in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct Sent {
    /// The lab it ran on, since a thread can switch. Empty in older stores.
    #[serde(default)]
    pub provider: String,
    pub model: String,
    /// None on runs from before it was kept, and for models without levels.
    pub effort: Option<String>,
    pub text: String,
    pub pages: Vec<SentPage>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub(crate) struct SentPage {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Receipt {
    /// Its place among the thread's messages, which keys what is expanded.
    pub index: usize,
    /// "rewind" or "browser".
    pub role: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Approval {
    pub id: String,
    pub title: String,
    pub detail: String,
}

/// A run as the store keeps it: id, status, error, the sent record and
/// when it started.
#[cfg(any(windows, test))]
type RunRow = (String, String, Option<String>, Option<String>, i64);
/// A message: its run, item id, role and text. Stores older than item ids
/// give an empty one.
#[cfg(any(windows, test))]
type MessageRow = (String, String, String, String);

/// Messages, steps and runs as the store keeps them, in order, folded into
/// turns. The first user message of a run is its prompt; later ones are
/// what the user steered with.
#[cfg(any(windows, test))]
fn turns(runs: Vec<RunRow>, messages: Vec<MessageRow>, steps: Vec<(String, Step)>) -> Vec<Turn> {
    let mut turns: Vec<Turn> = runs
        .into_iter()
        .map(|(run, status, error, sent, started)| Turn {
            sent: sent.and_then(|sent| serde_json::from_str(&sent).ok()),
            run,
            status,
            error,
            started,
            ..Turn::default()
        })
        .collect();
    let find = |run: &str| turns.iter().position(|turn| turn.run == run);
    let mut placed = Vec::new();
    for (index, (run, item, role, text)) in messages.into_iter().enumerate() {
        if let Some(at) = find(&run) {
            placed.push((at, index, item, role, text));
        }
    }
    let steps: Vec<(usize, Step)> = steps
        .into_iter()
        .filter_map(|(run, step)| Some((find(&run)?, step)))
        .collect();
    for (at, index, item, role, text) in placed {
        let turn = &mut turns[at];
        let first = if item.is_empty() {
            turn.prompt.is_empty()
        } else {
            item == turn.run
        };
        match role.as_str() {
            "user" if first => turn.prompt = text,
            "user" => turn.steers.push(text),
            "rewind" | "browser" => turn.receipts.push(Receipt { index, role, text }),
            _ if turn.reply.is_empty() => turn.reply = text,
            _ => {
                turn.reply.push_str("\n\n");
                turn.reply.push_str(&text);
            }
        }
    }
    for (at, step) in steps {
        turns[at].steps.push(step);
    }
    turns
}

pub(crate) struct Ai {
    profile: Option<PathBuf>,
    /// Made-up threads for jaal-mock, which has no profile or sidecar.
    #[cfg(feature = "mock")]
    demo: bool,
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
    /// Threads whose agent may not browse, though Settings › AI lets
    /// agents browse: "Can browse the web" off in the thread's picker.
    pub browse_off: std::collections::HashSet<String>,
    /// Follow-ups typed while Claude works, by thread. They live here, not
    /// on the thread page, so they still send if the page closes.
    pub queued: std::collections::HashMap<String, Queued>,
    /// When the user last answered a question, in a thread or over a tab.
    pub answered: Option<std::time::Instant>,
}

/// Follow-ups waiting for a Claude turn to end. Claude takes no steering, so
/// they go together as the next turn.
#[derive(Clone, Default)]
pub(crate) struct Queued {
    pub texts: Vec<String>,
    pub attachments: Vec<crate::prompt_input::Attachment>,
    pub pick: Option<picker::ModelPick>,
    /// "Send now": the turn was stopped for these, so they go when it
    /// ends however it ends.
    pub now: bool,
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
    /// Open threads live in Today; the Library keeps the closed ones.
    /// While AI is off Today shows no threads, so the Library keeps them all.
    pub(crate) fn library_threads(&self, threads_on: bool) -> Vec<Thread> {
        self.threads
            .iter()
            .filter(|thread| thread.closed || !threads_on)
            // An outside session has no page to open.
            .filter(|thread| thread.provider != "outside")
            .cloned()
            .collect()
    }

    pub fn new(
        profile: Option<&Path>,
        settings: &crate::settings::AiSettings,
        private: bool,
    ) -> Self {
        let mut this = Self {
            profile: profile.map(Path::to_owned),
            #[cfg(feature = "mock")]
            demo: false,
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
            queued: std::collections::HashMap::new(),
            answered: None,
            browse_off: std::collections::HashSet::new(),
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

    #[cfg(feature = "mock")]
    pub fn demo(space: u64) -> Self {
        let mut this = Self::new(None, &crate::settings::AiSettings::default(), true);
        this.demo = true;
        this.threads = demo::threads(space);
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
            // Each thread with its latest run, the step running in it and
            // what waits for the user. A store from before steps were kept
            // has no steps table or model column until jaal-ai next starts;
            // its threads read without them.
            let read = |query: &str| -> rusqlite::Result<Vec<Thread>> {
                db.prepare(query)?
                    .query_map([], |row| {
                        Ok(Thread {
                            id: row.get(0)?,
                            space: row.get(1)?,
                            title: row.get(2)?,
                            provider: row.get(3)?,
                            closed: row.get(4)?,
                            model: row.get(5)?,
                            activity: Activity {
                                run: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
                                status: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                                step: row.get(8)?,
                                waiting: row.get::<_, i64>(9)?.max(0) as usize,
                            },
                            effort: row.get(10)?,
                        })
                    })?
                    .collect()
            };
            let threads = read(
                "SELECT t.id,t.space,t.title,t.provider,t.closed,coalesce(t.model,''),r.id,r.status,
                   (SELECT s.title FROM steps s WHERE s.run_id=r.id AND s.status='running'
                    ORDER BY s.rowid DESC LIMIT 1),
                   (SELECT count(*) FROM approvals a WHERE a.run_id=r.id),
                   json_extract(r.sent,'$.effort')
                 FROM threads t LEFT JOIN runs r
                   ON r.rowid=(SELECT max(rowid) FROM runs WHERE thread_id=t.id)
                 ORDER BY t.rowid DESC",
            )
            .or_else(|_| {
                read(
                    "SELECT t.id,t.space,t.title,t.provider,t.closed,'',r.id,r.status,NULL,0,NULL
                     FROM threads t LEFT JOIN runs r
                       ON r.rowid=(SELECT max(rowid) FROM runs WHERE thread_id=t.id)
                     ORDER BY t.rowid DESC",
                )
            });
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
        #[cfg(feature = "mock")]
        if self.demo {
            return demo::transcript(id);
        }
        #[cfg(windows)]
        if let Some(db) = &self.db {
            let read = || -> rusqlite::Result<Transcript> {
                let runs = db
                    .prepare(
                        "SELECT id,status,error,sent,started FROM runs WHERE thread_id=? ORDER BY rowid",
                    )
                    .or_else(|_| {
                        db.prepare(
                            "SELECT id,status,error,sent,0 FROM runs WHERE thread_id=? ORDER BY rowid",
                        )
                    })
                    .or_else(|_| {
                        db.prepare(
                            "SELECT id,status,error,NULL,0 FROM runs WHERE thread_id=? ORDER BY rowid",
                        )
                    })?
                    .query_map([id], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let messages = db
                    .prepare(
                        "SELECT m.run_id,m.item_id,m.role,m.text FROM messages m
                         JOIN runs r ON r.id=m.run_id WHERE r.thread_id=? ORDER BY m.rowid",
                    )
                    .or_else(|_| {
                        db.prepare(
                            "SELECT m.run_id,'',m.role,m.text FROM messages m
                             JOIN runs r ON r.id=m.run_id WHERE r.thread_id=? ORDER BY m.rowid",
                        )
                    })?
                    .query_map([id], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let steps = (|| {
                    db.prepare(
                        "SELECT s.run_id,s.title,s.url,s.status FROM steps s
                         JOIN runs r ON r.id=s.run_id WHERE r.thread_id=? ORDER BY s.rowid",
                    )?
                    .query_map([id], |row| {
                        Ok((
                            row.get(0)?,
                            Step {
                                title: row.get(1)?,
                                url: row.get(2)?,
                                status: row.get(3)?,
                            },
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()
                })()
                .unwrap_or_default();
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
                let turns = turns(runs, messages, steps);
                let last = turns.last().cloned().unwrap_or_default();
                Ok(Transcript {
                    turns,
                    approvals,
                    browser: Vec::new(),
                    browser_step: None,
                    status: last.status,
                    error: last.error,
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
    fn stored_rows_fold_into_turns_with_steps_steers_and_what_was_sent() {
        let s = |text: &str| text.to_owned();
        let step = |title: &str, status: &str| Step {
            title: title.into(),
            url: None,
            status: status.into(),
        };
        let sent = r#"{"model":"gpt-6.2-sol","text":"Q1 and a page","pages":[{"title":"Pricing","url":"https://vercel.com/pricing"}]}"#;
        let turns = turns(
            vec![
                (s("r1"), s("completed"), None, Some(s(sent)), 0),
                (s("r2"), s("running"), None, None, 0),
            ],
            vec![
                (s("r1"), s("r1"), s("user"), s("Q1")),
                (s("r1"), s("reply"), s("assistant"), s("A1")),
                (s("r2"), s("r2"), s("user"), s("Q2")),
                (s("r2"), s("x"), s("user"), s("Shorter, please")),
                (s("r2"), s("a"), s("assistant"), s("One")),
                (s("r2"), s("b"), s("assistant"), s("Two")),
                (s("gone"), s("gone"), s("user"), s("Not in any run")),
            ],
            vec![
                (s("r1"), step("Read vercel.com", "completed")),
                (s("r2"), step("Searching the web", "running")),
            ],
        );
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].prompt, "Q1");
        assert_eq!(turns[0].reply, "A1");
        assert_eq!(turns[0].steps, [step("Read vercel.com", "completed")]);
        let sent = turns[0].sent.as_ref().expect("the sent record parses");
        assert_eq!(
            (sent.model.as_str(), sent.text.as_str()),
            ("gpt-6.2-sol", "Q1 and a page")
        );
        assert_eq!(sent.pages[0].url, "https://vercel.com/pricing");
        assert_eq!(turns[1].prompt, "Q2");
        assert_eq!(turns[1].steers, ["Shorter, please"]);
        assert_eq!(turns[1].reply, "One\n\nTwo");
        assert_eq!(turns[1].status, "running");
        assert_eq!(turns[1].sent, None);
    }

    #[test]
    fn rows_without_item_ids_take_the_first_user_message_as_the_prompt() {
        let s = |text: &str| text.to_owned();
        let turns = turns(
            vec![(s("run"), s("completed"), None, None, 0)],
            vec![
                (
                    s("run"),
                    String::new(),
                    s("user"),
                    s("What is in the fixture?"),
                ),
                (s("run"), String::new(), s("assistant"), s("Notes.")),
                (s("run"), String::new(), s("user"), s("And more?")),
            ],
            Vec::new(),
        );
        assert_eq!(turns[0].prompt, "What is in the fixture?");
        assert_eq!(turns[0].steers, ["And more?"]);
        assert_eq!(turns[0].reply, "Notes.");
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
