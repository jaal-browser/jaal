//! `sign_in` and `list_accounts` for agent threads (docs/ai.md section 6).
//! The engine fills; this side decides whether it may, asks the user, logs
//! what happened and keeps the tab sealed.

use futures::channel::oneshot;
use gpui::{AppContext, Context};
use jaal_engine::{BrowserLease, Error, Event, FieldBox, Tab, VaultAccount, VaultAccounts};
use serde_json::{Value, json};

#[cfg(feature = "mock")]
mod demo;
mod settings;

use super::{Hosted, Shell};
use crate::log;
use crate::vault::{self, Entry, Kind, OnePassword, Plan, Request, Scope, Status, status};
use crate::vault_view::{self, VaultPicker};

/// A `sign_in` waiting for the user. The picker over the page and the card
/// in the thread both draw it.
#[derive(Clone)]
pub(crate) struct PendingSignIn {
    pub agent: String,
    /// The site's favicon, when the profile has one.
    pub icon: Option<std::sync::Arc<gpui::RenderImage>>,
    pub origin: String,
    /// The logins the user may pick, allowed ones first.
    pub accounts: Vec<VaultAccount>,
    pub field: Option<FieldBox>,
    pub selected: usize,
    pub scope: Scope,
    /// Windows Hello is open.
    pub confirming: bool,
    /// The IDs of logins set to Ask every time, which offer Once only.
    once_only: Vec<String>,
    /// Tells this request from a later one in the same tab.
    asked: std::time::Instant,
}

impl PendingSignIn {
    /// The scopes the user may pick for the selected login.
    pub fn scopes(&self) -> &'static [Scope] {
        let selected = self.accounts.get(self.selected);
        if selected.is_some_and(|account| self.once_only.contains(&account.id)) {
            &[Scope::Once]
        } else {
            &Scope::ALL
        }
    }
}

/// How long an outside agent's call waits for the user, as its other
/// approvals do.
#[cfg(windows)]
const OUTSIDE_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SignInChoice {
    Select(usize),
    Scope(Scope),
    Approve,
    TakeOver,
    Deny,
}

/// How Windows Hello ended.
enum Hello {
    Confirmed,
    /// Cancelled or failed, so the request stays open.
    Failed,
    /// This PC can't check who is there, so nothing may fill.
    Missing,
}

/// A tab as one number, for grants.
pub(crate) fn tab_key(tab: Tab) -> u64 {
    let raw = tab.raw();
    (u64::from(raw.slot) << 32) | u64::from(raw.generation)
}

/// "Codex" for "codex": how the user knows which agent asked.
pub(crate) fn agent_label(provider: &str) -> String {
    match provider {
        "codex" => "Codex".into(),
        "claude" | "claude-code" => "Claude".into(),
        "fake" => "Test agent".into(),
        other => {
            let mut chars = other.chars();
            chars.next().map_or_else(
                || "Agent".into(),
                |first| first.to_uppercase().chain(chars).collect(),
            )
        }
    }
}

/// What `list_accounts` gives the agent: ids and names, nothing else.
pub(super) fn accounts_for_agent(raw: Value) -> Value {
    let found: VaultAccounts = serde_json::from_value(raw).unwrap_or_default();
    json!(
        found
            .accounts
            .iter()
            .map(|account| json!({
                "id": account.id, "username": account.username,
                "label": account.label, "source": account.source,
            }))
            .collect::<Vec<_>>()
    )
}

impl Shell {
    /// A write A4 held on an agent tab, before it shows as a card. The
    /// vault's own sign-in submit goes through (see `vault::submit`).
    pub(super) fn vault_approval(&mut self, lease: BrowserLease, approval: &mut Value) -> bool {
        let now = std::time::Instant::now();
        if !self
            .thread_browser
            .vault
            .held_write(lease.tab, approval, now)
        {
            return false;
        }
        let Some(id) = approval["id"].as_str() else {
            return false;
        };
        let sent = self.engine.browser_approval_resolve(lease, id, true);
        log(&format!(
            "ui: vault: sent the filled sign-in form ({sent:?})"
        ));
        true
    }

