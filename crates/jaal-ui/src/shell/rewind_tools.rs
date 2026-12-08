use gpui::Context;
use serde_json::{Value, json};

use super::Shell;
use crate::rewind::{RecordingPolicy, Store};

impl Shell {
    pub(super) fn rewind_ask_on(&self) -> bool {
        self.settings.ai.threads_on()
            && self.settings.ai.rewind_ask
            && self.settings.rewind.enabled
            && self.settings.rewind.index_text
            && self.ai.profile().is_some()
    }

    pub(super) fn rewind_tool(&mut self, frame: Value, cx: &mut Context<Self>) {
        let profile = self.ai.profile().filter(|_| self.rewind_ask_on());
        let Some(profile) = profile.map(std::path::Path::to_owned) else {
            self.browser_reply(&frame, Err("Rewind Ask is off".into()));
            return;
        };
        let policy = self.settings.rewind.clone();
        let call = frame["call"].clone();
        let open = call["method"] == "rewind_open";
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let store = Store::open_read(&profile).map_err(|_| "Rewind is unavailable")?;
                    lookup(store.as_ref(), &policy, &call)
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                if !shell.browser_run_active(&frame) {
                    return;
                }
                let result = if !shell.rewind_ask_on() {
                    Err("Rewind Ask is off".into())
                } else if open {
                    result.and_then(|link| {
                        let url = link["url"].as_str().ok_or("This visit is unavailable")?;
                        let site = link["site"].as_str().ok_or("This visit is unavailable")?;
                        if !shell.settings.rewind.allows_site(site)
                            || !url::Url::parse(url).is_ok_and(|url| {
                                matches!(url.scheme(), "https" | "http")
                                    && url.host_str() == Some(site)
                                    && url.username().is_empty()
                                    && url.password().is_none()
                            })
                        {
                            return Err("This visit is unavailable".into());
                        }
                        shell.open_tab(url, cx);
                        Ok(json!("Opened the Rewind visit"))
                    })
                } else {
                    result.map(|value| {
                        // The skip list may have changed while the read was queued.
                        let rows = value
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|row| {
                                url::Url::parse(row["url"].as_str().unwrap_or_default())
                                    .ok()
                                    .and_then(|url| url.host_str().map(str::to_owned))
                                    .is_some_and(|site| shell.settings.rewind.allows_site(&site))
                            })
                            .collect::<Vec<_>>();
                        json!(rows)
                    })
                };
                shell.browser_reply(&frame, result);
            });
        })
        .detach();
    }
}

fn lookup(store: Option<&Store>, policy: &RecordingPolicy, call: &Value) -> Result<Value, String> {
    if call["method"] == "rewind_open" {
        let id = call["visit"].as_i64().ok_or("Invalid Rewind visit")?;
        let (site, url) = store
            .ok_or("This visit is unavailable")?
            .visit_link(id)
            .map_err(|_| "Rewind is unavailable")?
            .ok_or("This visit is unavailable")?;
        return Ok(json!({"site": site, "url": url}));
    }
    let Some(store) = store else {
        return Ok(json!([]));
    };
    let start = call["start"].as_i64().unwrap_or(0);
    let end = call["end"].as_i64().unwrap_or(i64::MAX);
    let search = call["method"] == "rewind_search";
    let query = if search {
        Some(call["query"].as_str().ok_or("Invalid Rewind search")?)
    } else {
        None
    };
    if start >= end || (!search && (call["start"].is_null() || call["end"].is_null())) {
        return Err("Invalid Rewind time range".into());
    }
    let rows = store
        .ranked(query, (start, end), call["site"].as_str(), 8, 0, policy)
        .map_err(|_| "Rewind is unavailable")?;
    Ok(json!(rows))
}
