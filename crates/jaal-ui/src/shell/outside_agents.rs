mod card;
mod fetch;
mod groups;
mod memory;
#[cfg(all(test, feature = "mock-test"))]
mod mock;
mod secrets;
mod sessions;
mod vault;
mod window;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, mpsc::SyncSender},
    time::{Duration, Instant},
};

use futures::{
    StreamExt,
    channel::{mpsc, oneshot},
};
use gpui::Context;
use jaal_cli::{
    DUPLICATE_ID, Reply, Request,
    callers::{Caller, Callers},
    grants::{GrantRecord, GrantStore, timestamp, token_hash},
    pairing::{Access, Authorization, Pairing, agent_name, session_title},
    secrets::{Answer, Secrets},
    sessions::Session,
    windows::{Incoming, PipeListener, fixture_suffix},
};
use jaal_engine::{Event, Window};
use serde_json::json;

use super::Shell;
use crate::ai;

const IDLE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const PAIRING_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(super) struct OutsideAgents {
    pending: Option<Pending>,
    access_generation: u64,
    pending_task: Option<PendingTask>,
    /// Paired clients, by the hash of their credential.
    connected: HashMap<String, Connected>,
    /// Each conversation's sessions. Most clients are the same `jaal`
    /// command, so a pairing can hold several conversations.
    callers: Callers,
    secrets: Secrets,
    store: Option<GrantStore>,
    window: Option<Window>,
    opening: bool,
    space: Option<u64>,
}

struct PendingTask {
    caller: Caller,
    id: String,
    request: Request,
    expires: Instant,
    reply: Answer,
}

struct Pending {
    executable: String,
    expires: Instant,
    reply: SyncSender<Reply>,
}

struct Connected {
    id: String,
    name: String,
    executable: String,
    access: Access,
    grant: Pairing,
}

fn label(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Local agent")
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect()
}

fn fail(reply: SyncSender<Reply>, message: impl Into<String>) {
    let _ = reply.try_send(Reply::Error {
        message: message.into(),
    });
}

impl Shell {
    pub(super) fn load_outside_grants(&mut self, profile: &Path) {
        let store = match GrantStore::open(profile) {
            Ok(store) => store,
            Err(error) => {
                crate::log(&format!("Could not read pairing grants: {error}"));
                return;
            }
        };
        let now = Instant::now();
        let wall = timestamp();
        for (hash, record) in store.records() {
            let remaining = record.remaining(wall, IDLE);
            if remaining.is_zero() {
                continue;
            }
            let mut grant = Pairing::default();
            grant.restore(now, record.access, IDLE, remaining);
            self.outside_agents.connected.insert(
                hash.clone(),
                Connected {
                    id: record.id.clone(),
                    name: record.name.clone(),
                    executable: record.executable.clone(),
                    access: record.access,
                    grant,
                },
            );
        }
        self.outside_agents.store = Some(store);
    }