    /// The tab's next queued call. Calls its seal refuses are answered here
    /// and never reach the engine.
    pub(super) fn next_browser_call(&mut self, tab: Tab) -> Option<Value> {
        loop {
            let frame = self.thread_browser.tabs.get_mut(&tab)?.next_call()?;
            let call = &frame["call"];
            let method = call["method"].as_str().unwrap_or("");
            match self.thread_browser.vault.gate(tab, method, call) {
                Ok(()) => return Some(frame),
                Err(refused) => self.browser_reply(&frame, Err(refused.into())),
            }
        }
    }

    pub(super) fn agent_for(&self, thread: &str) -> String {
        #[cfg(windows)]
        if let Some(agent) = self.outside_agent_of(thread) {
            return agent;
        }
        let provider = self
            .ai
            .threads
            .iter()
            .find(|item| item.id == thread)
            .map_or("", |item| item.provider.as_str());
        agent_label(provider)
    }

    fn vault_entry(&self, kind: Kind, agent: &str, origin: &str, thread: &str) -> Entry {
        Entry {
            at: vault::now(),
            kind,
            agent: agent.to_owned(),
            site: origin.to_owned(),
            account: None,
            status: None,
            scope: None,
            thread: Some(thread.to_owned()),
        }
    }

    /// The profile a tab's sign-ins belong to, as a [`Request`] names it, and
    /// the window its vault answers for.
    fn vault_home(&self, tab: Tab) -> (String, jaal_engine::Window) {
        #[cfg(windows)]
        if let Some(home) = self.outside_vault_home(tab) {
            return home;
        }
        let _ = tab;
        (
            self.thread_browser.vault_profile.clone(),
            self.engine_window,
        )
    }

    /// The engine listed the tab's logins for a `sign_in`: decide, ask or
    /// fill.
    pub(super) fn begin_sign_in(
        &mut self,
        tab: Tab,
        hint: Option<String>,
        listed: Result<Value, Error>,
        cx: &mut Context<Self>,
    ) {
        let Some(thread) = self
            .thread_browser
            .tabs
            .get(&tab)
            .map(|owned| owned.thread.clone())
        else {
            return;
        };
        let agent = self.agent_for(&thread);
        let found = match listed {
            Ok(raw) => serde_json::from_value::<VaultAccounts>(raw).unwrap_or_default(),
            Err(error) => {
                let status = if error == Error::Denied {
                    Status::Denied
                } else {
                    Status::NeedsUser
                };
                log(&format!("ui: vault: no accounts listed: {error}"));
                return self.end_sign_in(tab, status, None, cx);
            }
        };
        let refuse = |shell: &mut Self, status: Status, cx: &mut Context<Self>| {
            let mut entry = shell.vault_entry(Kind::Refused, &agent, &found.origin, &thread);
            entry.status = Some(status);
            shell.thread_browser.vault.record(entry);
            shell.end_sign_in(tab, status, None, cx);
        };
        if !found.form {
            return refuse(self, Status::NoSigninForm, cx);
        }
        let (profile, window) = self.vault_home(tab);
        let logins = self.engine.vault_list_logins(window).ok();
        self.thread_browser
            .vault
            .recheck(&profile, &found.accounts, logins.as_deref());
        let request = Request {
            agent: &agent,
            profile: &profile,
            origin: &found.origin,
            frame: &found.origin,
            account: "",
            thread: &thread,
            tab: tab_key(tab),
            private: false,
            // The engine reports no payment form until batch-4 detects one.
            payment: false,
            now: vault::now(),
        };
        let plan = self
            .thread_browser
            .vault
            .plan(&request, &found.accounts, hint.as_deref());
        match plan {
            Plan::Refuse(Status::NoAccount) => {
                let other = OnePassword::of(&found);
                log(&format!(
                    "ui: vault: no saved login, 1Password {}",
                    other.as_str()
                ));
                let status = match other {
                    OnePassword::Available => Status::NeedsUser,
                    OnePassword::Unavailable => Status::NoAccount,
                };
                refuse(self, status, cx)
            }
            Plan::Refuse(status) => refuse(self, status, cx),
            Plan::Fill(index) => {
                let account = found.accounts[index].clone();
                self.fill_sign_in(tab, account, found.origin, cx);
            }
            Plan::Ask(order) => self.ask_sign_in(tab, &agent, &profile, found, order, cx),
        }
    }

