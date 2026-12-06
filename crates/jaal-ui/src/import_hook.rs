//! A test hook for importing from other browsers (ABI 1.12), for
//! engine/scripts/check-import.ts. The setup window that will use the import
//! calls isn't built yet; this drives them the way it will and writes what
//! comes back to `JAAL_UI_LOG`.
//!
//! `JAAL_UI_IMPORT` holds a JSON list of steps, run in order after a scan:
//! - `{"browser": "chrome", "profile": "Default", "items": ["bookmarks"]}`
//!   imports, as `Engine::start_import`. With `"expect": "Invalid"` the
//!   engine must refuse it with that error, logged as "rejected as expected";
//! - `{"passwords_csv": "C:\\...csv"}` imports a password file;
//! - `{"suggest": "text"}` asks the address bar for suggestions, so a check
//!   can see imported bookmarks, history and the search engine in them;
//! - `{"quit": true}` quits, so the profile's files are written out.
//!
//! It runs only with `JAAL_IMPORT_ROOTS` set: a check must never read the
//! developer's own browsers.

#[cfg(target_os = "windows")]
use crate::log;
use jaal_engine::ImportWhat;
#[cfg(target_os = "windows")]
use jaal_engine::{Engine, Event, Window};
#[cfg(target_os = "windows")]
use std::cell::Cell;
use std::collections::VecDeque;
#[cfg(target_os = "windows")]
use std::rc::Rc;

enum Step {
    Import {
        browser: String,
        profile: String,
        items: Vec<ImportWhat>,
        /// The error the engine must answer, by its name ("Invalid").
        expect: Option<String>,
    },
    PasswordsCsv(String),
    Suggest(String),
    Quit,
}

#[cfg(target_os = "windows")]
#[derive(PartialEq)]
enum Waiting {
    Nothing,
    Sources,
    Import,
    Suggestions(String),
}

#[cfg(target_os = "windows")]
pub(crate) struct ImportHook {
    engine: Engine,
    // The browser window, once it exists: after setup on a first run.
    window: Rc<Cell<Option<Window>>>,
    steps: VecDeque<Step>,
    waiting: Waiting,
}

fn parse_steps(text: &str) -> Result<VecDeque<Step>, String> {
    let steps: Vec<serde_json::Value> =
        serde_json::from_str(text).map_err(|error| error.to_string())?;
    steps
        .into_iter()
        .map(|step| {
            let text = |key: &str| step.get(key).and_then(|v| v.as_str()).map(String::from);
            if let Some(path) = text("passwords_csv") {
                Ok(Step::PasswordsCsv(path))
            } else if let Some(query) = text("suggest") {
                Ok(Step::Suggest(query))
            } else if step.get("quit").is_some() {
                Ok(Step::Quit)
            } else if let (Some(browser), Some(profile)) = (text("browser"), text("profile")) {
                let items = serde_json::from_value(step.get("items").cloned().unwrap_or_default())
                    .map_err(|error| error.to_string())?;
                Ok(Step::Import {
                    browser,
                    profile,
                    items,
                    expect: text("expect"),
                })
            } else {
                Err(format!("unknown step {step}"))
            }
        })
        .collect()
}

#[cfg(target_os = "windows")]
impl ImportHook {
    /// The hook, when the environment asks for it.
    pub(crate) fn from_env(engine: Engine, window: Rc<Cell<Option<Window>>>) -> Option<Self> {
        let steps = std::env::var("JAAL_UI_IMPORT").ok()?;
        if std::env::var_os("JAAL_IMPORT_ROOTS").is_none_or(|roots| roots.is_empty()) {
            log("ui: import refused: JAAL_IMPORT_ROOTS is not set");
            return None;
        }
        match parse_steps(&steps) {
            Ok(steps) => Some(Self {
                engine,
                window,
                steps,
                waiting: Waiting::Nothing,
            }),
            Err(error) => {
                log(&format!("ui: import steps unreadable: {error}"));
                None
            }
        }
    }