    pub(super) fn start_outside_listener(&mut self, private: bool, cx: &mut Context<Self>) {
        let Ok(suffix) = fixture_suffix() else { return };
        if private
            || (self.engine.is_mock() && suffix.is_empty())
            || (!self.engine.is_mock() && self.engine.abi_minor() < 25)
        {
            return;
        }
        let profile = if self.engine.is_mock() {
            crate::onboarding::first_run::profile_dir(&std::env::args().collect::<Vec<_>>())
        } else {
            self.engine.profile_dir(self.engine_window).ok()
        };
        let Ok(listener) = PipeListener::bind(&suffix) else {
            return;
        };
        if let Some(profile) = profile {
            self.load_outside_grants(&profile);
        }
        let (send, mut incoming) = mpsc::channel(8);
        let send = Mutex::new(send);
        std::thread::spawn(move || {
            listener.serve(move |frame| {
                send.lock()
                    .is_ok_and(|mut send| send.try_send(frame).is_ok())
            })
        });
        cx.spawn(async move |this, cx| {
            while let Some(frame) = incoming.next().await {
                if this
                    .update(cx, |shell, cx| shell.on_outside_request(frame, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }

    fn on_outside_request(&mut self, frame: Incoming, cx: &mut Context<Self>) {
        let Incoming {
            executable,
            envelope,
            reply,
        } = frame;
        if !self.settings.ai.threads_on() || self.outside_agents.store.is_none() {
            fail(reply, "Pairing storage is unavailable");
            return;
        }
        let now = Instant::now();
        let credential = envelope.credential.as_deref().map(token_hash);
        let connected = credential
            .as_ref()
            .and_then(|key| self.outside_agents.connected.get_mut(key))
            .filter(|client| client.executable == executable);
        if connected.is_some() && !self.settings.ai.other_apps {
            fail(reply, "Other apps is off in jaal");
            return;
        }
        let access = connected.map_or(Authorization::PairingRequired, |client| {
            client.grant.authorize(now, &envelope.request)
        });
        let paired = credential.filter(|_| access != Authorization::PairingRequired);
        let Some(pairing) = paired else {
            // `jaal exec` polls with inspect. Revoked during a task, it must
            // not open a new pairing card.
            if matches!(envelope.request, Request::SessionInspect { .. }) {
                fail(reply, "Pairing is no longer active");
            } else {
                self.ask_to_pair(executable, reply, cx);
            }
            return;
        };
        let secrets = self.outside_agents.secrets.clone();
        let reply = Answer::new(reply, secrets.clone(), &pairing);
        let agent = agent_name(envelope.client.as_deref());
        let caller = Caller::new(&pairing, agent.as_deref(), envelope.conversation.as_deref());
        let mut title = json!(session_title(envelope.session_title.as_deref()));
        secrets.scrub(&pairing, &mut title);
        let title = title.as_str().map(str::to_owned);
        self.outside_agents
            .callers
            .heard(&caller, agent, title, now);
        let mut request = envelope.request;
        secrets::hide_in_request(&secrets, &pairing, &mut request);
        match access {
            Authorization::PairingRequired => {}
            Authorization::TaskApprovalRequired => {
                if self
                    .outside_agents
                    .pending_task
                    .as_ref()
                    .is_some_and(|pending| pending.expires > now)
                {
                    reply.error("A task approval is already open in jaal");
                } else {
                    self.outside_agents.pending_task = Some(PendingTask {
                        caller,
                        id: envelope.id,
                        request,
                        expires: now + PAIRING_TIMEOUT,
                        reply,
                    });
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(PAIRING_TIMEOUT).await;
                        let _ = this.update(cx, |shell, cx| {
                            if shell
                                .outside_agents
                                .pending_task
                                .as_ref()
                                .is_some_and(|pending| pending.expires <= Instant::now())
                            {
                                shell.decide_outside_task(false, cx);
                            }
                        });
                    })
                    .detach();
                    cx.notify();
                }
            }
            Authorization::UnknownTool => reply.error("Unknown browser tool"),
            Authorization::Allowed => {
                self.dispatch_outside_request(&caller, envelope.id, request, reply, cx);
            }
        }
    }

    fn ask_to_pair(
        &mut self,
        executable: String,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        if self
            .outside_agents
            .pending
            .as_ref()
            .is_some_and(|pending| pending.expires > now)
        {
            fail(reply, "A pairing request is already open in jaal");
        } else {
            self.outside_agents.pending = Some(Pending {
                executable,
                expires: now + PAIRING_TIMEOUT,
                reply,
            });
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PAIRING_TIMEOUT).await;
                let _ = this.update(cx, |shell, cx| {
                    if shell
                        .outside_agents
                        .pending
                        .as_ref()
                        .is_some_and(|pending| pending.expires <= Instant::now())
                    {
                        shell.decide_outside_pairing(None, cx);
                    }
                });
            })
            .detach();
            cx.notify();
        }
    }

    fn decide_outside_pairing(&mut self, access: Option<Access>, cx: &mut Context<Self>) {
        let Some(pending) = self.outside_agents.pending.take() else {
            return;
        };
        cx.notify();
        let Some(access) = access.filter(|_| pending.expires > Instant::now()) else {
            fail(pending.reply, "Pairing refused in jaal");
            return;
        };
        let generation = self.outside_agents.access_generation;
        self.ensure_outside_window(pending, cx, move |shell, pending, cx| {
            if shell.outside_agents.access_generation != generation {
                fail(pending.reply, "Pairing cancelled in jaal");
                return;
            }
            shell.finalize_outside_pairing(pending, access, cx);
        });
    }

