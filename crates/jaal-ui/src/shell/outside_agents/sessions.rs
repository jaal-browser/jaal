//! An outside client's `exec` and `jaal session` requests.

use futures::future::{Either, select};
use jaal_cli::{
    EXEC_WAIT,
    sessions::{Session, Sessions},
};
use serde_json::Value;

use super::*;

const TEXT: usize = 64_000;
/// How often a run nobody waits on is checked for its end.
const IDLE_POLL: Duration = Duration::from_secs(2);
/// How long a stop waits for jaal-ai to end the run.
const STOP_WAIT: Duration = Duration::from_secs(10);

/// Who gets an `exec`'s reply, and when jaal answers `running` instead.
type Waiter = (SyncSender<Reply>, Instant);

fn valid(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= TEXT
}

fn not_running(sessions: &Sessions, thread: &str) -> &'static str {
    match sessions.find(thread) {
        Some(_) => "This session has already ended",
        None => "Unknown outside session",
    }
}

impl Shell {
    pub(super) fn read_outside_sessions(
        &mut self,
        caller: &Caller,
        request: Request,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        self.settle_outside_task(caller, cx);
        let Some(sessions) = self.outside_agents.callers.sessions(caller) else {
            return;
        };
        let value = match request {
            Request::SessionList {} => sessions
                .list()
                .map(|session| {
                    let status =
                        self.outside_result(caller, session, &session.run)["status"].take();
                    json!({"id":session.thread, "status":status})
                })
                .collect(),
            Request::SessionInspect { session, run } => {
                let Some(session) = sessions.find(&session) else {
                    return fail(reply, "Unknown outside session");
                };
                let run = run.as_ref().unwrap_or(&session.run);
                if !session.has_run(run) {
                    return fail(reply, "Unknown run in this session");
                }
                let mut value = self.outside_result(caller, session, run);
                value["queued"] = session.queue.len().into();
                value
            }
            _ => return fail(reply, "Unknown outside request"),
        };
        let _ = reply.try_send(Reply::Ok { value });
    }

