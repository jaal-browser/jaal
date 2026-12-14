use super::*;

impl Shell {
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

    pub(in crate::shell) fn browser_tool(
        &mut self,
        run_id: &str,
        frame: Value,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.thread_browser.runs.get_mut(run_id) else {
            return;
        };
        if frame["threadId"] != run.thread || frame["runId"] != run_id {
            return;
        }
        let call = &frame["call"];
        if matches!(
            call["method"].as_str(),
            Some("rewind_search" | "rewind_recap" | "rewind_open")
        ) {
            if run.rewind {
                self.rewind_tool(frame, cx);
            } else {
                self.browser_reply(&frame, Err("Rewind Ask is off".into()));
            }
            return;
        }
        if !run.browser {
            self.browser_reply(&frame, Err("Browser use is off".into()));
            return;
        }
        run.step = call["title"].as_str().map(str::to_owned);
        let thread = run.thread.clone();
        let space = run.space;
        let outside = run.outside.as_ref().map(|outside| outside.window);
        let method = call["method"].as_str();
        if outside.is_some() && method == Some("list_accounts") {
            self.browser_reply(&frame, Err(BLOCKED.into()));
            return;
        }
        match method {
            Some("tabs") => {
                let result = self.manage_tabs(run_id, call);
                self.browser_reply(&frame, result);
            }
            Some("open") => match self.open_browser_tab(run_id, &thread, space, outside, call) {
                Ok(tab) => {
                    if let Some(owned) = self.thread_browser.tabs.get_mut(&tab) {
                        owned.queue.push_back(frame);
                    }
                    self.pump_browser_tab(tab, cx);
                }
                Err(error) => self.browser_reply(&frame, Err(error)),
            },
            Some(
                "snapshot" | "act" | "navigate" | "screenshot" | "read" | "find" | "sign_in"
                | "list_accounts" | "request_takeover",
            ) => {
                let tab_id = call["tab"].as_str();
                if let Some((&tab, owned)) = self
                    .thread_browser
                    .tabs
                    .iter_mut()
                    .find(|(_, item)| item.run == run_id && Some(item.id.as_str()) == tab_id)
                {
                    match method {
                        Some("request_takeover") => {
                            let paused = owned
                                .lease
                                .map_or(Ok(()), |lease| self.engine.browser_lease_pause(lease));
                            if paused.is_ok() {
                                owned.paused = true;
                                if outside.is_some() {
                                    let _ = self.engine.activate_tab(tab);
                                } else {
                                    self.activate_tab(tab, cx);
                                }
                            }
                            self.browser_reply(
                                &frame,
                                paused
                                    .map(|()| json!({"status": "needs_user"}))
                                    .map_err(|_| BLOCKED.into()),
                            );
                        }
                        _ => {
                            owned.queue.push_back(frame);
                            self.pump_browser_tab(tab, cx);
                        }
                    }
                } else {
                    self.browser_reply(&frame, Err(BLOCKED.into()));
                }
            }
            #[cfg(windows)]
            Some("fetch") => self.outside_fetch(frame, cx),
            _ => self.browser_reply(&frame, Err("Unknown browser tool".into())),
        }
        self.update_thread(cx);
        cx.notify();
    }

    fn manage_tabs(&mut self, id: &str, call: &Value) -> Result<Value, String> {
        let run = self.thread_browser.runs.get(id).ok_or(BLOCKED)?;
        if run.outside.is_some() {
            return self.outside_tab_list(id, call);
        }
        if let Some(tab) = call["close"].as_str() {
            return self.close_finished_tab(id, tab);
        }
        if let Some(attach) = call["attach"].as_str() {
            let thread = run.thread.clone();
            return self.attach_browser_tab(id, &thread, run.space, attach);
        }
        Ok(self.list_browser_tabs(id, run.space))
    }

    pub(super) fn close_finished_tab(&mut self, run: &str, id: &str) -> Result<Value, String> {
        let (&tab, owned) = self
            .thread_browser
            .tabs
            .iter()
            .find(|(_, item)| item.run == run && item.id == id)
            .ok_or(BLOCKED)?;
        // The first tool call can beat the sidebar's refresh of new threads.
        let session = self.thread_browser.runs.get(run).ok_or(BLOCKED)?;
        let place = popups::thread_place(&session.thread, session.space).ok_or(BLOCKED)?;
        if !owned.disposable
            || self.active == Some(tab)
            || self.places.get(&tab) != Some(&place)
            || !owned.ready()
            || owned.result.is_some()
            || !owned.queue.is_empty()
        {
            return Err(BLOCKED.into());
        }
        self.engine
            .close_tab(tab)
            .map_err(|error| error.to_string())?;
        // Chromium can defer or cancel the close for beforeunload. Keep the
        // guard in place until TabRemoved and never retry a cancelled close.
        if let Some(owned) = self.thread_browser.tabs.get_mut(&tab) {
            owned.disposable = false;
        }
        Ok(json!({"closeRequested": true}))
    }

    fn outside_tab_list(&self, run: &str, call: &Value) -> Result<Value, String> {
        if call["attach"].is_string() || call["close"].is_string() {
            return Err(BLOCKED.into());
        }
        let tabs: Vec<_> = self
            .thread_browser
            .tabs
            .values()
            .filter(|tab| tab.run == run)
            .map(|tab| {
                let (url, title) = tab.page.clone().unwrap_or_default();
                json!({"tab":tab.id, "title":title, "url":url})
            })
            .collect();
        Ok(json!(tabs))
    }
}
