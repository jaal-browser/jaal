//! Drives the public ABI for engine/scripts/check-browser-service.ts.
//! Only runs with setup skipped and the named loopback fixture open.

use crate::agent_guard_check::AgentGuardCheck;
use crate::log;
use crate::sub_profile_check::SubProfileCheck;
use jaal_engine::{
    AgentOverlay, BrowserActionPhase, BrowserLease, Engine, Error, Event, Tab, Window,
};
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
    approval: Option<BrowserLease>,
    approval_url: String,
    ordinary_opened: bool,
    held_id: Option<String>,
    restart_approval: bool,
    initial: Option<(Window, BrowserLease, bool)>,
    sub_profile: Option<SubProfileCheck>,
    agents: Option<AgentGuardCheck>,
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
                approval: None,
                approval_url: format!("http://127.0.0.1:{port}/approval"),
                ordinary_opened: false,
                held_id: None,
                restart_approval: false,
                initial: None,
                sub_profile: None,
                agents: None,
            })
    }

    pub(crate) fn on_event(&mut self, event: &Event) {
        if let Some(jars) = &mut self.sub_profile {
            check(jars.on_event(event));
        }
        if let Some(agents) = &mut self.agents {
            agents.on_event(event);
        }
        match event {
            Event::TabState(state) | Event::TabInserted(state) if !state.loading => {
                self.on_page(state);
            }
            Event::BrowserLeasePaused(lease) if Some(*lease) == self.takeover => {
                log(&format!("browser-service: paused {}", lease.epoch));
                let refused = self.engine.browser_screenshot(*lease, |_| {
                    log("browser-service: error paused screenshot callback");
                });
                log(&format!("browser-service: paused screenshot {refused:?}"));
                let refused = self.engine.browser_snapshot(*lease, |_| {
                    log("browser-service: error paused snapshot callback");
                });
                log(&format!("browser-service: paused snapshot {refused:?}"));
            }
            Event::BrowserAction(action)
                if Some(action.lease) == self.takeover
                    && action.phase == BrowserActionPhase::Dispatched =>
            {
                log(&format!("browser-service: live target {:?}", action.rect));
            }
            Event::BrowserUserEdit { lease, count }
                if Some(*lease) == self.takeover && *count > 0 =>
            {
                let engine = self.engine;
                let paused = *lease;
                check(engine.browser_lease_changes(paused, move |result| {
                    check(result.and_then(|changes| {
                        log(&format!("browser-service: changes {changes}"));
                        let resumed = engine.browser_lease_resume(paused)?;
                        log(&format!("browser-service: resumed {}", resumed.epoch));
                        let stale = engine.browser_snapshot(paused, |_| {
                            log("browser-service: error stale snapshot callback");
                        });
                        log(&format!("browser-service: stale lease {stale:?}"));
                        engine.browser_snapshot(resumed, move |result| {
                            check(result.and_then(|snapshot| {
                                log(&format!("browser-service: resumed snapshot {snapshot}"));
                                engine.browser_lease_end(resumed)
                            }))
                        })
                    }))
                }));
            }
            Event::BrowserLeaseEnded(lease)
                if self.takeover.is_some_and(|paused| paused.tab == lease.tab) =>
            {
                log(&format!("browser-service: ended {}", lease.epoch));
                self.takeover = None;
                check(self.engine.load(lease.tab, &self.approval_url));
            }
            Event::BrowserApproval { lease, json } if Some(*lease) == self.approval => {
                check(self.resolve_approval(*lease, json));
            }
            Event::BrowserApproval { lease, json }
                if self
                    .initial
                    .is_some_and(|(_, current, _)| current == *lease) =>
            {
                check(self.resolve_initial(*lease, json));
            }
            Event::BrowserLeaseEnded(lease)
                if self
                    .initial
                    .is_some_and(|(_, current, _)| current == *lease) =>
            {
                if let Some((window, _, true)) = self.initial.take() {
                    check(self.start_initial(window, false));
                }
            }
            Event::BrowserLeasePaused(lease) if Some(*lease) == self.approval => {
                log(&format!(
                    "browser-service: approval takeover {}",
                    lease.epoch
                ));
                if let Some(id) = self.held_id.take() {
                    check(self.engine.browser_approval_resolve(*lease, &id, true));
                }
            }
            Event::BrowserLeaseEnded(lease)
                if Some(*lease) == self.approval && self.restart_approval =>
            {
                self.restart_approval = false;
                check(self.start_approval(lease.tab));
                log("browser-service: approval rearmed true");
            }
            _ => {}
        }
    }

    fn on_page(&mut self, state: &jaal_engine::TabState) {
        if !self.started && state.url == self.first && state.title == "Browser service fixture" {
            self.started = true;
            check(self.start(state.tab));
            if let Some(window) = state.window {
                check(self.start_initial(window, true));
                let base = self.approval_url.trim_end_matches("/approval");
                check(
                    SubProfileCheck::start(self.engine, base, window)
                        .map(|jars| self.sub_profile = Some(jars)),
                );
                check(
                    AgentGuardCheck::start(self.engine, base, window)
                        .map(|agents| self.agents = Some(agents)),
                );
            }
        } else if state.url == self.next && state.title == "New fixture document" {
            let pending = self.navigating.borrow_mut().take();
            if let Some((lease, old_ref)) = pending {
                self.takeover = Some(lease);
                let engine = self.engine;
                check(engine.browser_snapshot(lease, move |result| {
                    check(check_after_navigation(engine, lease, old_ref, result));
                }));
            }
        } else if state.url == self.next && state.title == "Start takeover batch" {
            if let Some(lease) = self.takeover {
                let engine = self.engine;
                check(engine.browser_snapshot(lease, move |result| {
                    check(
                        result.and_then(|snapshot| start_takeover_batch(engine, lease, &snapshot)),
                    );
                }));
            }
        } else if state.url == self.approval_url
            && state.title == "Browser approval fixture"
            && self.approval.is_none()
        {
            check(self.start_approval(state.tab));
        } else if state.url == self.approval_url && self.approval.is_some() {
            self.approval_fixture_command(state.window, &state.title);
        }
    }

    fn start_approval(&mut self, tab: Tab) -> Result<(), Error> {
        self.approval = Some(self.engine.browser_lease_start_guarded(tab)?);
        log("browser-service: approval armed true");
        Ok(())
    }

    fn approval_fixture_command(&mut self, window: Option<Window>, title: &str) {
        if title == "Browser approval open ordinary tab"
            && !self.ordinary_opened
            && let Some(window) = window
        {
            self.ordinary_opened = true;
            let base = self.approval_url.trim_end_matches("/approval");
            check(
                self.engine
                    .open_tab(window, &format!("{base}/worker-ordinary-tab"), false)
                    .map(|_| ()),
            );
        } else if title == "Browser approval end lease"
            && let Some(lease) = self.approval.take()
        {
            check(self.engine.browser_lease_end(lease));
            log("browser-service: approval ended true");
        }
    }

    fn start_initial(&mut self, window: Window, form: bool) -> Result<(), Error> {
        let path = if form { "auto-form" } else { "auto-fetch" };
        let base = self.approval_url.trim_end_matches("/approval");
        let lease = self
            .engine
            .browser_open_leased(window, &format!("{base}/{path}"))?;
        self.initial = Some((window, lease, form));
        Ok(())
    }

    fn resolve_initial(&self, lease: BrowserLease, json: &str) -> Result<(), Error> {
        let request: Value = serde_json::from_str(json).map_err(|_| Error::Invalid)?;
        let id = request["id"].as_str().ok_or(Error::Invalid)?;
        let url = request["url"].as_str().ok_or(Error::Invalid)?;
        let base = self.approval_url.trim_end_matches("/approval");
        match url.strip_prefix(base) {
            Some("/auto-form-write") => {
                self.engine.browser_approval_resolve(lease, id, false)?;
                log(&format!("browser-service: initial auto-form {request}"));
            }
            Some("/auto-fetch-write") => {
                log(&format!("browser-service: initial auto-fetch {request}"));
            }
            _ => return Err(Error::Denied),
        }
        self.engine.browser_lease_end(lease)
    }

    fn resolve_approval(&mut self, lease: BrowserLease, json: &str) -> Result<(), Error> {
        let request: Value = serde_json::from_str(json).map_err(|_| Error::Invalid)?;
        let id = request["id"].as_str().ok_or(Error::Invalid)?;
        let url = request["url"]
            .as_str()
            .and_then(|url| url.strip_prefix(self.approval_url.trim_end_matches("/approval")))
            .ok_or(Error::Denied)?;
        log(&format!("browser-service: approval {url} {request}"));
        if url == "/end-held" {
            self.restart_approval = true;
            return self.engine.browser_lease_end(lease);
        }
        if url == "/takeover-held" {
            self.held_id = Some(id.to_owned());
            return Ok(());
        }
        let approve = match url {
            "/plain" | "/mutated" | "/fetch" | "/worker-write" => true,
            "/deny" | "/worker-deny" => false,
            _ => return Err(Error::Denied),
        };
        self.engine.browser_approval_resolve(lease, id, approve)?;
        let replay = self.engine.browser_approval_resolve(lease, id, true);
        log(&format!("browser-service: approval replay {replay:?}"));
        Ok(())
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
            "Page.captureScreenshot",
        ] {
            let refused = engine.browser_act(lease, &json!({"method": method}), |_| {
                log("browser-service: error raw command callback");
            });
            log(&format!("browser-service: raw {method} {refused:?}"));
        }
        let next = self.next.clone();
        let navigating = self.navigating.clone();
        engine.browser_screenshot(lease, move |result| {
            check(result.and_then(|png| {
                log(&format!(
                    "browser-service: png {}",
                    png.starts_with("iVBORw0KGgo")
                ));
                engine.browser_snapshot(lease, move |result| {
                    check(run_actions(engine, lease, navigating, next, result));
                })
            }));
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
                    }));
                })
            }));
        },
    )
}

fn start_takeover_batch(
    engine: Engine,
    lease: BrowserLease,
    snapshot: &Value,
) -> Result<(), Error> {
    let click = find(snapshot, "button", "Takeover target")?;
    let next = find(snapshot, "button", "Mark ready")?;
    engine.browser_lease_set_overlay(
        lease,
        Some(AgentOverlay {
            accent: 0xff5064dc,
            on_accent: 0xffffffff,
            wait: 0xffedac39,
            wait_fill: 0x38edac39,
            label: "Fixture",
            dark: false,
        }),
    )?;
    log(&format!("browser-service: armed {}", lease.epoch));
    engine.browser_act(
        lease,
        &json!([
            {"type": "click", "ref": click},
            {"type": "click", "ref": next},
        ]),
        |result| {
            check(result.map(|batch| {
                log(&format!("browser-service: interrupted batch {batch}"));
            }))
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
