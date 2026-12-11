//! An outside client's `exec` and `jaal session` requests.

use jaal_cli::{EXEC_WAIT, sessions::Session};

use super::*;

const TEXT: usize = 64_000;
/// How often a run nobody waits on is checked for its end.
const IDLE_POLL: Duration = Duration::from_secs(2);

/// Who gets an `exec`'s reply, and how long jaal holds it.
type Waiter = (SyncSender<Reply>, Duration);

fn refuse(waiter: Option<Waiter>, message: &str) {
    match waiter {
        Some((reply, _)) => fail(reply, message),
        None => crate::log(&format!("ui: queued outside message not sent: {message}")),
    }
}

/// What `exec` and `session inspect` print for a session.
fn task_result(ai: &ai::Ai, session: &Session) -> serde_json::Value {
    let result = ai.run_result(&session.thread, &session.run);
    json!({
        "session":session.thread, "status":result.status, "text":result.text,
        "error":result.error,
    })
}

impl Shell {
    pub(super) fn outside_session_request(
        &mut self,
        key: &str,
        place: (Window, u64),
        request: Request,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.outside_agents.connected.get_mut(key) else {
            return;
        };
        match request {
            Request::SessionList {} => {
                let value = client
                    .sessions
                    .list()
                    .map(|session| {
                        let status = self.ai.run_result(&session.thread, &session.run).status;
                        json!({"id":session.thread, "status":status})
                    })
                    .collect();
                let _ = reply.try_send(Reply::Ok { value });
            }
            Request::SessionInspect { session } => {
                let Some(session) = client.sessions.find(&session) else {
                    return fail(reply, "Unknown outside session");
                };
                let mut value = task_result(&self.ai, session);
                value["queued"] = session.queue.len().into();
                let _ = reply.try_send(Reply::Ok { value });
            }
            Request::SessionStop { session } => {
                if client.sessions.active_on(&session).is_none() {
                    return fail(reply, "Unknown outside session");
                }
                self.stop_outside_thread(&session, cx);
                let _ = reply.try_send(Reply::Ok {
                    value: json!({"status":"stopped"}),
                });
            }
            Request::SessionArchive { session } => {
                if client.sessions.find(&session).is_none() {
                    return fail(reply, "Unknown outside session");
                }
                self.archive_thread(&session, cx);
                if let Some(client) = self.outside_agents.connected.get_mut(key) {
                    client.sessions.forget(&session);
                }
                let _ = reply.try_send(Reply::Ok {
                    value: json!({"status":"archived"}),
                });
            }
            Request::SessionSteer { session, text } => {
                self.steer_outside_agent(key, &session, text, reply, cx);
            }
            Request::SessionQueue { session, text } => {
                if text.trim().is_empty() || text.len() > TEXT {
                    return fail(reply, "Provide a message of up to 64 KB");
                }
                match client.sessions.queue(&session, text) {
                    Ok(queued) => {
                        let value = json!({"session":session, "status":"queued", "queued":queued});
                        let _ = reply.try_send(Reply::Ok { value });
                    }
                    Err(error) => fail(reply, error),
                }
            }
            Request::Exec {
                task,
                session,
                wait_secs,
            } => {
                let wait = wait_secs.map_or(EXEC_WAIT, Duration::from_secs);
                let waiter = Some((reply, wait.min(EXEC_WAIT)));
                self.start_outside_task(key, place, session, task, waiter, cx);
            }
            Request::Status {} | Request::Tool { .. } => fail(reply, "Unknown outside request"),
        }
    }

    fn steer_outside_agent(
        &self,
        key: &str,
        session: &str,
        text: String,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self
            .outside_agents
            .connected
            .get(key)
            .and_then(|client| client.sessions.active_on(session))
        else {
            return fail(reply, "Unknown outside session");
        };
        let method = if active.delegated {
            "steer"
        } else {
            "outside-steer"
        };
        let job = self.ai.send(json!({
            "method":method, "threadId":active.thread, "runId":active.run, "text":text,
        }));
        cx.spawn(async move |_, _| match job.await {
            Ok(Ok(_)) => {
                let _ = reply.try_send(Reply::Ok {
                    value: json!({"status":"recorded"}),
                });
            }
            Ok(Err(error)) => fail(reply, error),
            Err(_) => fail(reply, "Browser session ended"),
        })
        .detach();
    }