    fn finalize_outside_pairing(
        &mut self,
        pending: Pending,
        access: Access,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.ai.threads_on() || pending.expires <= Instant::now() {
            fail(pending.reply, "Pairing expired or AI is off");
            return;
        }
        if !self.settings.ai.other_apps {
            let mut settings = self.settings.clone();
            settings.ai.other_apps = true;
            if let Err(error) = self.save_settings(settings) {
                fail(pending.reply, error);
                return;
            }
        }
        let credential = ai::id();
        let hash = token_hash(&credential);
        let name = label(&pending.executable);
        let id = ai::id();
        let now = timestamp();
        let record = GrantRecord {
            id: id.clone(),
            name: name.clone(),
            executable: pending.executable.clone(),
            access,
            paired_at: now,
            last_used: now,
        };
        let Some(store) = &mut self.outside_agents.store else {
            fail(pending.reply, "Pairing storage is unavailable");
            return;
        };
        if let Err(error) = store.put(hash.clone(), record) {
            fail(pending.reply, format!("Could not save pairing: {error}"));
            return;
        }
        if pending
            .reply
            .try_send(Reply::Paired { credential })
            .is_err()
        {
            let _ = store.revoke(&hash);
            return;
        }
        let mut grant = Pairing::default();
        grant.approve(Instant::now(), access, IDLE);
        self.outside_agents.connected.insert(
            hash,
            Connected {
                id,
                name,
                executable: pending.executable,
                access,
                grant,
            },
        );
        self.refresh_settings(cx);
        self.start_thread_clock(cx);
    }

    fn decide_outside_task(&mut self, approve: bool, cx: &mut Context<Self>) {
        let Some(mut task) = self.outside_agents.pending_task.take() else {
            return;
        };
        cx.notify();
        // The card used up part of the time the pipe holds a reply, so the
        // CLI follows the task with `session inspect` instead.
        if let Request::Exec { wait_secs, .. } = &mut task.request {
            *wait_secs = Some(0);
        }
        if approve
            && task.expires > Instant::now()
            && self
                .outside_agents
                .connected
                .get(&task.caller.pairing)
                .is_some_and(|client| client.grant.is_active(Instant::now()))
        {
            self.dispatch_outside_request(&task.caller, task.id, task.request, task.reply, cx);
        } else {
            task.reply.error("Outside task refused in jaal");
        }
    }

    fn dispatch_outside_request(
        &mut self,
        caller: &Caller,
        request_id: String,
        request: Request,
        reply: Answer,
        cx: &mut Context<Self>,
    ) {
        let arrived = Instant::now();
        match request {
            // `jaal exec` polls every two seconds, too often to write the
            // pairing file.
            Request::SessionList {} | Request::SessionInspect { .. } => {
                return self.read_outside_sessions(caller, request, reply, cx);
            }
            Request::SecretSet { .. } | Request::SecretList {} | Request::SecretClear { .. } => {
                return match self.accept_outside_request(&caller.pairing, request_id, &request) {
                    Ok(()) => self.outside_secret_request(caller, request, reply),
                    Err(error) => reply.error(error),
                };
            }
            Request::MemorySearch { .. }
            | Request::MemoryRead { .. }
            | Request::HistorySearch { .. }
            | Request::HistoryRead { .. } => {
                return match self.accept_outside_request(&caller.pairing, request_id, &request) {
                    Ok(()) => match memory::answer(&request) {
                        Ok(value) => reply.ok(value),
                        Err(error) => reply.error(error),
                    },
                    Err(error) => reply.error(error),
                };
            }
            Request::Status {}
            | Request::Tool { .. }
            | Request::Exec { .. }
            | Request::Repl { .. } => {}
            // These start nothing, so they must not reopen an Agent window
            // the user closed.
            _ => {
                return match self.accept_outside_request(&caller.pairing, request_id, &request) {
                    Ok(()) => self.outside_session_request(caller, request, (reply, arrived), cx),
                    Err(error) => reply.error(error),
                };
            }
        }
        let caller = caller.clone();
        let generation = self.outside_agents.access_generation;
        self.ensure_outside_window(reply, cx, move |shell, reply, cx| {
            if shell.outside_agents.access_generation != generation {
                reply.error("Outside request cancelled in jaal");
                return;
            }
            shell.dispatch_in_outside_window(&caller, request_id, request, (reply, arrived), cx);
        });
    }

    /// Checks that the pairing still stands, records its use and takes the
    /// request ID, so a retry can't act twice.
    fn accept_outside_request(
        &mut self,
        key: &str,
        request_id: String,
        request: &Request,
    ) -> Result<(), String> {
        let client = self.outside_agents.connected.get_mut(key);
        let client = client
            .filter(|client| client.grant.is_active(Instant::now()))
            .filter(|_| self.settings.ai.threads_on() && self.settings.ai.other_apps)
            .ok_or("Pairing is no longer active")?;
        let store = self.outside_agents.store.as_mut();
        store
            .ok_or("Pairing storage is unavailable")?
            .touch(key, timestamp())
            .map_err(|error| format!("Could not update pairing: {error}"))?;
        if !client.grant.reserve_request(request_id, request) {
            return Err(DUPLICATE_ID.into());
        }
        Ok(())
    }