    /// Shows the accounts in `order` and waits for the user.
    fn ask_sign_in(
        &mut self,
        tab: Tab,
        agent: &str,
        profile: &str,
        found: VaultAccounts,
        order: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some(owned) = self.thread_browser.tabs.get_mut(&tab) else {
            return;
        };
        let thread = owned.thread.clone();
        let accounts: Vec<_> = order
            .into_iter()
            .map(|index| found.accounts[index].clone())
            .collect();
        let rules = self.thread_browser.vault.rules(profile);
        let once_only = accounts
            .iter()
            .map(|account| account.id.clone())
            .filter(|id| rules.scopes(id, false) == [Scope::Once])
            .collect();
        let asked = std::time::Instant::now();
        owned.sign_in = Some(PendingSignIn {
            agent: agent.to_owned(),
            icon: self.favicons.image(&format!("{}/", found.origin)),
            origin: found.origin.clone(),
            accounts,
            field: found.field,
            selected: 0,
            scope: Scope::Once,
            confirming: false,
            once_only,
            asked,
        });
        let entry = self.vault_entry(Kind::Asked, agent, &found.origin, &thread);
        self.thread_browser.vault.record(entry);
        log("ui: vault: asking the user to approve a sign-in");
        #[cfg(windows)]
        if self.outside_browser_owns(tab) {
            self.time_out_sign_in(tab, asked, cx);
        }
        self.sync_vault_picker(cx);
        self.update_thread(cx);
        cx.notify();
    }

