//! The user's answer to what the browser holds for an agent: a yes or no to
//! a request or a download.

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
        let mut resolution = self.engine.browser_approval_resolve(lease, id, approved);
        // An upload takes files, not a yes. Cancel it, or it stays held.
        let needs_file = approved && resolution == Err(Error::Invalid);
        if needs_file {
            resolution = self.engine.browser_approval_resolve(lease, id, false);
        }
        let request = owned.approvals.remove(index);
        let opened_download = owned.opening && request["kind"] == "download";
        if let Some(run) = self.thread_browser.runs.get_mut(&owned.run) {
            let url = request["url"].as_str().unwrap_or("");
            let method = request["method"].as_str().unwrap_or("");
            let outcome = if resolution.is_err() {
                "failed"
            } else if needs_file {
                "cancelled (no file chosen)"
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
            } else if needs_file {
                Err("No file was chosen, so the upload was cancelled".into())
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