    pub(crate) fn on_event(&mut self, event: &Event) {
        match event {
            Event::Started => {
                self.waiting = Waiting::Sources;
                if let Err(error) = self.engine.scan_imports() {
                    log(&format!("ui: import scan failed: {error}"));
                }
            }
            Event::ImportSourcesReady if self.waiting == Waiting::Sources => {
                match self.engine.import_sources() {
                    Ok(sources) => log(&format!(
                        "ui: import sources: {}",
                        serde_json::to_string(&sources).unwrap_or_default()
                    )),
                    Err(error) => log(&format!("ui: import sources failed: {error}")),
                }
                self.next();
            }
            Event::ImportProgress if self.waiting == Waiting::Import => {
                match self.engine.import_status() {
                    // Each step, so a check can see the progress move.
                    Ok(status) if status.running() => log(&format!(
                        "ui: import progress: {}",
                        serde_json::to_string(&status.items).unwrap_or_default()
                    )),
                    Ok(status) => {
                        log(&format!(
                            "ui: import status: {}",
                            serde_json::to_string(&status).unwrap_or_default()
                        ));
                        self.next();
                    }
                    Err(error) => {
                        log(&format!("ui: import status failed: {error}"));
                        self.next();
                    }
                }
            }
            Event::SuggestionsChanged(window) if Some(*window) == self.window.get() => {
                let window = *window;
                let Waiting::Suggestions(text) = &self.waiting else {
                    return;
                };
                match self.engine.suggestions(window) {
                    Ok(suggestions) if suggestions.done && suggestions.text == *text => {
                        log(&format!(
                            "ui: import suggestions: {}",
                            serde_json::to_string(&suggestions).unwrap_or_default()
                        ));
                        let _ = self.engine.stop_suggesting(window);
                        self.next();
                    }
                    Ok(_) => {}
                    Err(error) => {
                        log(&format!("ui: import suggestions failed: {error}"));
                        self.next();
                    }
                }
            }
            _ => {}
        }
    }

    fn next(&mut self) {
        self.waiting = Waiting::Nothing;
        while let Some(step) = self.steps.pop_front() {
            let started = match &step {
                Step::Import {
                    browser,
                    profile,
                    items,
                    expect,
                } => {
                    let started =
                        self.engine
                            .start_import(self.window.get(), browser, profile, items);
                    match (started, expect) {
                        (Err(error), Some(want)) if error.to_string() == *want => {
                            log(&format!(
                                "ui: import rejected as expected: {browser} {profile}: {error}"
                            ));
                            continue;
                        }
                        (Ok(()), Some(want)) => {
                            log(&format!(
                                "ui: import step failed: {browser} {profile} started, expected {want}"
                            ));
                            Ok(Waiting::Import)
                        }
                        (started, _) => started.map(|()| Waiting::Import),
                    }
                }
                Step::PasswordsCsv(path) => self
                    .engine
                    .import_passwords_csv(self.window.get(), std::path::Path::new(path))
                    .map(|()| Waiting::Import),
                Step::Suggest(text) => match self.window.get() {
                    Some(window) => self
                        .engine
                        .suggest(window, text, text.len(), true)
                        .map(|()| Waiting::Suggestions(text.clone())),
                    None => Err(jaal_engine::Error::Gone),
                },
                Step::Quit => {
                    log("ui: import steps done");
                    self.engine.quit().map(|()| Waiting::Nothing)
                }
            };
            match started {
                Ok(Waiting::Nothing) => return,
                Ok(waiting) => {
                    self.waiting = waiting;
                    return;
                }
                Err(error) => log(&format!("ui: import step failed: {error}")),
            }
        }
        log("ui: import steps done");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_parse_in_order() {
        let steps = parse_steps(
            r#"[{"browser":"chrome","profile":"Profile 1","items":["bookmarks","search_engine"]},
                {"passwords_csv":"C:\\p.csv"},{"suggest":"garden"},{"quit":true}]"#,
        )
        .unwrap();
        assert!(
            matches!(&steps[0], Step::Import { browser, profile, items, expect: None }
            if browser == "chrome" && profile == "Profile 1"
                && *items == [ImportWhat::Bookmarks, ImportWhat::SearchEngine])
        );
        assert!(matches!(&steps[1], Step::PasswordsCsv(path) if path == "C:\\p.csv"));
        assert!(matches!(&steps[2], Step::Suggest(text) if text == "garden"));
        assert!(matches!(steps[3], Step::Quit));
    }

    #[test]
    fn an_import_can_name_the_error_it_expects() {
        let steps = parse_steps(
            r#"[{"browser":"zen","profile":"Locked","items":["passwords"],"expect":"Invalid"}]"#,
        )
        .unwrap();
        assert!(
            matches!(&steps[0], Step::Import { items, expect: Some(want), .. }
            if *items == [ImportWhat::Passwords] && want == "Invalid")
        );
    }

    #[test]
    fn an_unknown_step_or_item_is_refused() {
        assert!(parse_steps(r#"[{"open":"x"}]"#).is_err());
        assert!(
            parse_steps(r#"[{"browser":"chrome","profile":"Default","items":["cookies"]}]"#)
                .is_err()
        );
    }
}