    pub(super) fn outside_session_request(
        &mut self,
        caller: &Caller,
        request: Request,
        (reply, arrived): (SyncSender<Reply>, Instant),
        cx: &mut Context<Self>,
    ) {
        self.settle_outside_task(caller, cx);
        let Some(sessions) = self.outside_agents.callers.sessions(caller) else {
            return;
        };
        match request {
            Request::SessionStop { session } => {
                let Some(active) = sessions.active_on(&session) else {
                    return fail(reply, not_running(sessions, &session));
                };
                let active = active.clone();
                self.stop_outside_thread(&session, cx);
                self.answer_stopped(caller.clone(), active, reply, cx);
            }
            Request::SessionArchive { session } => {
                let Some(found) = sessions.find(&session) else {
                    return fail(reply, "Unknown outside session");
                };
                if self.user_went_on(found) {
                    return fail(reply, "The user went on with this thread, so it stays open");
                }
                self.archive_thread(&session, cx);
                if let Some(sessions) = self.outside_agents.callers.sessions_mut(caller) {
                    sessions.forget(&session);
                }
                let _ = reply.try_send(Reply::Ok {
                    value: json!({"status":"archived"}),
                });
            }
            Request::SessionSteer { session, text } => {
                self.steer_outside_agent(caller, &session, text, reply, cx);
            }
            Request::SessionQueue { session, text } => {
                if !valid(&text) {
                    return fail(reply, "Provide a message of up to 64 KB");
                }
                let Some(sessions) = self.outside_agents.callers.sessions_mut(caller) else {
                    return;
                };
                match sessions.queue(&session, text) {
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
                let waiter = Some((reply, arrived + wait.min(EXEC_WAIT)));
                self.start_outside_task(caller, session, task, waiter, cx);
            }
            _ => fail(reply, "Unknown outside request"),
        }
    }

    /// Answers a stop once jaal-ai has ended the run, because it refuses a
    /// new message in the thread until then.
    fn answer_stopped(
        &self,
        caller: Caller,
        session: Session,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        let deadline = Instant::now() + STOP_WAIT;
        cx.spawn(async move |this, cx| {
            loop {
                let ended = this.read_with(cx, |shell, _| shell.run_ended(&caller, &session));
                let ended = ended.unwrap_or(true);
                if ended || Instant::now() >= deadline {
                    let status = if ended { "stopped" } else { "stopping" };
                    let _ = reply.try_send(Reply::Ok {
                        value: json!({"status":status}),
                    });
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
        })
        .detach();
    }

    /// Whether jaal-ai stored the run's end or never took the run.
    fn run_ended(&self, caller: &Caller, session: &Session) -> bool {
        if let Some(result) = self.ai.run_result(&session.thread, &session.run) {
            return result.status != "running";
        }
        let sessions = self.outside_agents.callers.sessions(caller);
        sessions
            .and_then(|sessions| sessions.find(&session.thread))
            .is_none_or(|found| found.error.is_some())
    }

    /// What `exec` and `session inspect` print for one of a session's runs.
    fn outside_result(&self, caller: &Caller, session: &Session, run: &str) -> Value {
        let mut value = json!({
            "session":session.thread, "run":run, "status":"running", "text":"", "error":null,
        });
        if let Some(result) = self.ai.run_result(&session.thread, run) {
            let active = self
                .outside_agents
                .callers
                .sessions(caller)
                .is_some_and(|sessions| sessions.is_active_run(run));
            value["status"] = if result.status == "running" && !active {
                "stopping".into()
            } else {
                result.status.into()
            };
            value["text"] = result.text.into();
            value["error"] = result.error.into();
        } else if let Some(error) = session.error.as_ref().filter(|_| session.run == run) {
            value["status"] = "failed".into();
            value["error"] = error.as_str().into();
        }
        value
    }

    /// Whether the thread's last run isn't the client's, or can't be read.
    /// Such a thread holds the user's own work: a resumed run would carry it
    /// back to the client, and archiving would close it under the user.
    fn user_went_on(&self, session: &Session) -> bool {
        match self.ai.latest_run(&session.thread) {
            Ok(latest) => latest.is_some_and(|run| !session.has_run(&run)),
            Err(_) => true,
        }
    }

    fn steer_outside_agent(
        &self,
        caller: &Caller,
        session: &str,
        text: String,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        let Some(sessions) = self.outside_agents.callers.sessions(caller) else {
            return;
        };
        let Some(active) = sessions.active_on(session) else {
            return fail(reply, not_running(sessions, session));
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
    /// client's earlier `exec` sessions. A queued message has no waiter.
    fn start_outside_task(
        &mut self,
        caller: &Caller,
        resume: Option<String>,
        task: String,
        waiter: Option<Waiter>,
        cx: &mut Context<Self>,
    ) {
        let allowed = self.check_outside_task(caller, resume.as_deref(), &task);
        let reopen = resume.is_some();
        let session = Session::new(resume.unwrap_or_else(ai::id), ai::id(), true);
        let (window, space) = match allowed {
            Ok(place) => place,
            Err(error) => return self.refuse_outside_run(caller, &session, waiter, error),
        };
        if let Some(sessions) = self.outside_agents.callers.sessions_mut(caller) {
            sessions.begin(session.clone());
        }
        let choice = self.outside_choice(&session.thread, space);
        let mut request =
            ai::ask_request(&session.thread, space, &session.run, &task, &choice, None);
        let Some(events) = self.prepare_browser_for_window(&mut request, Some(window), cx) else {
            let error = "A4 browser tools are unavailable in this build";
            return self.refuse_outside_run(caller, &session, waiter, error);
        };
        if reopen {
            drop(self.ai.send(json!({
                "method":"shelve", "threadId":session.thread, "closed":false,
            })));
        }
        let accepted = self.ai.send_with_browser_events(request, events);
        self.start_thread_clock(cx);
        self.follow_outside_task(caller.clone(), session, accepted, waiter, cx);
    }

    fn check_outside_task(
        &self,
        caller: &Caller,
        resume: Option<&str>,
        task: &str,
    ) -> Result<(Window, u64), &'static str> {
        if !valid(task) {
            return Err("Provide a task of up to 64 KB");
        }
        let callers = &self.outside_agents.callers;
        let sessions = callers
            .sessions(caller)
            .ok_or("Pairing is no longer active")?;
        sessions.can_delegate(resume)?;
        callers.has_room(&caller.pairing)?;
        if resume
            .and_then(|thread| sessions.find(thread))
            .is_some_and(|earlier| self.user_went_on(earlier))
        {
            return Err("The user went on with this thread. Start a new session with exec");
        }
        let place = self.outside_agents.window.zip(self.outside_agents.space);
        place.ok_or("The Agent window is closed")
    }

    /// Reports a run that never started: to its waiter, or through
    /// `session inspect` when nobody waits any more.
    fn refuse_outside_run(
        &mut self,
        caller: &Caller,
        session: &Session,
        waiter: Option<Waiter>,
        error: &str,
    ) {
        if let Some(sessions) = self.outside_agents.callers.sessions_mut(caller) {
            let began = sessions
                .find(&session.thread)
                .is_some_and(|found| found.has_run(&session.run));
            if waiter.is_none() || began {
                sessions.lose(&session.thread, &session.run, error);
            }
        }
        if let Some((reply, _)) = waiter {
            fail(reply, error);
        }
    }

    /// Answers the waiter when the run ends, or with `running` once its wait
    /// passes. The run is watched to its end either way, so queued messages
    /// follow it.
    fn follow_outside_task(
        &self,
        caller: Caller,
        session: Session,
        accepted: oneshot::Receiver<Result<Value, String>>,
        mut waiter: Option<Waiter>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            // The pipe's own limit runs from the request's arrival, so a slow
            // start counts against the wait.
            let accepted = match &waiter {
                Some((_, deadline)) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    match select(accepted, cx.background_executor().timer(left)).await {
                        Either::Left((accepted, _)) => accepted,
                        Either::Right(((), accepted)) => {
                            let running = this.read_with(cx, |shell, _| {
                                shell.outside_result(&caller, &session, &session.run)
                            });
                            if let (Some((reply, _)), Ok(value)) = (waiter.take(), running) {
                                let _ = reply.try_send(Reply::Ok { value });
                            }
                            accepted.await
                        }
                    }
                }
                None => accepted.await,
            };
            let accepted = accepted.unwrap_or_else(|_| Err("Browser service stopped".into()));
            if let Err(error) = accepted {
                let _ = this.update(cx, |shell, _| {
                    shell.refuse_outside_run(&caller, &session, waiter, &error);
                });
                return;
            }
            loop {
                let Ok(value) = this.update(cx, |shell, cx| {
                    shell.settle_outside_task(&caller, cx);
                    shell.outside_result(&caller, &session, &session.run)
                }) else {
                    if let Some((reply, _)) = waiter {
                        fail(reply, "Browser session ended");
                    }
                    return;
                };
                let ended = value["status"] != "running";
                if let Some((reply, _)) =
                    waiter.take_if(|(_, deadline)| ended || Instant::now() >= *deadline)
                {
                    let _ = reply.try_send(Reply::Ok { value });
                }
                if ended {
                    return;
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

    /// Ends the client's `exec` session once its run has, and starts the next
    /// queued message. Every request does this first, so a client told that
    /// its task ended can start another at once.
    pub(super) fn settle_outside_task(&mut self, caller: &Caller, cx: &mut Context<Self>) {
        self.refresh_threads(cx);
        let Some(sessions) = self.outside_agents.callers.sessions_mut(caller) else {
            return;
        };
        let Some(active) = sessions
            .active()
            .filter(|session| session.delegated)
            .cloned()
        else {
            return;
        };
        let Some(result) = self
            .ai
            .run_result(&active.thread, &active.run)
            .filter(|result| result.status != "running")
        else {
            return;
        };
        let completed = result.status == "completed";
        let mut queue = sessions.finish(&active.run, completed).into_iter();
        let Some(next) = queue.next() else {
            return;
        };
        self.start_outside_task(caller, Some(active.thread.clone()), next, None, cx);
        if let Some(sessions) = self.outside_agents.callers.sessions_mut(caller) {
            for text in queue {
                let _ = sessions.queue(&active.thread, text);
            }
        }
    }
}
