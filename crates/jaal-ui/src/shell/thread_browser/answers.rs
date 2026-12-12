//! The user's answer to what the browser holds for an agent: a yes or no to
//! a request or a download, and the files for an upload.

use jaal_engine::UploadOutcome;

use super::*;

impl Shell {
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
        let Some(request) = owned.approvals.iter().find(|item| item["id"] == id) else {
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
        // An upload takes files, not a yes.
        if approved && request["kind"] == "upload" {
            self.choose_upload(thread, tab, id, cx);
            return;
        }
        let resolution = self.engine.browser_approval_resolve(lease, id, approved);
        self.settle_browser_request(tab, id, approved, resolution, cx);
    }

    /// Opens the system's file picker for the upload `id` and gives the page
    /// what the user picks. Closing the picker leaves the question open.
    fn choose_upload(&mut self, thread: &str, tab: Tab, id: &str, cx: &mut Context<Self>) {
        let Some(owned) = self
            .thread_browser
            .tabs
            .get_mut(&tab)
            .filter(|owned| owned.thread == thread)
        else {
            return;
        };
        let Some(request) = owned.approvals.iter_mut().find(|item| item["id"] == id) else {
            return;
        };
        // The card and the thread both ask, and one picker is enough.
        if request["choosing"] == true {
            return;
        }
        request["choosing"] = json!(true);
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: request["upload"]["multiple"] == true,
            prompt: None,
        });
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let files = match picked.await {
                Ok(Ok(Some(paths))) => paths
                    .into_iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect(),
                _ => Vec::new(),
            };
            let _ = this.update(cx, |shell, cx| shell.supply_upload(tab, id, files, cx));
        })
        .detach();
        self.sync_over_tabs(cx);
        self.update_thread(cx);
        cx.notify();
    }

    fn supply_upload(&mut self, tab: Tab, id: String, files: Vec<String>, cx: &mut Context<Self>) {
        // The request can end while the picker is open.
        let Some((lease, request)) = self.thread_browser.tabs.get_mut(&tab).and_then(|owned| {
            let request = owned.approvals.iter_mut().find(|item| item["id"] == id)?;
            Some((owned.lease?, request))
        }) else {
            return;
        };
        // Until the engine has taken the files, a second picker would only
        // collect ones it drops.
        request["choosing"] = json!(!files.is_empty());
        if !files.is_empty() {
            let (send, receive) = futures::channel::oneshot::channel();
            let sent = self
                .engine
                .browser_upload_supply(lease, &id, &files, move |outcome| {
                    let _ = send.send(outcome);
                });
            if let Err(error) = sent {
                self.upload_answered(tab, &id, Err(error), cx);
            } else {
                cx.spawn(async move |this, cx| {
                    let outcome = receive.await.unwrap_or(Err(Error::Gone));
                    let _ =
                        this.update(cx, |shell, cx| shell.upload_answered(tab, &id, outcome, cx));
                })
                .detach();
            }
        }
        self.sync_over_tabs(cx);
        self.update_thread(cx);
        cx.notify();
    }

    fn upload_answered(
        &mut self,
        tab: Tab,
        id: &str,
        outcome: Result<UploadOutcome, Error>,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            Ok(UploadOutcome::Supplied) => {
                self.settle_browser_request(tab, id, true, Ok(()), cx);
            }
            Ok(UploadOutcome::MissingFile) => {
                if let Some(owned) = self.thread_browser.tabs.get_mut(&tab)
                    && let Some(request) = owned.approvals.iter_mut().find(|item| item["id"] == id)
                {
                    request["missing"] = json!(true);
                    request["choosing"] = json!(false);
                }
                self.update_thread(cx);
            }
            Err(error) => {
                crate::log(&format!("ui: an upload's files weren't taken: {error}"));
                // It must not stay held with no question left to answer it.
                let lease = self
                    .thread_browser
                    .tabs
                    .get(&tab)
                    .and_then(|owned| owned.lease);
                if let Some(lease) = lease {
                    let _ = self.engine.browser_approval_resolve(lease, id, false);
                }
                self.settle_browser_request(tab, id, true, Err(error), cx);
            }
        }
        self.sync_over_tabs(cx);
        cx.notify();
    }

    /// Takes an answered request off its tab, notes it on the run's receipt
    /// and lets the agent's call go on.
    fn settle_browser_request(
        &mut self,
        tab: Tab,
        id: &str,
        approved: bool,
        resolution: Result<(), Error>,
        cx: &mut Context<Self>,
    ) {
        let Some(owned) = self.thread_browser.tabs.get_mut(&tab) else {
            return;
        };
        let Some(index) = owned.approvals.iter().position(|item| item["id"] == id) else {
            return;
        };
        let request = owned.approvals.remove(index);
        let opened_download = owned.opening && request["kind"] == "download";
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
        if opened_download {
            let outcome = if approved && resolution.is_ok() {
                Ok("The user approved it, so it's going to their Downloads folder.")
            } else {
                Err("The user denied it.")
            };
            self.opened_a_download(tab, outcome);
        } else if owned.approvals.is_empty()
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
}