    /// Answers an outside agent `needs_user` when nobody has decided in time,
    /// so its call doesn't hang.
    #[cfg(windows)]
    fn time_out_sign_in(&self, tab: Tab, asked: std::time::Instant, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(OUTSIDE_WAIT).await;
            let _ = this.update(cx, |shell, cx| {
                let Some(owned) = shell.thread_browser.tabs.get(&tab) else {
                    return;
                };
                let Some(pending) = owned.sign_in.as_ref().filter(|it| it.asked == asked) else {
                    return;
                };
                let (agent, origin) = (pending.agent.clone(), pending.origin.clone());
                let thread = owned.thread.clone();
                let mut entry = shell.vault_entry(Kind::Refused, &agent, &origin, &thread);
                entry.status = Some(Status::NeedsUser);
                shell.thread_browser.vault.record(entry);
                shell.end_sign_in(tab, Status::NeedsUser, None, cx);
            });
        })
        .detach();
    }

    /// The user acted on the picker or the thread's card.
    pub(crate) fn choose_sign_in(
        &mut self,
        thread: &str,
        tab: Tab,
        choice: SignInChoice,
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
        let Some(pending) = owned.sign_in.as_mut().filter(|pending| !pending.confirming) else {
            return;
        };
        match choice {
            SignInChoice::Select(index) if index < pending.accounts.len() => {
                pending.selected = index;
                if !pending.scopes().contains(&pending.scope) {
                    pending.scope = Scope::Once;
                }
            }
            SignInChoice::Scope(scope) if pending.scopes().contains(&scope) => {
                pending.scope = scope;
            }
            SignInChoice::Select(_) | SignInChoice::Scope(_) => return,
            SignInChoice::Deny => {
                let pending = owned.sign_in.take().expect("pending sign-in");
                let mut entry =
                    self.vault_entry(Kind::Denied, &pending.agent, &pending.origin, thread);
                entry.account = pending
                    .accounts
                    .get(pending.selected)
                    .map(|account| account.username.clone());
                self.thread_browser.vault.record(entry);
                self.end_sign_in(tab, Status::Denied, None, cx);
                return;
            }
            SignInChoice::TakeOver => {
                let Some(lease) = owned.lease else {
                    return;
                };
                if self.engine.browser_lease_pause(lease).is_err() {
                    return;
                }
                owned.paused = true;
                owned.sign_in = None;
                self.end_sign_in(tab, Status::NeedsUser, None, cx);
                #[cfg(windows)]
                if self.outside_browser_owns(tab) {
                    let _ = self.engine.activate_tab(tab);
                    return;
                }
                self.activate_tab(tab, cx);
                return;
            }
            SignInChoice::Approve => {
                pending.confirming = true;
                let request = pending.asked;
                let Some(account) = pending.accounts.get(pending.selected).cloned() else {
                    return;
                };
                let reason = format!(
                    "Let {} sign in to {} as {}",
                    pending.agent,
                    vault::site_label(&pending.origin),
                    account.username
                );
                let (send, receive) = oneshot::channel();
                let started =
                    self.engine
                        .vault_authenticate(self.engine_window, &reason, move |result| {
                            let _ = send.send(result);
                        });
                cx.spawn(async move |this, cx| {
                    let checked = match started {
                        Err(Error::Unsupported) => Hello::Missing,
                        Err(_) => Hello::Failed,
                        Ok(()) => match receive.await {
                            Ok(Ok(true)) => Hello::Confirmed,
                            _ => Hello::Failed,
                        },
                    };
                    let _ = this.update(cx, |shell, cx| {
                        shell.checked_sign_in(tab, request, checked, cx)
                    });
                })
                .detach();
            }
        }
        self.sync_vault_picker(cx);
        self.update_thread(cx);
        cx.notify();
    }

    /// Windows Hello ended for the approval of the request made at `asked`.
    fn checked_sign_in(
        &mut self,
        tab: Tab,
        asked: std::time::Instant,
        checked: Hello,
        cx: &mut Context<Self>,
    ) {
        let Some(owned) = self.thread_browser.tabs.get_mut(&tab) else {
            return;
        };
        let thread = &owned.thread.clone();
        let request = owned.sign_in.take();
        // A request that timed out meanwhile took its approval with it.
        let Some(mut pending) = request.filter(|pending| pending.asked == asked) else {
            return;
        };
        match checked {
            Hello::Confirmed => {}
            Hello::Failed => {
                pending.confirming = false;
                owned.sign_in = Some(pending);
                self.sync_vault_picker(cx);
                self.update_thread(cx);
                cx.notify();
                return;
            }
            Hello::Missing => {
                log("ui: vault: refused a sign-in: this PC has no Windows Hello or PIN");
                let mut entry =
                    self.vault_entry(Kind::Refused, &pending.agent, &pending.origin, thread);
                entry.status = Some(Status::NeedsUser);
                self.thread_browser.vault.record(entry);
                return self.end_sign_in(tab, Status::NeedsUser, None, cx);
            }
        }
        let Some(account) = pending.accounts.get(pending.selected).cloned() else {
            return self.end_sign_in(tab, Status::NeedsUser, None, cx);
        };
        let (profile, _) = self.vault_home(tab);
        self.thread_browser.vault.rules_mut(&profile).grant(
            &Request {
                agent: &pending.agent,
                profile: &profile,
                origin: &pending.origin,
                frame: &pending.origin,
                account: &account.id,
                thread,
                tab: tab_key(tab),
                private: false,
                // The engine reports no payment form until batch-4 detects one.
                payment: false,
                now: vault::now(),
            },
            pending.scope,
        );
        let mut entry = self.vault_entry(Kind::Approved, &pending.agent, &pending.origin, thread);
        entry.account = Some(account.username.clone());
        entry.scope = Some(pending.scope);
        self.thread_browser.vault.record(entry);
        self.sync_vault_picker(cx);
        self.fill_sign_in(tab, account, pending.origin, cx);
    }

    fn fill_sign_in(
        &mut self,
        tab: Tab,
        account: VaultAccount,
        origin: String,
        cx: &mut Context<Self>,
    ) {
        let Some(owned) = self.thread_browser.tabs.get(&tab) else {
            return;
        };
        let Some(lease) = owned.lease else {
            return self.end_sign_in(tab, Status::NeedsUser, None, cx);
        };
        let identity = owned.id.clone();
        self.thread_browser.vault.submit = Some(vault::submit::Submit {
            tab,
            origin: origin.clone(),
            username: account.username.clone(),
            at: std::time::Instant::now(),
        });
        let (send, receive) = oneshot::channel();
        let started = self
            .engine
            .vault_fill(lease, &account.id, true, move |result| {
                let _ = send.send(result);
            });
        if let Err(error) = started {
            log(&format!("ui: vault: fill refused: {error}"));
            return self.end_sign_in(tab, Status::NeedsUser, None, cx);
        }
        cx.spawn(async move |this, cx| {
            let result = receive.await.unwrap_or(Err(Error::Cancelled));
            let _ = this.update(cx, |shell, cx| {
                shell.filled(tab, &identity, account, origin, result, cx)
            });
        })
        .detach();
    }

    fn filled(
        &mut self,
        tab: Tab,
        identity: &str,
        account: VaultAccount,
        origin: String,
        result: Result<String, Error>,
        cx: &mut Context<Self>,
    ) {
        let Some(owned) = self
            .thread_browser
            .tabs
            .get(&tab)
            .filter(|owned| owned.id == identity)
        else {
            return;
        };
        let thread = owned.thread.clone();
        let lease = owned.lease;
        let run = owned.run.clone();
        let status = match result {
            Ok(word) => Status::from_engine(&word),
            Err(Error::Denied) => Status::Denied,
            Err(_) => Status::NeedsUser,
        };
        if status == Status::Locked && !self.thread_browser.vault.locked {
            // The engine keeps a lock per profile and missed telling us.
            self.thread_browser.vault.lock("jaal");
        }
        let filled = matches!(
            status,
            Status::SignedIn | Status::Filled | Status::NeedsCode | Status::NeedsUser
        );
        if filled {
            self.thread_browser.vault.seals.seal(tab);
            if status == Status::NeedsUser
                && let Some(lease) = lease
            {
                // A failed sign-in leaves nothing in the fields for the
                // agent's next read.
                let _ = self.engine.vault_clear(lease);
            }
        }
        if status == Status::SignedIn {
            let (profile, _) = self.vault_home(tab);
            let rules = self.thread_browser.vault.rules_mut(&profile);
            rules.used(tab_key(tab), &account.id);
        }
        let agent = self.agent_for(&thread);
        let mut entry = self.vault_entry(
            if filled { Kind::Filled } else { Kind::Refused },
            &agent,
            &origin,
            &thread,
        );
        entry.account = Some(account.username.clone());
        entry.status = Some(status);
        self.thread_browser.vault.record(entry);
        if let Some(run) = self.thread_browser.runs.get_mut(&run) {
            run.effects.push(format!(
                "sign in {} as {} · {}",
                vault::site_label(&origin),
                account.username,
                status.as_str()
            ));
        }
        let named = Some((account.username.as_str(), account.label.as_str()));
        // jaal reads the filled page once for itself before the agent can,
        // so the seal knows every secret field first.
        if filled && let Some(lease) = lease {
            let (send, receive) = oneshot::channel();
            if self
                .engine
                .browser_snapshot(lease, move |snapshot| {
                    let _ = send.send(snapshot);
                })
                .is_ok()
            {
                let reply = status::result(status, named);
                cx.spawn(async move |this, cx| {
                    let snapshot = receive.await.ok().and_then(Result::ok);
                    let _ = this.update(cx, |shell, cx| {
                        if let Some(snapshot) = snapshot {
                            shell.thread_browser.vault.prime(tab, snapshot);
                        }
                        shell.reply_sign_in(tab, reply, cx);
                    });
                })
                .detach();
                return;
            }
        }
        self.end_sign_in(tab, status, named, cx);
    }

    fn end_sign_in(
        &mut self,
        tab: Tab,
        status: Status,
        account: Option<(&str, &str)>,
        cx: &mut Context<Self>,
    ) {
        self.reply_sign_in(tab, status::result(status, account), cx);
    }

    fn reply_sign_in(&mut self, tab: Tab, result: Value, cx: &mut Context<Self>) {
        let Some(owned) = self.thread_browser.tabs.get_mut(&tab) else {
            return;
        };
        owned.sign_in = None;
        if let Some(frame) = owned.active.take() {
            self.browser_reply(&frame, Ok(result));
        }
        self.sync_vault_picker(cx);
        self.pump_browser_tab(tab, cx);
        self.update_thread(cx);
        cx.notify();
    }

    /// Seal, lock, navigation and tab events for the vault. These matter
    /// even when no agent run is active.
    pub(super) fn on_vault_event(&mut self, event: &Event, cx: &mut Context<Self>) {
        match event {
            Event::VaultSeal { tab, sealed: true } => self.thread_browser.vault.seals.seal(*tab),
            Event::VaultSeal { tab, sealed: false } => self.thread_browser.vault.seals.unseal(*tab),
            Event::VaultLocked(_) => {
                self.thread_browser.vault.lock("jaal");
                self.refresh_settings(cx);
                cx.notify();
            }
            Event::TabRemoved { tab, .. } => {
                self.thread_browser.vault.seals.unseal(*tab);
                let key = tab_key(*tab);
                self.thread_browser
                    .vault
                    .end(None, |grants| grants.tab_closed(key));
            }
            Event::TabInserted(state) | Event::TabState(state) if !state.url.is_empty() => {
                self.thread_browser
                    .vault
                    .seals
                    .page(state.tab, &state.url, state.loading);
                let origin = vault::origin(&state.url);
                let key = tab_key(state.tab);
                self.thread_browser
                    .vault
                    .end(None, |grants| grants.navigated(key, origin.as_deref()));
            }
            _ => {}
        }
        let waiting = self.thread_browser.picker.is_some()
            || self
                .thread_browser
                .tabs
                .values()
                .any(|owned| owned.sign_in.is_some());
        if waiting && matches!(event, Event::TabState(_) | Event::TabRemoved { .. }) {
            // The shell sets the active tab after this runs.
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |shell, cx| shell.sync_vault_picker(cx));
            })
            .detach();
        }
    }

    /// A thread was closed: its grants end with it.
    pub(super) fn end_thread_grants(&mut self, thread: &str) {
        self.thread_browser
            .vault
            .end(None, |grants| grants.thread_ended(thread));
    }

    /// Shows the picker over the active tab while that tab's sign-in waits,
    /// and closes it otherwise.
    pub(super) fn sync_vault_picker(&mut self, cx: &mut Context<Self>) {
        let page_shown = self.selected_thread.is_none() && self.settings_view.is_none();
        let wanted = self.active.filter(|_| page_shown).and_then(|tab| {
            let owned = self.thread_browser.tabs.get(&tab)?;
            Some((tab, owned.thread.clone(), owned.sign_in.clone()?))
        });
        let Some((tab, thread, pending)) = wanted else {
            if let Some((picker, _)) = self.thread_browser.picker.take() {
                picker.close(self.engine, self.engine_window, cx);
                cx.notify();
            }
            return;
        };
        if let Some((picker, shown)) = &self.thread_browser.picker
            && *shown == tab
        {
            let theme = self.theme.clone();
            let same_size = picker.entity.read(cx).pending.accounts.len() == pending.accounts.len();
            if same_size {
                picker
                    .entity
                    .update(cx, |picker, cx| picker.update(pending, theme, cx));
                return;
            }
        }
        if let Some((picker, _)) = self.thread_browser.picker.take() {
            picker.close(self.engine, self.engine_window, cx);
        }
        let shell = cx.entity().downgrade();
        if self.shared_overlay || self.engine.is_mock() {
            let theme = self.theme.clone();
            let picker = cx.new(|_| VaultPicker {
                shell,
                thread,
                tab,
                pending,
                theme,
                shared: true,
            });
            self.thread_browser.picker = Some((Hosted::inline(picker), tab));
        } else {
            let client = self
                .info
                .map_or((1280, 800), |info| (info.client_width, info.client_height));
            let placement = vault_view::placement(
                pending.field,
                pending.accounts.len(),
                self.page_left(),
                client,
            );
            let picker = VaultPicker::open(
                shell,
                self.engine,
                self.engine_window,
                thread,
                tab,
                pending,
                self.theme.clone(),
                placement,
                cx,
            )
            .and_then(|(picker, view)| Hosted::attached(picker, view, cx));
            match picker {
                Some(picker) => self.thread_browser.picker = Some((picker, tab)),
                None => log("ui: could not open the vault picker"),
            }
        }
        cx.notify();
    }
}
