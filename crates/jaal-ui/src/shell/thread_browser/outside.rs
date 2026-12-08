use super::*;
use futures::channel::oneshot;
use jaal_engine::Window;

pub(super) struct OutsideCall {
    pub(super) run: String,
    pub(super) reply: oneshot::Sender<Result<Value, String>>,
}

impl Shell {
    pub(in crate::shell) fn outside_browser_owns(&self, tab: Tab) -> bool {
        self.thread_browser
            .tabs
            .get(&tab)
            .and_then(|owned| self.thread_browser.runs.get(&owned.run))
            .is_some_and(|run| run.outside_window.is_some())
    }

    pub(in crate::shell) fn begin_outside_browser(
        &mut self,
        window: Window,
        space: u64,
        thread: String,
        run: String,
        title: String,
        cx: &mut Context<Self>,
    ) {
        self.thread_browser.runs.insert(
            run.clone(),
            Run {
                thread: thread.clone(),
                space,
                browser: true,
                rewind: false,
                pages: Vec::new(),
                effects: Vec::new(),
                step: None,
                outside_window: Some(window),
            },
        );
        let (send, mut events) = mpsc::unbounded();
        let started = self.ai.send_with_browser_events(json!({
            "method":"outside-begin", "threadId":thread, "runId":run, "space":space, "text":title
        }), send);
        self.start_thread_clock(cx);
        cx.spawn(async move |this, cx| {
            if matches!(started.await, Ok(Ok(_))) {
                while let Some(event) = events.next().await {
                    if this
                        .update(cx, |shell, cx| {
                            if event["kind"] == "outside-result" {
                                if let Some(call) = event["id"]
                                    .as_str()
                                    .and_then(|id| shell.thread_browser.outside_calls.remove(id))
                                {
                                    let result = match event["error"].as_str() {
                                        Some(error) => Err(error.to_owned()),
                                        None => Ok(event["value"].clone()),
                                    };
                                    let _ = call.reply.send(result);
                                }
                            } else {
                                shell.browser_tool(&run, event, cx);
                            }
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            }
            let _ = this.update(cx, |shell, cx| {
                shell.end_browser_run(&run, cx);
                shell.clear_outside_session(&thread);
            });
        })
        .detach();
    }

    pub(in crate::shell) fn dispatch_outside_browser(
        &mut self,
        run: &str,
        name: String,
        arguments: Value,
        reply: oneshot::Sender<Result<Value, String>>,
        cx: &mut Context<Self>,
    ) {
        let Some(work) = self
            .thread_browser
            .runs
            .get(run)
            .filter(|work| work.outside_window.is_some())
        else {
            let _ = reply.send(Err("Outside browser session ended".into()));
            return;
        };
        let call = ai::id();
        self.thread_browser.outside_calls.insert(
            call.clone(),
            OutsideCall {
                run: run.to_owned(),
                reply,
            },
        );
        let accepted = self.ai.send(json!({
            "method":"outside-call", "threadId":work.thread, "runId":run, "callId":call,
            "name":name, "arguments":arguments
        }));
        cx.spawn(async move |this, cx| {
            if let Err(error) = accepted
                .await
                .unwrap_or_else(|_| Err("Browser service stopped".into()))
            {
                let _ = this.update(cx, |shell, _| {
                    if let Some(call) = shell.thread_browser.outside_calls.remove(&call) {
                        let _ = call.reply.send(Err(error));
                    }
                });
            }
        })
        .detach();
    }

    pub(in crate::shell) fn stop_outside_browser(
        &mut self,
        run: &str,
        delegated: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(work) = self
            .thread_browser
            .runs
            .get(run)
            .filter(|work| work.outside_window.is_some())
        {
            let thread = work.thread.clone();
            self.end_browser_run(run, cx);
            if !self.settings.ai.enabled {
                return;
            }
            let method = if delegated {
                "interrupt"
            } else {
                "outside-stop"
            };
            drop(
                self.ai
                    .send(json!({"method":method, "threadId":thread, "runId":run})),
            );
        }
    }
}
