//! Profile-local AI threads. Chromium owns the pages underneath this UI.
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
    model: &str,
    page: Option<(&PageAttachment, Option<&Value>)>,
) -> Value {
    let mut request = json!({
        "method": "ask", "threadId": thread, "space": space,
        "runId": run, "text": prompt, "model": model,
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

/// One model the composer's chip offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ModelChoice {
    /// The provider instance, such as "codex".
    pub provider: String,
    pub provider_name: String,
    /// Empty for the provider's own default.
    pub model: String,
    pub name: String,
}

impl ModelChoice {
    /// What the chip says: "Codex · GPT-5", or just "Codex" for its default.
    pub fn label(&self) -> String {
        if self.model.is_empty() {
            self.provider_name.clone()
        } else {
            format!("{} \u{b7} {}", self.provider_name, self.name)
        }
    }

    /// What the chip and the footer say: the model, or the provider for
    /// its own default.
    pub fn short(&self) -> &str {
        if self.model.is_empty() {
            &self.provider_name
        } else {
            &self.name
        }
    }
}

/// The signed-in providers' models, from the list Settings → AI keeps in
/// `<profile>/jaal-ai/providers.json`, grouped by provider. Without that
/// list, the one provider Ask runs today, on `default_model`; with it and
/// nothing signed in, none. The default comes first.
pub(crate) fn model_choices(profile: Option<&Path>, default_model: &str) -> Vec<ModelChoice> {
    let provider = std::env::var("JAAL_AI_PROVIDER").unwrap_or_else(|_| "codex".into());
    let listed = profile
        .and_then(|profile| std::fs::read(profile.join("jaal-ai").join("providers.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    choices_from(listed.as_ref(), provider, default_model)
}

/// `listed` is providers.json; `provider` is the sidecar's own.
fn choices_from(listed: Option<&Value>, provider: String, default_model: &str) -> Vec<ModelChoice> {
    let mut choices: Vec<ModelChoice> = listed
        .into_iter()
        .flat_map(|list| list["instances"].as_array().into_iter().flatten())
        // docs/ai.md says "ready"; the first Settings build wrote "signedIn".
        .filter(|instance| matches!(instance["status"].as_str(), Some("ready" | "signedIn")))
        .flat_map(|instance| {
            let id = instance["id"].as_str().unwrap_or_default().to_owned();
            let name = instance["name"].as_str().unwrap_or(&id).to_owned();
            instance["models"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |model| {
                    Some(ModelChoice {
                        provider: id.clone(),
                        provider_name: name.clone(),
                        model: model["id"].as_str()?.to_owned(),
                        name: model["name"].as_str()?.to_owned(),
                    })
                })
        })
        .filter(|choice| provider != "fake" || choice.provider == "fake")
        .collect();
    let listed_none = listed.is_some() && provider != "fake";
    if choices.is_empty() && !listed_none {
        choices.push(ModelChoice {
            provider_name: match provider.as_str() {
                "fake" => "Recorded Codex".into(),
                "claude" => "Claude".into(),
                _ => "Codex".into(),
            },
            provider,
            model: default_model.to_owned(),
            name: default_model.to_owned(),
        });
    }
    // Until the user picks, the first ready provider's own default.
    let listed_default = listed
        .into_iter()
        .flat_map(|list| list["instances"].as_array().into_iter().flatten())
        .filter(|instance| matches!(instance["status"].as_str(), Some("ready" | "signedIn")))
        .flat_map(|instance| instance["models"].as_array().into_iter().flatten())
        .find(|model| model["default"] == true)
        .and_then(|model| model["id"].as_str());
    let default_model = if default_model.is_empty() {
        listed_default.unwrap_or_default()
    } else {
        default_model
    };
    if let Some(at) = choices
        .iter()
        .position(|choice| !default_model.is_empty() && choice.model == default_model)
    {
        // The default's provider first, its other models after it.
        let default = choices.remove(at);
        let provider = default.provider.clone();
        choices.insert(0, default);
        choices[1..].sort_by_key(|choice| choice.provider != provider);
    }
    choices
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Thread {
    pub id: String,
    pub space: u64,
    pub title: String,
    pub provider: String,
    pub closed: bool,
}

#[derive(Default)]
pub(crate) struct Transcript {
    pub messages: Vec<(String, String)>,
    pub approvals: Vec<Approval>,
    pub status: String,
    pub error: Option<String>,
}

pub(crate) struct Approval {
    pub id: String,
    pub title: String,
    pub detail: String,
}

pub(crate) struct Ai {
    profile: Option<PathBuf>,
    #[cfg(windows)]
    db: Option<rusqlite::Connection>,
    #[cfg(windows)]
    revision: i64,
    pub threads: Vec<Thread>,
}

pub(crate) fn id() -> String {
    #[cfg(windows)]
    return uuid::Uuid::new_v4().to_string();
    #[cfg(not(windows))]
    String::new()
}

/// Ask the providers for status without opening their credential stores or
/// keeping account details in the browser profile.
pub(crate) fn login_status() -> (String, String) {
    fn output(program: &str, args: &[&str]) -> Option<std::process::Output> {
        // Resolve the installed CLI explicitly. The browser's working
        // directory can be the folder a document was opened from.
        let path = std::env::var_os("PATH")?;
        let executable = std::env::split_paths(&path)
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join(program))
            .find(|file| file.is_file())?;
        let mut command = std::process::Command::new(executable);
        command.args(args).stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.output().ok()
    }
    #[cfg(windows)]
    let codex = output("codex.exe", &["login", "status"])
        .or_else(|| output("codex.cmd", &["login", "status"]));
    #[cfg(not(windows))]
    let codex = output("codex", &["login", "status"]);
    let codex = match codex {
        Some(result) if result.status.success() => {
            if [result.stdout, result.stderr].iter().any(|stream| {
                String::from_utf8_lossy(stream)
                    .to_lowercase()
                    .contains("chatgpt")
            }) {
                "Signed in with ChatGPT"
            } else {
                "ChatGPT sign-in needed"
            }
        }
        Some(_) => "Sign in with codex login",
        None => "Codex CLI unavailable",
    };
    #[cfg(windows)]
    let claude = output("claude.exe", &["auth", "status"])
        .or_else(|| output("claude.cmd", &["auth", "status"]));
    #[cfg(not(windows))]
    let claude = output("claude", &["auth", "status"]);
    let claude =
        match claude.and_then(|result| serde_json::from_slice::<Value>(&result.stdout).ok()) {
            Some(status) if status["loggedIn"].as_bool() == Some(true) => {
                "CLI signed in · Integration pending"
            }
            Some(_) => "CLI signed out · Integration pending",
            None => "Integration pending",
        };
    (codex.into(), claude.into())
}

impl Ai {
    pub fn new(profile: Option<&Path>) -> Self {
        let mut this = Self {
            profile: profile.map(Path::to_owned),
            #[cfg(windows)]
            db: None,
            #[cfg(windows)]
            revision: -1,
            threads: Vec::new(),
        };
        this.refresh();
        this
    }

    pub fn available(&self) -> bool {
        cfg!(windows) && self.profile.is_some()
    }

    pub fn models(&self, default_model: &str) -> Vec<ModelChoice> {
        model_choices(self.profile.as_deref(), default_model)
    }

    pub fn send(&self, request: Value) -> oneshot::Receiver<Result<(), String>> {
        #[cfg(windows)]
        if let Some(profile) = &self.profile {
            return windows::send(profile, request);
        }
        let _ = request;
        let (send, receive) = oneshot::channel();
        let _ = send.send(Err("Ask needs a regular Windows profile.".into()));
        receive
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_model_chip_offers_signed_in_models_by_provider_default_first() {
        let listed = json!({ "version": 1, "instances": [
            { "id": "codex", "name": "Codex", "status": "signedIn", "models": [
                { "id": "gpt-5", "name": "GPT-5" },
                { "id": "gpt-5-mini", "name": "GPT-5 mini" },
            ]},
            { "id": "claude", "name": "Claude", "status": "ready", "models": [
                { "id": "opus", "name": "Opus", "default": true },
                { "id": "sonnet", "name": "Sonnet" },
            ]},
            { "id": "gemini", "name": "Gemini", "status": "signed_out", "models": [
                { "id": "pro", "name": "Pro" },
            ]},
        ]});
        let names = |default: &str| -> Vec<String> {
            choices_from(Some(&listed), "codex".into(), default)
                .iter()
                .map(ModelChoice::label)
                .collect()
        };
        assert_eq!(
            names("sonnet"),
            [
                "Claude \u{b7} Sonnet",
                "Claude \u{b7} Opus",
                "Codex \u{b7} GPT-5",
                "Codex \u{b7} GPT-5 mini",
            ]
        );
        // Before any pick, the first ready provider's own default.
        assert_eq!(names("")[0], "Claude \u{b7} Opus");
        // A list with nothing signed in offers nothing: Ask says to connect.
        let signed_out = json!({ "version": 1, "instances": [
            { "id": "codex", "name": "Codex", "status": "signedOut", "models": [] },
        ]});
        assert!(choices_from(Some(&signed_out), "codex".into(), "").is_empty());
        // No list yet: the sidecar's provider on the default model.
        let fallback = choices_from(None, "codex".into(), "gpt-5");
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].short(), "gpt-5");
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
        let request = ask_request(
            "thread",
            1,
            "run",
            "Summarize this page",
            "test-model",
            Some((&page, Some(&snapshot))),
        );

        assert_eq!(request["text"], "Summarize this page");
        assert_eq!(request["model"], "test-model");
        assert_eq!(request["page"]["url"], "https://example.org/article");
        assert_eq!(request["page"]["title"], "Example article");
        assert_eq!(
            request["page"]["text"],
            "The page heading\nThe page's main text."
        );
    }
}
