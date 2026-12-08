//! Handing a driven tab between the agent and the person, and what the
//! A4c live view reads from a run.

use super::*;

/// What the agent bar needs from a driven tab.
pub(in crate::shell) struct LiveParts {
    pub thread: String,
    pub step: String,
    pub steps: u32,
    pub paused: bool,
    pub held: Option<String>,
    pub approvals: Vec<Value>,
    pub lease: Option<BrowserLease>,
}

impl Shell {
    pub(in crate::shell) fn live_parts(&self, tab: Tab) -> Option<LiveParts> {
        let owned = self.thread_browser.tabs.get(&tab)?;
        let run = self.thread_browser.runs.get(&owned.run)?;
        Some(LiveParts {
            thread: owned.thread.clone(),
            step: run.step.clone().unwrap_or_default(),
            steps: run.steps,
            paused: owned.paused,
            held: owned
                .approvals
                .first()
                .and_then(|approval| approval["button"].as_str())
                .filter(|text| !text.trim().is_empty())
                .map(|text| text.trim().to_owned()),
            approvals: owned.approvals.clone(),
            lease: owned.lease,
        })
    }

    /// The driven tabs, for the overlay calls and the sidebar.
    pub(in crate::shell) fn driven_tabs(&self) -> Vec<Tab> {
        self.thread_browser.tabs.keys().copied().collect()
    }

    /// Take over: the engine pauses the agent before its next action.
    pub(in crate::shell) fn take_over_browser_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let Some(owned) = self.thread_browser.tabs.get_mut(&tab) else {
            return;
        };
        if let Some(lease) = owned.lease
            && self.engine.browser_lease_pause(lease).is_err()
        {
            return;
        }
        owned.paused = true;
        self.live.edits.insert(tab, 0);
        self.update_thread(cx);
        self.sync_live_view(cx);
        cx.notify();
    }

    /// Give back: read what the person changed, then resume the lease
    /// under a new epoch (ABI 1.27). An older engine ends the lease and the
    /// next call starts a new one.
    pub(crate) fn give_back_browser_tab(&mut self, thread: &str, tab: Tab, cx: &mut Context<Self>) {
        let Some(owned) =
            self.thread_browser.tabs.get(&tab).filter(|owned| {
                owned.thread == thread && owned.paused && owned.approvals.is_empty()
            })
        else {
            return;
        };
        let Some(lease) = owned.lease else {
            self.finish_give_back(tab, None, Value::Null, cx);
            return;
        };
        let (send, receive) = futures::channel::oneshot::channel();
        if self
            .engine
            .browser_lease_changes(lease, move |changes| {
                let _ = send.send(changes);
            })
            .is_err()
        {
            self.finish_give_back(tab, Some(lease), Value::Null, cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let changes = receive
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(Value::Null);
            let _ = this.update(cx, |shell, cx| {
                shell.finish_give_back(tab, Some(lease), changes, cx)
            });
        })
        .detach();
    }

    fn finish_give_back(
        &mut self,
        tab: Tab,
        lease: Option<BrowserLease>,
        changes: Value,
        cx: &mut Context<Self>,
    ) {
        let engine = self.engine;
        let Some(owned) = self
            .thread_browser
            .tabs
            .get_mut(&tab)
            .filter(|owned| owned.paused && owned.lease == lease)
        else {
            return;
        };
        owned.lease = lease.and_then(|lease| match engine.browser_lease_resume(lease) {
            Ok(resumed) => Some(resumed),
            Err(_) => {
                let _ = engine.browser_lease_end(lease);
                None
            }
        });
        owned.paused = false;
        owned.dispatch_serial += 1;
        let list: Vec<String> = crate::live_view::changes(&changes)
            .iter()
            .map(crate::live_view::Change::describe)
            .collect();
        if let Some(run) = self.thread_browser.runs.get_mut(&owned.run)
            && !list.is_empty()
        {
            run.step = Some(format!(
                "You changed {}",
                crate::live_view::things(list.len())
            ));
        }
        if let Some(frame) = owned.active.take() {
            if frame["call"]["method"] == "act" {
                let mut result = owned.result.take().unwrap_or_else(|| json!({}));
                result["stopped"] = json!("taken_over");
                result["note"] =
                    json!("The user took over and gave back the tab. Read a fresh snapshot.");
                result["changes"] = json!(list);
                self.browser_reply(&frame, Ok(result));
            } else {
                owned.queue.push_front(frame);
            }
        }
        self.live.edits.remove(&tab);
        self.live.forget_changes(tab);
        self.pump_browser_tab(tab, cx);
        self.update_thread(cx);
        self.sync_live_view(cx);
        cx.notify();
    }
}

#[cfg(feature = "mock")]
impl Shell {
    /// jaal-mock's scripted run: a driven tab with no engine lease.
    pub(in crate::shell) fn mock_drive(
        &mut self,
        tab: Tab,
        thread: &str,
        step: &str,
        steps: u32,
        paused: bool,
        approval: Option<Value>,
    ) {
        let run = format!("mock-{thread}");
        let work = self.thread_browser.runs.entry(run.clone()).or_insert(Run {
            thread: thread.to_owned(),
            space: self.layout.active_space,
            pages: Vec::new(),
            effects: Vec::new(),
            step: None,
            steps: 0,
        });
        work.step = Some(step.to_owned());
        work.steps = steps;
        let owned = self
            .thread_browser
            .tabs
            .entry(tab)
            .or_insert_with(|| AgentTab::new(run, thread.to_owned()));
        owned.paused = paused;
        owned.approvals = approval.into_iter().collect();
    }

    pub(in crate::shell) fn mock_release(&mut self, tab: Tab) {
        if let Some(owned) = self.thread_browser.tabs.remove(&tab) {
            self.thread_browser.runs.remove(&owned.run);
        }
    }
}