    fn dispatch_in_outside_window(
        &mut self,
        caller: &Caller,
        request_id: String,
        request: Request,
        (reply, arrived): (Answer, Instant),
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.accept_outside_request(&caller.pairing, request_id, &request) {
            return reply.error(error);
        }
        let Some(window) = self.outside_agents.window else {
            reply.error("The Agent window is closed");
            return;
        };
        let Some(space) = self.outside_agents.space else {
            reply.error("The Agents space is unavailable");
            return;
        };
        match request {
            Request::Status {} => {
                let value = self.outside_status(caller);
                reply.ok(value);
            }
            Request::Tool { name, arguments } => {
                self.run_outside_tool(caller, (window, space), (name, arguments), reply, cx);
            }
            Request::Repl {
                code,
                title,
                session,
            } => {
                if let Some(session) = session
                    && !self.outside_agents.callers.drives(caller, &session)
                {
                    return reply.error(
                        "This session isn't running, and its bindings ended with it. \
                         Run the script without a session",
                    );
                }
                let title = session_title(title.as_deref());
                let title = title.unwrap_or_else(|| "Running a script".into());
                let title: String = title.chars().take(40).collect();
                let script = (
                    "repl".into(),
                    json!({"title":title.trim_end(), "code":code}),
                );
                self.run_outside_tool(caller, (window, space), script, reply, cx);
            }
            request => self.outside_session_request(caller, request, (reply, arrived), cx),
        }
    }

    fn run_outside_tool(
        &mut self,
        caller: &Caller,
        (window, space): (Window, u64),
        (name, arguments): (String, serde_json::Value),
        reply: Answer,
        cx: &mut Context<Self>,
    ) {
        self.settle_outside_task(caller, cx);
        if !self.settings.ai.browser_use || !self.ai.available() {
            reply.error("A4 browser tools are unavailable in this build");
            return;
        }
        let session = match self.drive_outside_session(caller, (window, space), cx) {
            Ok(session) => session,
            Err(error) => return reply.error(error),
        };
        if name == "repl"
            && let Some(sessions) = self.outside_agents.callers.sessions_mut(caller)
            && let Some(session) = sessions.driven_mut()
        {
            session.scripted = true;
        }
        let picture = name == "screenshot";
        let (send, result) = oneshot::channel();
        self.dispatch_outside_browser(&session.run, name, arguments, send, cx);
        cx.spawn(async move |_, _| match result.await {
            Ok(Ok(value)) if picture && value.is_string() => reply.image(value),
            Ok(Ok(value)) => reply.ok(value),
            Ok(Err(error)) => reply.error(error),
            Err(_) => reply.error("Browser session ended"),
        })
        .detach();
    }

