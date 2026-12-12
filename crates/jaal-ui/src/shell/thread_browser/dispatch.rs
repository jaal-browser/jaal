use super::*;

impl Shell {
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
                if outside.is_some() {
                    self.browser_reply(&frame, self.outside_tab_list(run_id, call));
                } else if let Some(attach) = call["attach"].as_str() {
                    let result = self.attach_browser_tab(run_id, &thread, space, attach);
                    self.browser_reply(&frame, result);
                } else {
                    self.browser_reply(&frame, Ok(self.list_browser_tabs(run_id, space)));
                }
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
                "snapshot" | "act" | "screenshot" | "read" | "find" | "sign_in" | "list_accounts"
                | "request_takeover",
            ) => {
                let tab_id = call["tab"].as_str();
                if let Some((&tab, owned)) = self
                    .thread_browser
                    .tabs
                    .iter_mut()
                    .find(|(_, item)| item.run == run_id && Some(item.id.as_str()) == tab_id)
                {
                    match method {
                        Some("sign_in") if outside.is_some() => {
                            self.browser_reply(&frame, Ok(json!({"status":"needs_user"})))
                        }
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

    fn outside_tab_list(&self, run: &str, call: &Value) -> Result<Value, String> {
        if call["attach"].is_string() {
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
