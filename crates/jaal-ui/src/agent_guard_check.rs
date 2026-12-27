//! Runs the agent-guard steps of engine/scripts/check-browser-service.ts.
//! The script decides each step: an ordinary tab on the fixture's `/commands`
//! page puts the next command in its title as `agent <n> <json>`, and the
//! answer goes to the log as `browser-service: agent <n> <json>`.

use crate::log;
use jaal_engine::{BrowserLease, Engine, Error, Event, NavAction, TabState, Window};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The guarded leases the script opened, by the name it gave them.
type Leases = Rc<RefCell<BTreeMap<String, BrowserLease>>>;

pub(crate) struct AgentGuardCheck {
    engine: Engine,
    window: Window,
    commands: String,
    last: u64,
    leases: Leases,
}

impl AgentGuardCheck {
    pub(crate) fn start(engine: Engine, base: &str, window: Window) -> Result<Self, Error> {
        let commands = format!("{base}/commands");
        engine.open_tab(window, &commands, false)?;
        Ok(Self {
            engine,
            window,
            commands,
            last: 0,
            leases: Rc::default(),
        })
    }

    pub(crate) fn on_event(&mut self, event: &Event) {
        match event {
            Event::TabState(state) if state.url == self.commands => self.on_title(state),
            Event::BrowserApproval { lease, json } => {
                if let Some(name) = self.name(*lease) {
                    log(&format!("browser-service: agent approval {name} {json}"));
                }
            }
            Event::BrowserLeasePaused(lease) => {
                if let Some(name) = self.name(*lease) {
                    log(&format!("browser-service: agent paused {name}"));
                }
            }
            Event::BrowserLeaseEnded(lease) => {
                if let Some(name) = self.name(*lease) {
                    self.leases.borrow_mut().remove(&name);
                    log(&format!("browser-service: agent ended {name}"));
                }
            }
            _ => {}
        }
    }

    fn name(&self, lease: BrowserLease) -> Option<String> {
        self.leases
            .borrow()
            .iter()
            .find(|(_, held)| **held == lease)
            .map(|(name, _)| name.clone())
    }

    fn on_title(&mut self, state: &TabState) {
        let Some((number, command)) = state
            .title
            .strip_prefix("agent ")
            .and_then(|rest| rest.split_once(' '))
        else {
            return;
        };
        let Ok(number) = number.parse::<u64>() else {
            return;
        };
        // A tab reports its state more than once per title.
        if number <= self.last {
            return;
        }
        self.last = number;
        let result = serde_json::from_str(command)
            .map_err(|_| Error::Invalid)
            .and_then(|command| self.run(number, &command));
        match result {
            Ok(Some(done)) => answer(number, &Ok(done)),
            // The engine's reply answers it.
            Ok(None) => {}
            Err(error) => answer(number, &Err(error)),
        }
    }

    fn run(&self, number: u64, command: &Value) -> Result<Option<Value>, Error> {
        let text = |key: &str| command[key].as_str().ok_or(Error::Invalid);
        let name = text("tab")?;
        if command["do"] == "open" {
            let lease = self.engine.browser_open_leased(self.window, text("url")?)?;
            self.leases.borrow_mut().insert(name.to_owned(), lease);
            return Ok(Some(json!("opened")));
        }
        let lease = *self.leases.borrow().get(name).ok_or(Error::Gone)?;
        match command["do"].as_str() {
            Some("activate") => {
                self.engine.activate_tab(lease.tab)?;
                return Ok(Some(json!("activated")));
            }
            Some("read") => self
                .engine
                .browser_snapshot(lease, move |result| answer(number, &result))?,
            Some("screenshot") => self.engine.browser_screenshot(lease, move |result| {
                let png = result.map(|png| json!(png.starts_with("iVBORw0KGgo")));
                answer(number, &png);
            })?,
            Some("click") => click(self.engine, lease, number, text("name")?)?,
            Some("click_ref") => self.engine.browser_act(
                lease,
                &json!([{"type": "click", "ref": text("ref")?}]),
                move |result| answer(number, &result),
            )?,
            Some("resolve") => {
                let approve = command["approve"].as_bool().ok_or(Error::Invalid)?;
                self.engine
                    .browser_approval_resolve(lease, text("id")?, approve)?;
                return Ok(Some(json!("resolved")));
            }
            Some("supply") => {
                let files = command["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|file| file.as_str().map(str::to_owned))
                    .collect::<Vec<_>>();
                self.engine
                    .browser_upload_supply(lease, text("id")?, &files, move |result| {
                        answer(number, &result.map(|outcome| json!(format!("{outcome:?}"))));
                    })?;
            }
            Some("pause") => {
                self.engine.browser_lease_pause(lease)?;
                return Ok(Some(json!("paused")));
            }
            Some("resume") => {
                let resumed = self.engine.browser_lease_resume(lease)?;
                self.leases.borrow_mut().insert(name.to_owned(), resumed);
                return Ok(Some(json!("resumed")));
            }
            // What the address bar does with the tab the user is on.
            Some("load") => {
                self.engine.load(lease.tab, text("url")?)?;
                return Ok(Some(json!("loading")));
            }
            Some("reload") => {
                self.engine.navigate(lease.tab, NavAction::Reload)?;
                return Ok(Some(json!("reloading")));
            }
            Some("end") => {
                self.engine.browser_lease_end(lease)?;
                return Ok(Some(json!("ended")));
            }
            _ => return Err(Error::Invalid),
        }
        Ok(None)
    }
}

fn click(engine: Engine, lease: BrowserLease, number: u64, name: &str) -> Result<(), Error> {
    let name = name.to_owned();
    engine.browser_snapshot(lease, move |result| {
        let sent = result.and_then(|snapshot| {
            let target = snapshot["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|node| {
                    node["name"] == name.as_str()
                        && matches!(node["role"].as_str(), Some("button" | "link"))
                })
                .and_then(|node| node["ref"].as_str())
                .ok_or(Error::Gone)?;
            engine.browser_act(
                lease,
                &json!([{"type": "click", "ref": target}]),
                move |result| answer(number, &result),
            )
        });
        if let Err(error) = sent {
            answer(number, &Err(error));
        }
    })
}

fn answer(number: u64, result: &Result<Value, Error>) {
    let answer = match result {
        Ok(value) => json!({ "ok": value }),
        Err(error) => json!({ "error": format!("{error:?}") }),
    };
    log(&format!("browser-service: agent {number} {answer}"));
}