    /// The caller's running session, started if it has none.
    fn drive_outside_session(
        &mut self,
        caller: &Caller,
        (window, space): (Window, u64),
        cx: &mut Context<Self>,
    ) -> Result<Session, &'static str> {
        let callers = &mut self.outside_agents.callers;
        let conversation = callers.get(caller).ok_or("Pairing is no longer active")?;
        match conversation.sessions.active() {
            Some(session) if !session.delegated => return Ok(session.clone()),
            Some(_) => return Err("Stop the delegated session before using fixed browser tools"),
            None => callers.has_room(&caller.pairing)?,
        }
        let session = Session::new(ai::id(), ai::id(), false);
        let title = conversation
            .title
            .clone()
            .unwrap_or_else(|| format!("{} session", groups::agent(conversation)));
        if let Some(sessions) = callers.sessions_mut(caller) {
            sessions.begin(session.clone());
        }
        self.begin_outside_browser(
            super::thread_browser::Outside {
                window,
                pairing: caller.pairing.clone(),
            },
            space,
            session.thread.clone(),
            session.run.clone(),
            title,
            cx,
        );
        Ok(session)
    }

    /// Ends sessions whose client drove tabs and went quiet. One that waits
    /// for the user stays.
    pub(super) fn end_idle_outside_sessions(&mut self, cx: &mut Context<Self>) {
        for caller in self.outside_agents.callers.idle(Instant::now()) {
            let sessions = self.outside_agents.callers.sessions(&caller);
            let Some(session) = sessions.and_then(|sessions| sessions.active()) else {
                continue;
            };
            let thread = session.thread.clone();
            let waits = |tab: &crate::thread_browser_view::TabWork| {
                tab.paused || !tab.approvals.is_empty() || tab.sign_in.is_some()
            };
            if !self.browser_thread_tabs(&thread).iter().any(waits) {
                self.stop_outside_thread(&thread, cx);
            }
        }
    }

    pub(super) fn clear_outside_session(&mut self, thread: &str) {
        let callers = &mut self.outside_agents.callers;
        if let Some(sessions) = callers
            .running_on(thread)
            .and_then(|caller| callers.sessions_mut(&caller))
        {
            sessions.end();
        }
    }

    pub(super) fn outside_window_event(&mut self, event: &Event, cx: &mut Context<Self>) {
        if let Event::WindowClosed(window) = event
            && Some(*window) == self.outside_agents.window
        {
            self.outside_agents.window = None;
            self.stop_all_outside_sessions(cx);
        }
    }

    pub(super) fn is_outside_tab_event(&self, event: &Event) -> bool {
        match event {
            Event::TabInserted(tab) | Event::TabState(tab) => {
                self.outside_agents.window.is_some() && tab.window == self.outside_agents.window
            }
            Event::TabRemoved { tab, .. } => self.outside_browser_owns(*tab),
            _ => false,
        }
    }

    pub(super) fn outside_agents_for_settings(
        &self,
    ) -> Vec<crate::settings_view::agents::ConnectedAgent> {
        let mut agents: Vec<_> = self
            .outside_agents
            .connected
            .values()
            .filter(|client| client.grant.is_active(Instant::now()))
            .map(|client| crate::settings_view::agents::ConnectedAgent {
                id: client.id.clone(),
                name: client.name.clone(),
                access: match client.access {
                    Access::Read => "Read only",
                    Access::ReadAndAct => "Read and act",
                },
            })
            .collect();
        agents.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        agents
    }

    pub(super) fn expire_outside_grants(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.outside_agents.secrets.expire(now);
        let expired: Vec<_> = self
            .outside_agents
            .connected
            .values()
            .filter(|client| !client.grant.is_active(now))
            .map(|client| client.id.clone())
            .collect();
        for id in expired {
            self.revoke_outside_agent(&id, cx);
        }
    }

    pub(crate) fn revoke_outside_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        let key = self
            .outside_agents
            .connected
            .iter()
            .find(|(_, client)| client.id == id)
            .map(|(key, _)| key.clone());
        if let Some(key) = key {
            if let Some(store) = &mut self.outside_agents.store
                && let Err(error) = store.revoke(&key)
            {
                self.settings_status = Some(format!("Could not revoke pairing: {error}"));
                self.refresh_settings(cx);
                return;
            }
            let Some(mut client) = self.outside_agents.connected.remove(&key) else {
                return;
            };
            client.grant.revoke();
            self.end_outside_grants(id);
            self.refuse_outside_task_for(|caller| caller.pairing == key, cx);
            for session in self.outside_agents.callers.forget_pairing(&key) {
                self.stop_outside_browser(&session.run, session.delegated, cx);
            }
            self.outside_agents.secrets.forget(&key);
            self.refresh_settings(cx);
        }
    }

    pub(super) fn stop_all_outside_sessions(&mut self, cx: &mut Context<Self>) {
        self.outside_agents.access_generation =
            self.outside_agents.access_generation.wrapping_add(1);
        self.decide_outside_pairing(None, cx);
        self.decide_outside_task(false, cx);
        for session in self.outside_agents.callers.end_all() {
            self.stop_outside_browser(&session.run, session.delegated, cx);
        }
        self.outside_agents.secrets.forget_all();
    }

    fn refuse_outside_task_for(
        &mut self,
        matches: impl Fn(&Caller) -> bool,
        cx: &mut Context<Self>,
    ) {
        if self
            .outside_agents
            .pending_task
            .as_ref()
            .is_some_and(|task| matches(&task.caller))
        {
            self.decide_outside_task(false, cx);
        }
    }

    pub(super) fn stop_outside_thread(&mut self, thread: &str, cx: &mut Context<Self>) -> bool {
        let callers = &mut self.outside_agents.callers;
        let Some(caller) = callers.running_on(thread) else {
            return false;
        };
        let Some(active) = callers
            .sessions_mut(&caller)
            .and_then(|sessions| sessions.end())
        else {
            return false;
        };
        self.refuse_outside_task_for(|asked| *asked == caller, cx);
        self.stop_outside_browser(&active.run, active.delegated, cx);
        true
    }
}
