mod dispatch;
mod leases;
#[cfg(windows)]
mod outside;
mod popups;
#[path = "rewind_tools.rs"]
mod rewind_tools;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use futures::{StreamExt, channel::mpsc};
use gpui::Context;
use jaal_engine::{BrowserLease, Error, Event, Tab};
use serde_json::{Value, json};

use super::Shell;
use crate::{ai, sidebar::Place};

const BLOCKED: &str = "This browser action is blocked. Do not try another route.";

fn space_tab_id(tab: Tab) -> String {
    let handle = tab.raw();
    format!("{}:{}", handle.slot, handle.generation)
}

pub(super) struct BrowserWork {
    pub(super) runs: HashMap<String, Run>,
    #[cfg(windows)]
    outside_calls: HashMap<String, outside::OutsideCall>,
    pub(super) tabs: HashMap<Tab, AgentTab>,
    pub(super) vault: crate::vault::Vault,
    /// The profile folder's name, which grants are tied to.
    pub(super) vault_profile: String,
    /// The account picker over the sign-in field of this tab.
    pub(super) picker: Option<(super::Hosted<crate::vault_view::VaultPicker>, Tab)>,
}

impl BrowserWork {
    pub(super) fn new(profile: Option<&std::path::Path>) -> Self {
        Self {
            runs: HashMap::new(),
            #[cfg(windows)]
            outside_calls: HashMap::new(),
            tabs: HashMap::new(),
            vault: crate::vault::Vault::open(profile),
            vault_profile: profile.and_then(|path| path.file_name()).map_or_else(
                || "Default".into(),
                |name| name.to_string_lossy().into_owned(),
            ),
            picker: None,
        }
    }
}

pub(super) struct Run {
    thread: String,
    space: u64,
    browser: bool,
    rewind: bool,
    pages: Vec<String>,
    pub(super) effects: Vec<String>,
    step: Option<String>,
    outside_window: Option<jaal_engine::Window>,
}

pub(super) struct AgentTab {
    pub(super) thread: String,
    pub(super) run: String,
    pub(super) id: String,
    pub(super) lease: Option<BrowserLease>,
    pub(super) paused: bool,
    opening: bool,
    queue: VecDeque<Value>,
    pub(super) active: Option<Value>,
    /// A `sign_in` waiting for the user's approval.
    pub(super) sign_in: Option<super::vault_ops::PendingSignIn>,
    dispatch_serial: u64,
    pub(super) approvals: Vec<Value>,
    result: Option<Value>,
    /// The page's address and title. An outside agent's tab lives in the
    /// Agent window, which has no sidebar rows to read them from.
    pub(super) page: Option<(String, String)>,
    /// False for a tab a page opened until a reply to its run names it.
    announced: bool,
}

impl AgentTab {
    pub(super) fn new(run: String, thread: String) -> Self {
        Self {
            thread,
            run,
            id: ai::id(),
            lease: None,
            paused: false,
            opening: false,
            queue: VecDeque::new(),
            active: None,
            sign_in: None,
            dispatch_serial: 0,
            approvals: Vec::new(),
            result: None,
            page: None,
            announced: true,
        }
    }
}

impl Shell {
    pub(super) fn is_agent_tab(&self, tab: Tab) -> bool {
        self.thread_browser.tabs.contains_key(&tab)
    }

    pub(super) fn browser_thread_step(&self, thread: &str) -> Option<String> {
        self.thread_browser
            .runs
            .values()
            .find(|run| run.thread == thread)?
            .step
            .clone()
    }
    pub(super) fn prepare_thread_browser(
        &mut self,
        request: &mut Value,
        cx: &mut Context<Self>,
    ) -> Option<mpsc::UnboundedSender<Value>> {
        self.prepare_browser_for_window(request, None, cx)
    }

