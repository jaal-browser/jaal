use super::*;

/// The engine's request guard holds one lease per site at a time
/// (`BeginGuardingServiceWorkers`), so a second agent tab on a site another
/// agent tab holds can't be leased: its open times out after 5 s. The shell
/// takes the lease from an idle tab on that site first. That tab leases again
/// the next time the agent uses it (`pump_browser_tab`).
fn site_of(url: &str) -> Option<url::Origin> {
    url::Url::parse(url)
        .ok()
        .map(|url| url.origin())
        .filter(url::Origin::is_tuple)
}

impl Shell {
    fn agent_tab_url(&self, tab: Tab) -> Option<String> {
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
        let Some(site) = site_of(url) else {
            return;
        };
        let idle: Vec<Tab> = self
            .thread_browser
            .tabs
            .iter()
            .filter(|(tab, owned)| {
                Some(**tab) != except
                    && owned.lease.is_some()
                    && owned.active.is_none()
                    && owned.queue.is_empty()
                    && !owned.paused
                    && !owned.opening
                    && owned.sign_in.is_none()
                    && owned.approvals.is_empty()
            })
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

    /// A thread keeps a tab whose lease ended while the tab lives on: a click
    /// that leads to another site ends it, and so does a stalled action. The
    /// next call leases the page the tab shows now, and approvals guard that
    /// site like any other. An outside agent's grant names one site, so it
    /// loses the tab.
    pub(super) fn browser_lease_ended(&mut self, tab: Tab) {
        let thread = self.thread_browser.tabs.get(&tab).is_some_and(|owned| {
            self.thread_browser
                .runs
                .get(&owned.run)
                .is_some_and(|run| run.outside_window.is_none())
        });
        let open = self.tabs().iter().any(|row| row.tab == tab);
        match self.thread_browser.tabs.get_mut(&tab) {
            Some(owned) if thread && open => owned.lease = None,
            _ => self.clear_browser_tab(tab),
        }
    }
}
