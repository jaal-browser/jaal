use super::*;

impl Shell {
    pub(in crate::shell) fn is_internal_cleanup_lease(&self, lease: BrowserLease) -> bool {
        self.cleanup.internal_leases.contains(&lease)
    }

    pub(in crate::shell) fn end_cleanup_digest_on_activation(&mut self, tab: Tab) {
        if self
            .cleanup
            .digest_lease
            .is_some_and(|lease| lease.tab == tab)
            && let Some(lease) = self.cleanup.digest_lease.take()
        {
            let _ = self.engine.browser_lease_end(lease);
        }
    }

    fn cleanup_visible_for_three_seconds(&self, tab: Tab, url: &str) -> bool {
        self.tracks
            .get(&tab)
            .and_then(|track| track.pages.last())
            .is_some_and(|page| page.url == url && page.front_secs >= 3)
    }

    pub(in crate::shell) fn schedule_cleanup_digest(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let Some(row) = self.row_for(tab) else { return };
        let url = row.url.clone();
        if !self.settings.ai.cleanup_on()
            || self.cleanup.path.is_none()
            || row.loading
            || !self.cleanup_visible_for_three_seconds(tab, &url)
            || self.cleanup.digests.contains_key(&url)
            || self.cleanup.digest_lease.is_some()
            || self
                .cleanup_candidate(tab)
                .is_none_or(|page| domain_only(&page.host, false, REWIND_SKIP_SITES))
        {
            return;
        }
        let engine = self.engine;
        let rewind = self.take_rewind_departure(tab);
        cx.spawn(async move |this, cx| {
            if let Some(departure) = rewind {
                let _ = departure.await;
            }
            let lease = this
                .update(cx, |shell, _| {
                    if shell.active == Some(tab)
                        || shell.cleanup.digest_lease.is_some()
                        || shell.row_for(tab).is_none_or(|row| row.url != url)
                    {
                        return None;
                    }
                    let lease = engine.browser_lease_start(tab).ok()?;
                    shell.cleanup.digest_lease = Some(lease);
                    shell.cleanup.internal_leases.push_back(lease);
                    if shell.cleanup.internal_leases.len() > 32 {
                        shell.cleanup.internal_leases.pop_front();
                    }
                    Some(lease)
                })
                .ok()
                .flatten();
            let Some(lease) = lease else { return };
            let text =
                crate::shell::cleanup_digest::read(engine, lease, cx.background_executor()).await;
            let _ = this.update(cx, |shell, _| {
                if shell.cleanup.digest_lease == Some(lease) {
                    shell.cleanup.digest_lease = None;
                }
                if shell.active != Some(tab)
                    && shell.settings.ai.cleanup_on()
                    && shell.row_for(tab).is_some_and(|row| row.url == url)
                    && let Some(text) = text
                {
                    if shell.cleanup.digests.len() >= 128 {
                        shell.cleanup.digests.clear();
                    }
                    shell.cleanup.digests.insert(url, text);
                }
            });
        })
        .detach();
    }
}