    pub(super) fn prepare_browser_for_window(
        &mut self,
        request: &mut Value,
        outside_window: Option<jaal_engine::Window>,
        cx: &mut Context<Self>,
    ) -> Option<mpsc::UnboundedSender<Value>> {
        if request["method"] != "ask" {
            return None;
        }
        request["browserTools"] = json!(false);
        request["rewindTools"] = json!(false);
        let browser = self.settings.ai.browser_use;
        let rewind = outside_window.is_none() && self.rewind_ask_on();
        if !(browser || rewind) || !self.ai.available() {
            return None;
        }
        let run = request["runId"].as_str()?.to_owned();
        let thread = request["threadId"].as_str()?.to_owned();
        let space = request["space"].as_u64()?;
        self.thread_browser.runs.insert(
            run.clone(),
            Run {
                thread: thread.clone(),
                space,
                browser,
                rewind,
                pages: Vec::new(),
                effects: Vec::new(),
                step: None,
                outside_window,
            },
        );
        if browser
            && outside_window.is_none()
            && let Some(row) = self.active_row()
            && request["page"]["url"] == row.url
        {
            self.thread_browser
                .tabs
                .entry(row.tab)
                .or_insert_with(|| AgentTab::new(run.clone(), thread));
        }
        request["browserTools"] = json!(browser);
        request["rewindTools"] = json!(rewind);
        let (send, mut events) = mpsc::unbounded();
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this
                    .update(cx, |shell, cx| shell.browser_tool(&run, event, cx))
                    .is_err()
                {
                    break;
                }
            }
            let _ = this.update(cx, |shell, cx| shell.end_browser_run(&run, cx));
        })
        .detach();
        Some(send)
    }

    pub(super) fn browser_run_active(&self, frame: &Value) -> bool {
        frame["runId"]
            .as_str()
            .and_then(|id| self.thread_browser.runs.get(id))
            .is_some_and(|run| frame["threadId"] == run.thread)
    }

    fn list_browser_tabs(&self, run: &str, space: u64) -> Value {
        let tabs: Vec<_> = self
            .tabs()
            .iter()
            .filter(|row| {
                self.places
                    .get(&row.tab)
                    .and_then(|place| self.space_of(*place))
                    == Some(space)
            })
            .map(|row| {
                let owned = self
                    .thread_browser
                    .tabs
                    .get(&row.tab)
                    .filter(|tab| tab.run == run);
                json!({"spaceTab": space_tab_id(row.tab), "tab": owned.map(|tab| &tab.id),
                "title": row.title.to_string(), "url": row.url})
            })
            .collect();
        json!(tabs)
    }

    fn attach_browser_tab(
        &mut self,
        run: &str,
        thread: &str,
        space: u64,
        attach: &str,
    ) -> Result<Value, String> {
        let tab = self
            .tabs()
            .iter()
            .find(|row| {
                space_tab_id(row.tab) == attach
                    && self
                        .places
                        .get(&row.tab)
                        .and_then(|place| self.space_of(*place))
                        == Some(space)
            })
            .map(|row| row.tab)
            .ok_or(BLOCKED)?;
        if let Some(owned) = self.thread_browser.tabs.get(&tab) {
            return if owned.run == run {
                Ok(json!({"tab": owned.id}))
            } else {
                Err(BLOCKED.into())
            };
        }
        let lease = self.lease_agent_tab(tab).map_err(|_| BLOCKED)?;
        Ok(self.add_browser_tab(run, thread, space, lease, false))
    }

    fn open_browser_tab(
        &mut self,
        run: &str,
        thread: &str,
        space: u64,
        outside: Option<jaal_engine::Window>,
        call: &Value,
    ) -> Result<Tab, String> {
        let url = call["url"].as_str().ok_or("Missing browser URL")?;
        self.release_idle_leases(url, None);
        let lease = self
            .engine
            .browser_open_leased(outside.unwrap_or(self.engine_window), url)
            .map_err(|error| {
                if error == Error::Denied {
                    BLOCKED.into()
                } else {
                    error.to_string()
                }
            })?;
        if outside.is_some() {
            let mut entry = AgentTab::new(run.to_owned(), thread.to_owned());
            entry.lease = Some(lease);
            entry.opening = true;
            self.thread_browser.tabs.insert(lease.tab, entry);
        } else {
            self.add_browser_tab(run, thread, space, lease, true);
        }
        Ok(lease.tab)
    }

    fn add_browser_tab(
        &mut self,
        run: &str,
        thread: &str,
        space: u64,
        lease: BrowserLease,
        opening: bool,
    ) -> Value {
        let mut entry = AgentTab::new(run.to_owned(), thread.to_owned());
        entry.lease = Some(lease);
        entry.opening = opening;
        let id = entry.id.clone();
        self.thread_browser.tabs.insert(lease.tab, entry);
        if let Some(place) = popups::thread_place(thread, space) {
            self.places.insert(lease.tab, place);
            self.save_layout();
        }
        json!({"tab": id})
    }

    pub(super) fn pump_browser_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let needs_lease =
            self.thread_browser.tabs.get(&tab).is_some_and(|owned| {
                owned.lease.is_none() && owned.ready() && !owned.queue.is_empty()
            });
        if needs_lease && !self.site_ready(tab) {
            return;
        }
        let Some(frame) = self.next_browser_call(tab) else {
            return self.pump_waiting_tabs(cx);
        };
        let method = frame["call"]["method"].as_str().unwrap_or("").to_owned();
        let Some(owned) = self.thread_browser.tabs.get_mut(&tab) else {
            return;
        };
        let actions = if method == "navigate" {
            frame["call"]["direction"].clone()
        } else {
            frame["call"]["actions"].clone()
        };
        let engine = self.engine;
        let lease = owned.lease;
        let identity = owned.id.clone();
        let open_tab = identity.clone();
        owned.active = Some(frame);
        owned.dispatch_serial += 1;
        let serial = owned.dispatch_serial;
        cx.spawn(async move |this, cx| {
            let result = async {
                let lease = match lease {
                    Some(lease) => lease,
                    None => {
                        let mut result = engine.browser_lease_start_guarded(tab);
                        for _ in 0..40 {
                            if result != Err(Error::Cancelled) {
                                break;
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(125))
                                .await;
                            if !matches!(
                                this.update(cx, |shell, _| shell
                                    .thread_browser
                                    .tabs
                                    .get(&tab)
                                    .is_some_and(|owned| owned.id == identity)),
                                Ok(true)
                            ) {
                                return Err(Error::Gone);
                            }
                            result = engine.browser_lease_start_guarded(tab);
                        }
                        let lease = result?;
                        if !matches!(
                            this.update(cx, |shell, _| {
                                if let Some(owned) = shell
                                    .thread_browser
                                    .tabs
                                    .get_mut(&tab)
                                    .filter(|owned| owned.id == identity)
                                {
                                    owned.lease = Some(lease);
                                    true
                                } else {
                                    false
                                }
                            }),
                            Ok(true)
                        ) {
                            let _ = engine.browser_lease_end(lease);
                            return Err(Error::Gone);
                        }
                        lease
                    }
                };
                dispatch_tab_call(engine, lease, &method, &actions, open_tab).await
            }
            .await;
            if result == Err(Error::Denied) {
                // ABI 1.21 queues the interrupted snapshot reply before the
                // takeover event. Let that event reach the shell before completing
                // the agent call so Give back can replay a read safely.
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            let _ = this.update(cx, |shell, cx| {
                shell.finish_browser_tool(tab, &identity, serial, result, cx)
            });
        })
        .detach();
    }

    fn finish_browser_tool(
        &mut self,
        tab: Tab,
        identity: &str,
        serial: u64,
        mut result: Result<Value, Error>,
        cx: &mut Context<Self>,
    ) {
        // Act replies too: with DOM-quiet engines the agent builds the page
        // from their diffs and reads no snapshot.
        if let Ok(value) = &mut result
            && (value["nodes"].is_array() || value["diffs"].is_array())
            && let Some(row) = self.tabs().iter().find(|row| row.tab == tab)
        {
            value["url"] = json!(row.url);
        }
        let Some(owned) = self
            .thread_browser
            .tabs
            .get_mut(&tab)
            .filter(|owned| owned.id == identity && owned.dispatch_serial == serial)
        else {
            return;
        };
        let stopped = result
            .as_ref()
            .map_or("", |value| value["stopped"].as_str().unwrap_or(""))
            .to_owned();
        // The engine ended the lease; the next call leases the new site. An
        // outside agent loses the tab when BrowserLeaseEnded arrives.
        if stopped == "left_site"
            && let Some(run) = self.thread_browser.runs.get(&owned.run)
            && run.outside_window.is_none()
        {
            owned.lease = None;
        }
        if stopped == "approval_required" {
            if owned.lease.is_some() {
                owned.result = result.ok();
                return;
            }
            // The lease ended first, which denied the request.
            if let Some(frame) = owned.active.take() {
                self.browser_reply(&frame, Err(leases::MOVED_ON.into()));
            }
            return self.pump_browser_tab(tab, cx);
        }
        if owned.paused {
            owned.result = result.ok();
            return;
        }
        let method = owned
            .active
            .as_ref()
            .and_then(|frame| frame["call"]["method"].as_str())
            .unwrap_or("")
            .to_owned();
        if method == "sign_in" {
            let hint = owned
                .active
                .as_ref()
                .and_then(|frame| frame["call"]["hint"].as_str().map(str::to_owned));
            return self.begin_sign_in(tab, hint, result, cx);
        }
        let run = owned.run.clone();
        if let Some(frame) = owned.active.take() {
            let result = result.map(|mut raw| {
                self.announce_opened(&run, &mut raw);
                if method == "list_accounts" {
                    super::vault_ops::accounts_for_agent(raw)
                } else {
                    self.thread_browser.vault.answer(tab, raw)
                }
            });
            self.browser_reply(
                &frame,
                result.map_err(|error| {
                    if error == Error::Denied {
                        BLOCKED.into()
                    } else {
                        error.to_string()
                    }
                }),
            );
        }
        self.pump_browser_tab(tab, cx);
    }

    pub(super) fn browser_reply(&self, frame: &Value, result: Result<Value, String>) {
        if !self.settings.ai.enabled {
            return;
        }
        let mut response = json!({
            "kind": "browser-result", "id": frame["id"], "threadId": frame["threadId"], "runId": frame["runId"],
        });
        match result {
            Ok(value) => response["value"] = value,
            Err(error) => response["error"] = json!(error),
        }
        drop(self.ai.send(response));
    }

    fn clear_browser_tab(&mut self, tab: Tab) {
        if let Some(owned) = self.thread_browser.tabs.remove(&tab) {
            if let Some(lease) = owned.lease {
                let _ = self.engine.browser_lease_end(lease);
            }
            for frame in owned.active.into_iter().chain(owned.queue) {
                self.browser_reply(&frame, Err("Browser tab closed or its lease ended".into()));
            }
        }
    }

    fn end_browser_run(&mut self, run: &str, cx: &mut Context<Self>) {
        #[cfg(windows)]
        self.thread_browser
            .outside_calls
            .retain(|_, call| call.run != run);
        if let Some(work) = self.thread_browser.runs.remove(run)
            && self.settings.ai.enabled
            && (!work.pages.is_empty() || !work.effects.is_empty())
        {
            let text = work
                .pages
                .into_iter()
                .chain(work.effects)
                .collect::<Vec<_>>()
                .join("\n");
            let clip = text.floor_char_boundary(40_000.min(text.len()));
            drop(self.ai.send(json!({
                "method": "browser-receipt", "runId": run, "threadId": work.thread, "text": &text[..clip],
            })));
        }
        let tabs: Vec<_> = self
            .thread_browser
            .tabs
            .iter()
            .filter_map(|(tab, owned)| (owned.run == run).then_some(*tab))
            .collect();
        for tab in tabs {
            self.clear_browser_tab(tab);
        }
        self.pump_waiting_tabs(cx);
        self.update_thread(cx);
        cx.notify();
    }

    pub(super) fn on_thread_browser_event(&mut self, event: &Event, cx: &mut Context<Self>) {
        self.on_vault_event(event, cx);
        if self.thread_browser.runs.is_empty() {
            return;
        }
        if let Event::TabInserted(state) | Event::TabState(state) = event
            && !state.url.is_empty()
            && let Some(tab) = self.thread_browser.tabs.get_mut(&state.tab)
        {
            tab.page = Some((state.url.clone(), state.title.clone()));
        }
        match event {
            Event::TabInserted(state) | Event::TabState(state)
                if !state.loading && !state.url.is_empty() =>
            {
                if let Some(tab) = self.thread_browser.tabs.get_mut(&state.tab)
                    && tab.opening
                    && (state.url.starts_with("http://") || state.url.starts_with("https://"))
                {
                    tab.opening = false;
                    self.pump_browser_tab(state.tab, cx);
                }
                if let Some(tab) = self.thread_browser.tabs.get(&state.tab)
                    && let Some(run) = self.thread_browser.runs.get_mut(&tab.run)
                    && run.pages.last() != Some(&state.url)
                    && run.pages.len() < 80
                {
                    run.pages.push(state.url.clone());
                }
                return;
            }
            Event::BrowserApproval { lease, json } => {
                let Ok(mut approval) = serde_json::from_str::<Value>(json) else {
                    return;
                };
                if self.vault_approval(*lease, &mut approval) {
                    return;
                }
                if let Some(owned) = self
                    .thread_browser
                    .tabs
                    .get_mut(&lease.tab)
                    .filter(|owned| owned.lease == Some(*lease))
                {
                    if approval["outcome"] == "timed_out" {
                        if let Some(index) = owned
                            .approvals
                            .iter()
                            .position(|item| item["id"] == approval["id"])
                        {
                            let request = owned.approvals.remove(index);
                            if let Some(run) = self.thread_browser.runs.get_mut(&owned.run) {
                                let url = request["url"].as_str().unwrap_or("");
                                let method = request["method"].as_str().unwrap_or("");
                                run.effects
                                    .push(format!("{method} {url} · denied (timed out)"));
                            }
                        }
                        if owned.approvals.is_empty()
                            && owned.result.take().is_some()
                            && let Some(frame) = owned.active.take()
                        {
                            self.browser_reply(
                                &frame,
                                Err(
                                    "The browser request was denied after the approval timed out"
                                        .into(),
                                ),
                            );
                        }
                        self.pump_browser_tab(lease.tab, cx);
                    } else {
                        owned.approvals.push(approval);
                    }
                }
            }
            Event::BrowserLeasePaused(lease) => {
                if let Some(owned) = self
                    .thread_browser
                    .tabs
                    .get_mut(&lease.tab)
                    .filter(|owned| owned.lease == Some(*lease))
                {
                    owned.paused = true;
                }
                self.pump_waiting_tabs(cx);
            }
            Event::BrowserLeaseEnded(lease)
                if self
                    .thread_browser
                    .tabs
                    .get(&lease.tab)
                    .is_some_and(|owned| owned.lease == Some(*lease)) =>
            {
                self.browser_lease_ended(lease.tab, cx)
            }
            Event::TabRemoved { tab, .. } => {
                self.clear_browser_tab(*tab);
                self.pump_waiting_tabs(cx);
            }
            _ => return,
        }
        self.update_thread(cx);
        cx.notify();
    }

    pub(crate) fn decide_browser_request(
        &mut self,
        thread: &str,
        tab: Tab,
        id: &str,
        decision: crate::thread_browser_view::Decision,
        cx: &mut Context<Self>,
    ) {
        let Some(owned) = self
            .thread_browser
            .tabs
            .get_mut(&tab)
            .filter(|owned| owned.thread == thread)
        else {
            return;
        };
        let Some(lease) = owned.lease else {
            return;
        };
        let Some(index) = owned.approvals.iter().position(|item| item["id"] == id) else {
            return;
        };
        use crate::thread_browser_view::Decision;
        if decision == Decision::TakeOver {
            if self.engine.browser_lease_pause(lease).is_err() {
                return;
            }
            owned.paused = true;
            self.activate_tab(tab, cx);
            cx.notify();
            return;
        }
        let approved = decision == Decision::Approve;
        let resolution = self.engine.browser_approval_resolve(lease, id, approved);
        let request = owned.approvals.remove(index);
        if let Some(run) = self.thread_browser.runs.get_mut(&owned.run) {
            let url = request["url"].as_str().unwrap_or("");
            let method = request["method"].as_str().unwrap_or("");
            let outcome = if resolution.is_err() {
                "failed"
            } else if approved {
                "approved, outcome uncertain"
            } else {
                "denied"
            };
            run.effects.push(format!("{method} {url} · {outcome}"));
        }
        if owned.approvals.is_empty()
            && owned.result.is_some()
            && let Some(frame) = owned.active.take()
        {
            let mut result = owned.result.take().unwrap_or_default();
            let outcome = if let Err(error) = resolution {
                Err(error.to_string())
            } else if approved {
                if !result.is_object() {
                    result = json!({});
                }
                result["approval"] = json!("approved");
                Ok(result)
            } else {
                Err("The user denied the browser request".into())
            };
            self.browser_reply(&frame, outcome);
        }
        self.pump_browser_tab(tab, cx);
        self.update_thread(cx);
        cx.notify();
    }

    pub(crate) fn give_back_browser_tab(&mut self, thread: &str, tab: Tab, cx: &mut Context<Self>) {
        let Some(owned) =
            self.thread_browser.tabs.get_mut(&tab).filter(|owned| {
                owned.thread == thread && owned.paused && owned.approvals.is_empty()
            })
        else {
            return;
        };
        if let Some(lease) = owned.lease.take() {
            let _ = self.engine.browser_lease_end(lease);
        }
        owned.paused = false;
        owned.dispatch_serial += 1;
        if let Some(frame) = owned.active.take() {
            if frame["call"]["method"] == "act" {
                let mut result = owned.result.take().unwrap_or_else(|| json!({}));
                result["stopped"] = json!("taken_over");
                result["note"] =
                    json!("The user took over and gave back the tab. Read a fresh snapshot.");
                self.browser_reply(&frame, Ok(result));
            } else {
                owned.queue.push_front(frame);
            }
        }
        self.pump_browser_tab(tab, cx);
        self.update_thread(cx);
        cx.notify();
    }
}

