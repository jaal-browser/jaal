use super::*;

const SITE_TAKEN_OVER: &str =
    "The user took over another tab on this site. Wait until they give it back.";
pub(super) const MOVED_ON: &str = "The page moved on before the user answered, so its request was not sent. Read a fresh snapshot.";

/// Before ABI 1.31 the engine's request guard held one lease per site at a
/// time, so a second agent tab on a site another agent tab holds can't be
/// leased: its open times out after 5 s. The shell takes the lease from an
/// idle tab on that site first. That tab leases again the next time the agent
/// uses it (`pump_browser_tab`). A write it sends late in between goes out
/// without the user's approval, so newer engines never hand a lease over.
pub(super) fn one_lease_per_site(abi_minor: u32) -> bool {
    abi_minor < 31
}

fn site_of(url: &str) -> Option<url::Origin> {
    url::Url::parse(url)
        .ok()
        .map(|url| url.origin())
        .filter(url::Origin::is_tuple)
}

/// What the run's receipt says about a refused file.
pub(super) fn refused_line(approval: &Value) -> String {
    let text = |key: &str| approval[key].as_str().unwrap_or("");
    let why = if text("reason") == "program" {
        "refused (a program)"
    } else {
        "refused"
    };
    format!("{} {} · {why}", text("method"), text("url"))
}

/// How a request ended without an answer: for the run's receipt, the act
/// that waited on it and an `open` that turned out to be a download.
pub(super) struct Ended {
    pub receipt: &'static str,
    pub act: &'static str,
    pub opened: &'static str,
}

/// Any outcome but "refused" ends a request the user may still be looking at,
/// so one this build doesn't know takes the question away too.
pub(super) fn ended(outcome: &str) -> Ended {
    match outcome {
        "timed_out" => Ended {
            receipt: "denied (timed out)",
            act: "The browser request was denied after the approval timed out",
            opened: "The user didn't answer in time.",
        },
        "page_gone" => Ended {
            receipt: "not sent (the page moved on)",
            act: MOVED_ON,
            opened: "The page moved on before the user answered.",
        },
        _ => {
            crate::log(&format!("ui: a browser request ended as {outcome:?}"));
            Ended {
                receipt: "not sent",
                act: "The browser dropped the request before the user answered. Read a fresh snapshot.",
                opened: "The browser dropped it before the user answered.",
            }
        }
    }
}

impl AgentTab {
    /// Free to send its next call.
    pub(super) fn ready(&self) -> bool {
        !self.opening
            && !self.paused
            && !self.picturing.get()
            && self.active.is_none()
            && self.sign_in.is_none()
            && self.approvals.is_empty()
    }

    pub(in crate::shell) fn next_call(&mut self) -> Option<Value> {
        self.ready().then(|| self.queue.pop_front())?
    }

    /// No call is using the lease or waiting for the user.
    pub(super) fn idle(&self) -> bool {
        self.lease.is_some()
            && self.active.is_none()
            && self.queue.is_empty()
            && !self.paused
            && !self.opening
            && self.sign_in.is_none()
            && self.approvals.is_empty()
    }

    /// Holds its site's lease, or is taking it.
    pub(super) fn holds_site(&self) -> bool {
        self.lease.is_some() || self.active.is_some()
    }

    /// Drops an ended lease with the writes the engine held for approval,
    /// which it denied. Returns them and the call whose reply waited for
    /// them. During a takeover that call waits for Give back instead.
    pub(super) fn lose_lease(&mut self) -> (Vec<Value>, Option<Value>) {
        self.lease = None;
        let denied = std::mem::take(&mut self.approvals);
        let held = if self.paused {
            None
        } else {
            self.result.take().and_then(|_| self.active.take())
        };
        (denied, held)
    }
}

impl Shell {
    fn agent_tab_url(&self, tab: Tab) -> Option<String> {
        // An opening tab still shows about:blank; its first call names the page.
        if let Some(owned) = self.thread_browser.tabs.get(&tab)
            && owned.opening
            && let Some(url) = owned
                .queue
                .front()
                .and_then(|frame| frame["call"]["url"].as_str())
        {
            return Some(url.to_owned());
        }
        self.tabs()
            .iter()
            .find(|row| row.tab == tab)
            .map(|row| row.url.clone())
            .or_else(|| {
                let owned = self.thread_browser.tabs.get(&tab)?;
                owned.page.as_ref().map(|(url, _)| url.clone())
            })
    }

    pub(super) fn release_idle_leases(&mut self, url: &str, except: Option<Tab>) {
        if !one_lease_per_site(self.engine.abi_minor()) {
            return;
        }
        let Some(site) = site_of(url) else {
            return;
        };
        let idle: Vec<Tab> = self
            .thread_browser
            .tabs
            .iter()
            .filter(|(tab, owned)| Some(**tab) != except && owned.idle())
            .map(|(tab, _)| *tab)
            .filter(|tab| {
                self.agent_tab_url(*tab).as_deref().and_then(site_of) == Some(site.clone())
            })
            .collect();
        for tab in idle {
            // Taken before ending, so the BrowserLeaseEnded event matches no
            // tab and the tab stays in its thread.
            let lease = self
                .thread_browser
                .tabs
                .get_mut(&tab)
                .and_then(|owned| owned.lease.take());
            if let Some(lease) = lease {
                let _ = self.engine.browser_lease_end(lease);
            }
        }
    }

    pub(super) fn lease_agent_tab(&mut self, tab: Tab) -> Result<BrowserLease, Error> {
        self.release_for_tab(tab);
        self.engine.browser_lease_start_guarded(tab)
    }

