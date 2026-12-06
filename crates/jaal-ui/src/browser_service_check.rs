//! Drives the public ABI for engine/scripts/check-browser-service.ts.
//! Only runs with setup skipped and the named loopback fixture open.

use crate::log;
use jaal_engine::{BrowserLease, Engine, Error, Event, Tab};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

type Progress = Rc<RefCell<Option<(BrowserLease, String)>>>;

pub(crate) struct Check {
    engine: Engine,
    first: String,
    next: String,
    started: bool,
    navigating: Progress,
    takeover: Option<BrowserLease>,
}

impl Check {
    pub(crate) fn from_env(engine: Engine, args: &[String]) -> Option<Self> {
        let port = std::env::var("JAAL_UI_BROWSER_SERVICE_CHECK")
            .ok()?
            .parse::<u16>()
            .ok()?;
        args.iter()
            .any(|arg| arg == "--jaal-skip-setup")
            .then(|| Self {
                engine,
                first: format!("http://127.0.0.1:{port}/first"),
                next: format!("http://127.0.0.1:{port}/next"),
                started: false,
                navigating: Rc::default(),
                takeover: None,
            })
    }

    pub(crate) fn on_event(&mut self, event: &Event) {
        match event {
            Event::TabState(state) | Event::TabInserted(state) if !state.loading => {
                if !self.started
                    && state.url == self.first
                    && state.title == "Browser service fixture"
                {
                    self.started = true;
                    check(self.start(state.tab));
                } else if state.url == self.next && state.title == "New fixture document" {
                    let pending = self.navigating.borrow_mut().take();
                    if let Some((lease, old_ref)) = pending {
                        self.takeover = Some(lease);
                        let engine = self.engine;
                        check(engine.browser_snapshot(lease, move |result| {
                            check(check_after_navigation(engine, lease, old_ref, result));
                        }));
                    }
                }
            }
            Event::BrowserLeasePaused(lease) if Some(*lease) == self.takeover => {
                log(&format!("browser-service: paused {}", lease.epoch));
                let refused = self.engine.browser_snapshot(*lease, |_| {
                    log("browser-service: error paused snapshot callback");
                });
                log(&format!("browser-service: paused snapshot {refused:?}"));
                check(self.engine.browser_lease_end(*lease));
            }
            Event::BrowserLeaseEnded(lease) if Some(*lease) == self.takeover => {
                log(&format!("browser-service: ended {}", lease.epoch));
            }
            _ => {}
        }
    }

    fn start(&self, tab: Tab) -> Result<(), Error> {
        let engine = self.engine;
        let lease = engine.browser_lease_start(tab)?;
        for method in [
            "DOMSnapshot.captureSnapshot",
            "Runtime.evaluate",
            "Network.getRequestPostData",
            "Network.getCookies",
            "WebAuthn.enable",
            "Input.dispatchMouseEvent",
        ] {
            let refused = engine.browser_act(lease, &json!({"method": method}), |_| {
                log("browser-service: error raw command callback");
            });
            log(&format!("browser-service: raw {method} {refused:?}"));
        }
        let next = self.next.clone();
        let navigating = self.navigating.clone();
        engine.browser_snapshot(lease, move |result| {
            check(run_actions(engine, lease, navigating, next, result));
        })
    }
}

fn run_actions(
    engine: Engine,
    lease: BrowserLease,
    navigating: Progress,
    next: String,
    snapshot: Result<Value, Error>,
) -> Result<(), Error> {
    let snapshot = snapshot?;
    log(&format!("browser-service: snapshot {snapshot}"));
    let button = find(&snapshot, "button", "Mark ready")?;
    let input = find(&snapshot, "textbox", "Note")?;
    let request = json!([
        {"type": "click", "ref": button},
        {"type": "fill", "ref": input, "text": "fixture note"},
        {"type": "press", "ref": input, "key": "x"}
    ]);
    engine.browser_act(lease, &request, move |result| {
        check(result.and_then(|result| {
            log(&format!("browser-service: actions {result}"));
            navigating.replace(Some((lease, button)));
            engine.load(lease.tab, &next)
        }));
    })
}

fn check_after_navigation(
    engine: Engine,
    lease: BrowserLease,
    old_ref: String,
    snapshot: Result<Value, Error>,
) -> Result<(), Error> {
    let snapshot = snapshot?;
    log(&format!("browser-service: next snapshot {snapshot}"));
    let new_ref = find(&snapshot, "button", "Mark ready")?;
    engine.browser_act(
        lease,
        &json!([
            {"type": "click", "ref": old_ref},
            {"type": "click", "ref": new_ref}
        ]),
        move |result| {
            check(result.and_then(|result| {
                log(&format!("browser-service: stale batch {result}"));
                engine.browser_snapshot(lease, move |result| {
                    check(result.map(|value| {
                        log(&format!("browser-service: before takeover {value}"));
                        log(&format!("browser-service: armed {}", lease.epoch));
                    }));
                })
            }));
        },
    )
}

fn find(snapshot: &Value, role: &str, name: &str) -> Result<String, Error> {
    snapshot["nodes"]
        .as_array()
        .ok_or(Error::Invalid)?
        .iter()
        .find(|node| node["role"] == role && node["name"] == name)
        .and_then(|node| node["ref"].as_str())
        .map(str::to_owned)
        .ok_or(Error::Gone)
}

fn check(result: Result<(), Error>) {
    if let Err(error) = result {
        log(&format!("browser-service: error {error}"));
    }
}