async fn dispatch_tab_call(
    engine: jaal_engine::Engine,
    lease: BrowserLease,
    method: &str,
    actions: &Value,
    open_tab: String,
) -> Result<Value, Error> {
    if matches!(method, "sign_in" | "list_accounts") {
        let found = engine.vault_list_accounts(lease)?;
        return serde_json::to_value(found).map_err(|_| Error::Internal);
    }
    let (send, receive) = futures::channel::oneshot::channel();
    let reply = move |result| {
        let _ = send.send(result);
    };
    match method {
        "open" => engine.browser_snapshot(lease, move |snapshot| {
            reply(snapshot.map(|mut snapshot| {
                snapshot["tab"] = json!(open_tab);
                snapshot
            }));
        })?,
        "snapshot" | "read" | "find" => engine.browser_snapshot(lease, reply)?,
        "act" => engine.browser_act(lease, actions, reply)?,
        // History moves go through the tab like the back button. The lease
        // stays on a same-origin page; the next snapshot waits for the load.
        "navigate" => {
            let action = match actions.as_str() {
                Some("back") => jaal_engine::NavAction::Back,
                Some("forward") => jaal_engine::NavAction::Forward,
                _ => return Err(Error::Invalid),
            };
            engine.navigate(lease.tab, action)?;
            return Ok(json!({"navigated": true}));
        }
        "screenshot" => engine.browser_screenshot(lease, move |png| {
            reply(png.map(Value::String));
        })?,
        _ => return Err(Error::Invalid),
    }
    receive.await.unwrap_or(Err(Error::Cancelled))
}