    pub(super) fn release_for_tab(&mut self, tab: Tab) {
        if let Some(url) = self.agent_tab_url(tab) {
            self.release_idle_leases(&url, Some(tab));
        }
    }

    /// Gets a tab without a lease ready to take its site's. False while
    /// another agent tab on the site is mid-call: the tab's calls wait for it
    /// (`pump_waiting_tabs`). A tab the user took over can stay that way for
    /// hours, so then they fail with a reason instead.
    pub(super) fn site_ready(&mut self, tab: Tab) -> bool {
        if !one_lease_per_site(self.engine.abi_minor()) {
            return true;
        }
        self.release_for_tab(tab);
        let Some(site) = self.agent_tab_url(tab).as_deref().and_then(site_of) else {
            return true;
        };
        let mut holders = self.thread_browser.tabs.iter().filter(|(other, owned)| {
            **other != tab
                && owned.holds_site()
                && self.agent_tab_url(**other).as_deref().and_then(site_of) == Some(site.clone())
        });
        let Some((_, holder)) = holders.next() else {
            return true;
        };
        if holder.paused {
            while let Some(frame) = self.next_browser_call(tab) {
                self.browser_reply(&frame, Err(SITE_TAKEN_OVER.into()));
            }
        }
        false
    }

    /// Sends the calls of tabs that waited for another tab's lease.
    pub(super) fn pump_waiting_tabs(&mut self, cx: &mut Context<Self>) {
        let waiting: Vec<_> = self
            .thread_browser
            .tabs
            .iter()
            .filter(|(_, owned)| owned.lease.is_none() && owned.ready() && !owned.queue.is_empty())
            .map(|(tab, _)| *tab)
            .collect();
        for tab in waiting {
            self.pump_browser_tab(tab, cx);
        }
    }

    /// A thread keeps a tab whose lease ended while the tab lives on: a click
    /// that leads to another site ends it, and so does a stalled action. The
    /// next call leases the page the tab shows now, and approvals guard that
    /// site like any other. A tab whose first page never loaded has nothing
    /// to lease. An outside agent's grant names one site, so it loses the tab.
    pub(super) fn browser_lease_ended(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let open = self.tabs().iter().any(|row| row.tab == tab);
        let kept = self
            .thread_browser
            .tabs
            .get_mut(&tab)
            .filter(|owned| open && !owned.opening)
            .and_then(|owned| {
                let run = self.thread_browser.runs.get_mut(&owned.run)?;
                run.outside.is_none().then_some((owned, run))
            });
        let Some((owned, run)) = kept else {
            self.clear_browser_tab(tab);
            self.pump_waiting_tabs(cx);
            return;
        };
        let (denied, held) = owned.lose_lease();
        for request in denied {
            let method = request["method"].as_str().unwrap_or("");
            let url = request["url"].as_str().unwrap_or("");
            run.effects
                .push(format!("{method} {url} · denied (the page moved on)"));
        }
        if let Some(frame) = held {
            self.browser_reply(&frame, Err(MOVED_ON.into()));
        }
        self.pump_browser_tab(tab, cx);
    }

    /// An event with an outcome: nothing waits for the user. The engine
    /// refuses programs and files it can't ask about before holding them, and
    /// the batch that led there says so in its own reply.
    pub(super) fn approval_over(&mut self, tab: Tab, approval: &Value, cx: &mut Context<Self>) {
        match approval["outcome"].as_str() {
            Some("refused") => {}
            outcome => {
                let ended = ended(outcome.unwrap_or(""));
                return self.approval_withdrawn(tab, &approval["id"], ended, cx);
            }
        }
        if let Some(owned) = self.thread_browser.tabs.get(&tab)
            && let Some(run) = self.thread_browser.runs.get_mut(&owned.run)
        {
            run.effects.push(refused_line(approval));
            if owned.opening && approval["kind"] == "download" {
                self.opened_a_download(tab, Err("jaal refused it."));
            }
        }
    }

    /// The address an agent opened is a download, so no page comes. Its lease
    /// ends next, which would tell the agent only that the tab closed, so the
    /// call that opened it hears what happened to the file first.
    pub(super) fn opened_a_download(&mut self, tab: Tab, what_happened: Result<&str, &str>) {
        let Some(frame) = self
            .thread_browser
            .tabs
            .get_mut(&tab)
            .and_then(|owned| owned.queue.pop_front())
        else {
            return;
        };
        let answer = |what: &str| format!("The address is a download, not a page. {what}");
        let reply = what_happened
            .map(|saved| json!({"download": answer(saved)}))
            .map_err(answer);
        self.browser_reply(&frame, reply);
    }

    /// Takes back a question the browser no longer waits on.
    fn approval_withdrawn(&mut self, tab: Tab, id: &Value, ended: Ended, cx: &mut Context<Self>) {
        let Some(owned) = self.thread_browser.tabs.get_mut(&tab) else {
            return;
        };
        let mut opened_download = false;
        if let Some(index) = owned.approvals.iter().position(|item| item["id"] == *id) {
            let request = owned.approvals.remove(index);
            opened_download = owned.opening && request["kind"] == "download";
            if let Some(run) = self.thread_browser.runs.get_mut(&owned.run) {
                let url = request["url"].as_str().unwrap_or("");
                let method = request["method"].as_str().unwrap_or("");
                run.effects
                    .push(format!("{method} {url} · {}", ended.receipt));
            }
        }
        if owned.approvals.is_empty()
            && owned.result.take().is_some()
            && let Some(frame) = owned.active.take()
        {
            self.browser_reply(&frame, Err(ended.act.into()));
        }
        if opened_download {
            self.opened_a_download(tab, Err(ended.opened));
        }
        self.pump_browser_tab(tab, cx);
    }
}
