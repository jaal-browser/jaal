use super::*;

impl Shell {
    /// The thread tab that opened a new tab. The engine doesn't say who
    /// opened it, and Chrome's index for it doesn't help: agent tabs move to
    /// the top of the strip. So it is the agent tab mid-`act`, when exactly
    /// one is. Tabs jaal opens itself never get here (`openers.ours`).
    fn agent_opener(&self) -> Option<Tab> {
        let mut acting = self.thread_browser.tabs.iter().filter(|(_, owned)| {
            owned
                .active
                .as_ref()
                .is_some_and(|frame| frame["call"]["method"] == "act")
        });
        let (tab, _) = acting.next()?;
        acting.next().is_none().then_some(*tab)
    }

    /// Puts a tab an agent's click opened under the agent's thread, so the
    /// agent can use it. The next reply to that run names it.
    pub(in crate::shell) fn adopt_agent_popup(&mut self, tab: Tab, index: usize) -> Option<Place> {
        let opener = self.agent_opener()?;
        let owned = self.thread_browser.tabs.get(&opener)?;
        let place @ Place::Thread { .. } = *self.places.get(&opener)? else {
            return None;
        };
        let mut entry = AgentTab::new(owned.run.clone(), owned.thread.clone());
        entry.opening = true;
        entry.announced = false;
        self.thread_browser.tabs.insert(tab, entry);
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
