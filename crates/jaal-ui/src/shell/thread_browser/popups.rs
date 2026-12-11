use super::*;

/// How long a tab a page opened may take to show its page. One that stays on
/// about:blank or a blob: URL never does, and its calls should fail, not wait.
const OPENING_LIMIT: Duration = Duration::from_secs(5);

pub(super) fn thread_place(thread: &str, space: u64) -> Option<Place> {
    let owner = u128::from_str_radix(&thread.replace('-', ""), 16).ok()?;
    Some(Place::Thread {
        space,
        owner: owner.to_be_bytes(),
    })
}

impl AgentTab {
    /// Running an `act`, not waiting for the user. While it waits, up to ten
    /// minutes, a new tab is the user's.
    pub(super) fn acting(&self) -> bool {
        !self.paused
            && self.approvals.is_empty()
            && self.result.is_none()
            && self
                .active
                .as_ref()
                .is_some_and(|frame| frame["call"]["method"] == "act")
    }
}

impl Shell {
    /// The thread tab that opened a new tab. The engine doesn't say who
    /// opened it, and Chrome's index for it doesn't help: agent tabs move to
    /// the top of the strip. So it is the agent tab mid-`act`, when exactly
    /// one is. Tabs jaal opens itself never get here (`openers.ours`).
    fn agent_opener(&self) -> Option<Tab> {
        let mut acting = self
            .thread_browser
            .tabs
            .iter()
            .filter(|(_, owned)| owned.acting());
        let (tab, _) = acting.next()?;
        acting.next().is_none().then_some(*tab)
    }

    /// Puts a tab an agent's click opened under the agent's thread, so the
    /// agent can use it. The next reply to that run names it.
    pub(in crate::shell) fn adopt_agent_popup(
        &mut self,
        tab: Tab,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<Place> {
        let opener = self.agent_opener()?;
        let owned = self.thread_browser.tabs.get(&opener)?;
        // The page the user asked about keeps its own place in the sidebar.
        let run = self.thread_browser.runs.get(&owned.run)?;
        let place = thread_place(&owned.thread, run.space)?;
        let mut entry = AgentTab::new(owned.run.clone(), owned.thread.clone());
        entry.opening = true;
        entry.announced = false;
        let identity = entry.id.clone();
        self.thread_browser.tabs.insert(tab, entry);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(OPENING_LIMIT).await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(owned) = shell.thread_browser.tabs.get_mut(&tab)
                    && owned.id == identity
                    && owned.opening
                {
                    owned.opening = false;
                    shell.pump_browser_tab(tab, cx);
                }
            });
        })
        .detach();
        crate::log(&format!("ui: agent tab opened a tab at {index}"));
        Some(place)
    }

    /// Adds the IDs of tabs this run's pages opened since its last reply.
    pub(super) fn announce_opened(&mut self, run: &str, value: &mut Value) {
        if !value.is_object() {
            return;
        }
        let opened: Vec<_> = self
            .thread_browser
            .tabs
            .values_mut()
            .filter(|owned| owned.run == run && !owned.announced)
            .map(|owned| {
                owned.announced = true;
                owned.id.clone()
            })
            .collect();
        if !opened.is_empty() {
            value["opened"] = json!(opened);
        }
    }
}
