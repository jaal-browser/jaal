mod card;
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
    Reply, Request,
    grants::{GrantRecord, GrantStore, timestamp, token_hash},
    pairing::{Access, Authorization, Pairing, agent_name},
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
    connected: HashMap<String, Connected>,
    store: Option<GrantStore>,
    window: Option<Window>,
    opening: bool,
    space: Option<u64>,
}

struct PendingTask {
    credential: String,
    id: String,
    request: Request,
    expires: Instant,
    reply: SyncSender<Reply>,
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
    session: Option<Session>,
    /// The name the agent gave on its last request, if any.
    agent: Option<String>,
}

#[derive(Clone)]
struct Session {
    thread: String,
    run: String,
    delegated: bool,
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
                    session: None,
                    agent: None,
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
        match access {
            Authorization::PairingRequired => {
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
            Authorization::TaskApprovalRequired => {
                if self
                    .outside_agents
                    .pending_task
                    .as_ref()
                    .is_some_and(|pending| pending.expires > now)
                {
                    fail(reply, "A task approval is already open in jaal");
                } else if let Some(credential) = credential {
                    self.outside_agents.pending_task = Some(PendingTask {
                        credential,
                        id: envelope.id,
                        request: envelope.request,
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
            Authorization::UnknownTool => fail(reply, "Unknown browser tool"),
            Authorization::Allowed => {
                if let Some(key) = credential {
                    if let Some(client) = self.outside_agents.connected.get_mut(&key) {
                        client.agent = agent_name(envelope.client.as_deref());
                    }
                    self.dispatch_outside_request(&key, envelope.id, envelope.request, reply, cx);
                }
            }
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
                session: None,
                agent: None,
            },
        );
        self.refresh_settings(cx);
        self.start_thread_clock(cx);
    }

    fn decide_outside_task(&mut self, approve: bool, cx: &mut Context<Self>) {
        let Some(task) = self.outside_agents.pending_task.take() else {
            return;
        };
        cx.notify();
        if approve
            && task.expires > Instant::now()
            && self
                .outside_agents
                .connected
                .get(&task.credential)
                .is_some_and(|client| client.grant.is_active(Instant::now()))
        {
            self.dispatch_outside_request(&task.credential, task.id, task.request, task.reply, cx);
        } else {
            fail(task.reply, "Outside task refused in jaal");
        }
    }

    fn dispatch_outside_request(
        &mut self,
        key: &str,
        request_id: String,
        request: Request,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        let key = key.to_owned();
        let generation = self.outside_agents.access_generation;
        self.ensure_outside_window(reply, cx, move |shell, reply, cx| {
            if shell.outside_agents.access_generation != generation {
                fail(reply, "Outside request cancelled in jaal");
                return;
            }
            shell.dispatch_in_outside_window(&key, request_id, request, reply, cx);
        });
    }

    fn dispatch_in_outside_window(
        &mut self,
        key: &str,
        request_id: String,
        request: Request,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.ai.threads_on()
            || !self.settings.ai.other_apps
            || !self
                .outside_agents
                .connected
                .get(key)
                .is_some_and(|client| client.grant.is_active(Instant::now()))
        {
            fail(reply, "Pairing is no longer active");
            return;
        }
        let Some(store) = &mut self.outside_agents.store else {
            fail(reply, "Pairing storage is unavailable");
            return;
        };
        if let Err(error) = store.touch(key, timestamp()) {
            fail(reply, format!("Could not update pairing: {error}"));
            return;
        }
        let Some(client) = self.outside_agents.connected.get_mut(key) else {
            return;
        };
        if !client.grant.reserve_request(request_id, &request) {
            fail(reply, "jaal already received this request ID");
            return;
        }
        let Some(window) = self.outside_agents.window else {
            fail(reply, "The Agent window is closed");
            return;
        };
        let Some(space) = self.outside_agents.space else {
            fail(reply, "The Agents space is unavailable");
            return;
        };
        match request {
            Request::Status {} | Request::SessionList {} => {
                let session = client.session.as_ref().map(|session| {
                    let transcript = self.ai.transcript(&session.thread);
                    json!({"id":session.thread, "status":transcript.status})
                });
                let value = if matches!(request, Request::Status {}) {
                    json!({"profile":"Agent", "space":"Agents", "session":session})
                } else {
                    json!(session.into_iter().collect::<Vec<_>>())
                };
                let _ = reply.try_send(Reply::Ok { value });
            }
            Request::Tool { name, arguments } => {
                self.run_outside_tool(key, (window, space), (name, arguments), reply, cx);
            }
            Request::SessionStop { session } => {
                if client
                    .session
                    .as_ref()
                    .is_some_and(|active| active.thread == session)
                    && let Some(active) = client.session.take()
                {
                    self.refuse_outside_task_for(key, cx);
                    self.stop_outside_browser(&active.run, active.delegated, cx);
                    let _ = reply.try_send(Reply::Ok {
                        value: json!({"status":"stopped"}),
                    });
                } else {
                    fail(reply, "Unknown outside session");
                }
            }
            Request::SessionSteer { session, text } => {
                self.steer_outside_agent(key, &session, text, reply, cx);
            }
            Request::Exec { task } => {
                if client.session.is_some() {
                    fail(reply, "Stop the current session before delegating a task");
                    return;
                }
                if task.trim().is_empty() || task.len() > 64_000 {
                    fail(reply, "Provide a task of up to 64 KB");
                    return;
                }
                let session = Session {
                    thread: ai::id(),
                    run: ai::id(),
                    delegated: true,
                };
                client.session = Some(session.clone());
                self.run_outside_task(window, space, session, task, reply, cx);
            }
        }
    }

    fn run_outside_tool(
        &mut self,
        key: &str,
        (window, space): (Window, u64),
        (name, arguments): (String, serde_json::Value),
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.outside_agents.connected.get_mut(key) else {
            return;
        };
        if !self.settings.ai.browser_use || !self.ai.available() {
            fail(reply, "A4 browser tools are unavailable in this build");
            return;
        }
        let session = match &client.session {
            Some(session) if !session.delegated => session.clone(),
            Some(_) => {
                fail(
                    reply,
                    "Stop the delegated session before using fixed browser tools",
                );
                return;
            }
            None => {
                let session = Session {
                    thread: ai::id(),
                    run: ai::id(),
                    delegated: false,
                };
                // Every client reaches jaal through the jaal command, so its
                // executable never names the agent.
                let title = format!("{} session", client.agent.as_deref().unwrap_or("jaal CLI"));
                client.session = Some(session.clone());
                self.begin_outside_browser(
                    window,
                    space,
                    session.thread.clone(),
                    session.run.clone(),
                    title,
                    cx,
                );
                session
            }
        };
        let (send, result) = oneshot::channel();
        self.dispatch_outside_browser(&session.run, name, arguments, send, cx);
        cx.spawn(async move |_, _| match result.await {
            Ok(Ok(value)) => {
                let _ = reply.try_send(Reply::Ok { value });
            }
            Ok(Err(error)) => fail(reply, error),
            Err(_) => fail(reply, "Browser session ended"),
        })
        .detach();
    }

    fn steer_outside_agent(
        &self,
        key: &str,
        session: &str,
        text: String,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        if let Some(active) = self
            .outside_agents
            .connected
            .get(key)
            .and_then(|client| client.session.as_ref())
            .filter(|active| active.thread == session)
        {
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
        } else {
            fail(reply, "Unknown outside session");
        }
    }

    fn run_outside_task(
        &mut self,
        window: Window,
        space: u64,
        session: Session,
        task: String,
        reply: SyncSender<Reply>,
        cx: &mut Context<Self>,
    ) {
        let mut request = json!({
            "method":"ask", "threadId":session.thread, "runId":session.run, "space":space, "text":task,
        });
        let Some(events) = self.prepare_browser_for_window(&mut request, Some(window), cx) else {
            self.clear_outside_session(&session.thread);
            fail(reply, "A4 browser tools are unavailable in this build");
            return;
        };
        let accepted = self.ai.send_with_browser_events(request, events);
        self.start_thread_clock(cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = accepted.await.unwrap_or_else(|_| Err("Browser service stopped".into())) {
                let _ = this.update(cx, |shell, _| shell.clear_outside_session(&session.thread));
                fail(reply, error);
                return;
            }
            let deadline = Instant::now() + Duration::from_secs(110);
            loop {
                let result = this.update(cx, |shell, cx| {
                    shell.refresh_threads(cx);
                    let transcript = shell.ai.transcript(&session.thread);
                    if transcript.status.is_empty() || transcript.status == "running" {
                        return None;
                    }
                    shell.clear_outside_session(&session.thread);
                    let text = transcript.messages.into_iter().filter(|(role, _)| role == "assistant")
                        .map(|(_, text)| text).collect::<Vec<_>>().join("\n");
                    Some(json!({"session":session.thread, "status":transcript.status, "text":text, "error":transcript.error}))
                });
                match result {
                    Ok(Some(value)) => {
                        let _ = reply.try_send(Reply::Ok { value });
                        return;
                    }
                    Err(_) => {
                        fail(reply, "Browser session ended");
                        return;
                    }
                    Ok(None) if Instant::now() >= deadline => {
                        let _ = reply.try_send(Reply::Ok { value: json!({"session":session.thread, "status":"running"}) });
                        return;
                    }
                    Ok(None) => cx.background_executor().timer(Duration::from_millis(350)).await,
                }
            }
        }).detach();
    }

    pub(super) fn clear_outside_session(&mut self, thread: &str) {
        for client in self.outside_agents.connected.values_mut() {
            if client
                .session
                .as_ref()
                .is_some_and(|session| session.thread == thread)
            {
                client.session = None;
            }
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
            self.refuse_outside_task_for(&key, cx);
            if let Some(session) = client.session.take() {
                self.stop_outside_browser(&session.run, session.delegated, cx);
            }
            self.refresh_settings(cx);
        }
    }

    pub(super) fn stop_all_outside_sessions(&mut self, cx: &mut Context<Self>) {
        self.outside_agents.access_generation =
            self.outside_agents.access_generation.wrapping_add(1);
        self.decide_outside_pairing(None, cx);
        self.decide_outside_task(false, cx);
        let sessions: Vec<_> = self
            .outside_agents
            .connected
            .values_mut()
            .filter_map(|client| client.session.take())
            .collect();
        for session in sessions {
            self.stop_outside_browser(&session.run, session.delegated, cx);
        }
    }

    fn refuse_outside_task_for(&mut self, key: &str, cx: &mut Context<Self>) {
        if self
            .outside_agents
            .pending_task
            .as_ref()
            .is_some_and(|task| task.credential == key)
        {
            self.decide_outside_task(false, cx);
        }
    }

    pub(super) fn stop_outside_thread(&mut self, thread: &str, cx: &mut Context<Self>) -> bool {
        let Some((key, active)) =
            self.outside_agents
                .connected
                .iter_mut()
                .find_map(|(key, client)| {
                    if client
                        .session
                        .as_ref()
                        .is_some_and(|session| session.thread == thread)
                    {
                        client.session.take().map(|session| (key.clone(), session))
                    } else {
                        None
                    }
                })
        else {
            return false;
        };
        self.refuse_outside_task_for(&key, cx);
        self.stop_outside_browser(&active.run, active.delegated, cx);
        true
    }
}