    /// Runs `task` on jaal's own agent, in a new thread or in one of the
    /// client's earlier `exec` sessions. The waiter gets the result when the
    /// task ends, or `running` once its wait passes. The run is watched to
    /// its end either way, so queued messages follow it.
    fn start_outside_task(
        &mut self,
        key: &str,
        (window, space): (Window, u64),
        resume: Option<String>,
        task: String,
        waiter: Option<Waiter>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.outside_agents.connected.get_mut(key) else {
            return;
        };
        if task.trim().is_empty() || task.len() > TEXT {
            return refuse(waiter, "Provide a task of up to 64 KB");
        }
        if let Err(error) = client.sessions.can_delegate(resume.as_deref()) {
            return refuse(waiter, error);
        }
        // A thread the user went on with holds the user's own work, which a
        // resumed run would carry back to the client.
        if let Some(earlier) = resume
            .as_deref()
            .and_then(|thread| client.sessions.find(thread))
            && !self.ai.run_result(&earlier.thread, &earlier.run).latest
        {
            return refuse(
                waiter,
                "The user went on with this thread. Start a new session with exec",
            );
        }
        let session = Session {
            thread: resume.unwrap_or_else(ai::id),
            run: ai::id(),
            delegated: true,
            queue: Vec::new(),
        };
        client.sessions.begin(session.clone());
        let choice = self.outside_choice(&session.thread, space);
        let mut request =
            ai::ask_request(&session.thread, space, &session.run, &task, &choice, None);
        let Some(events) = self.prepare_browser_for_window(&mut request, Some(window), cx) else {
            self.cancel_outside_run(key, &session.run);
            return refuse(waiter, "A4 browser tools are unavailable in this build");
        };
        if self
            .ai
            .threads
            .iter()
            .any(|thread| thread.id == session.thread && thread.closed)
        {
            drop(self.ai.send(json!({
                "method":"shelve", "threadId":session.thread, "closed":false,
            })));
        }
        let accepted = self.ai.send_with_browser_events(request, events);
        self.start_thread_clock(cx);
        let key = key.to_owned();
        cx.spawn(async move |this, cx| {
            let accepted = accepted
                .await
                .unwrap_or_else(|_| Err("Browser service stopped".into()));
            if let Err(error) = accepted {
                let _ = this.update(cx, |shell, _| shell.cancel_outside_run(&key, &session.run));
                return refuse(waiter, &error);
            }
            let mut waiter = waiter.map(|(reply, wait)| (reply, Instant::now() + wait));
            loop {
                let polled =
                    this.update(cx, |shell, cx| shell.poll_outside_task(&key, &session, cx));
                let ended = match polled {
                    Ok(Some(value)) => Some(Reply::Ok { value }),
                    Ok(None) => None,
                    Err(_) => Some(Reply::Error {
                        message: "Browser session ended".into(),
                    }),
                };
                if let Some(result) = ended {
                    if let Some((reply, _)) = waiter {
                        let _ = reply.try_send(result);
                    }
                    return;
                }
                if let Some((reply, _)) =
                    waiter.take_if(|(_, deadline)| Instant::now() >= *deadline)
                {
                    let value = json!({"session":session.thread, "status":"running"});
                    let _ = reply.try_send(Reply::Ok { value });
                }
                let pause = match &waiter {
                    Some(_) => Duration::from_millis(350),
                    None => IDLE_POLL,
                };
                cx.background_executor().timer(pause).await;
            }
        })
        .detach();
    }

    /// The provider and model for a task. A resumed thread keeps its
    /// provider, as the user's own follow-ups do.
    fn outside_choice(&self, thread: &str, space: u64) -> ai::providers::Choice {
        let ai = &self.settings.ai;
        if let Some(thread) = self.ai.threads.iter().find(|known| known.id == thread) {
            return ai::providers::Choice {
                provider: thread.provider.clone(),
                model: ai.model(&thread.provider).to_owned(),
            };
        }
        let space = self.settings.space_models.get(&space);
        ai::providers::choice(ai, self.providers.as_ref(), space)
    }

    fn cancel_outside_run(&mut self, key: &str, run: &str) {
        if let Some(client) = self.outside_agents.connected.get_mut(key) {
            client.sessions.cancel(run);
        }
    }

    /// The task's result once its run ended or the session was stopped,
    /// archived or revoked. Starts the next queued message, if any.
    fn poll_outside_task(
        &mut self,
        key: &str,
        session: &Session,
        cx: &mut Context<Self>,
    ) -> Option<serde_json::Value> {
        self.refresh_threads(cx);
        let mut value = task_result(&self.ai, session);
        // A read that failed once has no status. The next poll gets it.
        let running = matches!(value["status"].as_str(), Some("running" | "") | None);
        let client = self
            .outside_agents
            .connected
            .get_mut(key)
            .filter(|client| client.sessions.is_active_run(&session.run));
        let Some(client) = client else {
            // The stop reaches jaal-ai a moment after the session ends here.
            if running {
                value["status"] = "interrupted".into();
            }
            return Some(value);
        };
        if running {
            return None;
        }
        let mut queue = client
            .sessions
            .finish(&session.run, value["status"] == "completed");
        let place = self.outside_agents.window.zip(self.outside_agents.space);
        if let Some(place) = place
            && !queue.is_empty()
        {
            let next = queue.remove(0);
            let thread = Some(session.thread.clone());
            self.start_outside_task(key, place, thread, next, None, cx);
            if let Some(client) = self.outside_agents.connected.get_mut(key) {
                for text in queue {
                    let _ = client.sessions.queue(&session.thread, text);
                }
            }
        }
        Some(value)
    }
}
