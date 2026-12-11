//! What Settings › Vault reads and changes: one profile's rules, logins and
//! grants, recent activity and the lock.

use futures::channel::oneshot;
use gpui::Context;
use jaal_engine::Window;

use super::super::Shell;
use crate::log;
use crate::settings_vault::{ActivityRow, GrantRow, LoginRow, VaultSettings};
use crate::vault::{self, Access, Policy};

impl Shell {
    /// The user's own profile, as [`Shell::vault_settings`] names it. The
    /// other is [`vault::AGENT_PROFILE`].
    pub(crate) fn own_vault_profile(&self) -> &str {
        &self.thread_browser.vault_profile
    }

    /// Everything the vault pages show for `profile`. The Agent profile's
    /// logins are there only while its window is open.
    pub(in crate::shell) fn vault_settings(&self, profile: &str) -> VaultSettings {
        let vault = &self.thread_browser.vault;
        let rules = vault.rules(profile);
        let now = vault::now();
        let icon = |origin: &str| self.favicons.image(&format!("{origin}/"));
        let logins = self
            .vault_window(profile)
            .and_then(|window| self.engine.vault_list_logins(window).ok())
            .unwrap_or_default();
        let username = |account: &str| {
            logins.iter().find(|login| login.id == account).map_or_else(
                || "A saved login".to_owned(),
                |login| login.username.clone(),
            )
        };
        VaultSettings {
            access: rules.access(),
            grants: rules
                .list()
                .iter()
                .enumerate()
                .filter(|(_, grant)| !grant.lapsed(now))
                .map(|(index, grant)| GrantRow {
                    index,
                    agent: grant.agent.clone(),
                    origin: grant.origin.clone(),
                    username: username(&grant.account),
                    scope: grant.scope,
                    last_used: grant.last_used,
                    icon: icon(&grant.origin),
                })
                .collect(),
            logins: logins
                .iter()
                .map(|login| LoginRow {
                    id: login.id.clone(),
                    origin: login.origin.clone(),
                    username: login.username.clone(),
                    policy: rules.rule(&login.id),
                    icon: icon(&login.origin),
                })
                .collect(),
            activity: vault
                .log
                .recent(now)
                .map(|entry| ActivityRow {
                    icon: (!entry.site.is_empty())
                        .then(|| icon(&entry.site))
                        .flatten(),
                    entry: entry.clone(),
                })
                .collect(),
            locked: vault.locked,
            now,
            offset: crate::library::local_offset(),
        }
    }

    /// The window that answers for `profile`'s vault, while it is open.
    fn vault_window(&self, profile: &str) -> Option<Window> {
        if !profile.starts_with(vault::AGENT_PROFILE) {
            return Some(self.engine_window);
        }
        #[cfg(windows)]
        return self.outside_window();
        #[cfg(not(windows))]
        None
    }

    /// Turns `profile`'s vault on or off for agents, and sets what its
    /// logins do by default.
    pub(crate) fn set_vault_access(
        &mut self,
        profile: &str,
        access: Access,
        cx: &mut Context<Self>,
    ) {
        log(&format!("ui: vault access {access:?}"));
        let rules = self.thread_browser.vault.rules_mut(profile);
        rules.set_access(access);
        self.refresh_settings(cx);
    }

    /// Sets one login's policy in `profile`.
    pub(crate) fn set_vault_policy(
        &mut self,
        profile: &str,
        account: &str,
        policy: Policy,
        cx: &mut Context<Self>,
    ) {
        log(&format!("ui: vault policy {policy:?}"));
        let vault = &mut self.thread_browser.vault;
        let ended = vault.rules_mut(profile).set_policy(account, policy);
        vault.log_ended(None, ended);
        self.refresh_settings(cx);
    }

    /// Ends the grant at `index` of `profile`'s list.
    pub(crate) fn revoke_vault_grant(
        &mut self,
        profile: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let vault = &mut self.thread_browser.vault;
        if let Some(grant) = vault.rules_mut(profile).revoke(index) {
            log("ui: vault grant revoked");
            vault.log_ended(None, vec![grant]);
        }
        self.refresh_settings(cx);
    }

    /// "Lock now", for both profiles. The engine reports the lock back as an
    /// event; an engine without the vault locks only this side, which is what
    /// agents see. While the vault is locked the same button asks Windows
    /// Hello and unlocks it.
    pub(crate) fn lock_vault(&mut self, cx: &mut Context<Self>) {
        if self.thread_browser.vault.locked {
            return self.unlock_vault(cx);
        }
        for window in self.vault_windows() {
            let _ = self.engine.vault_lock(window);
        }
        if !self.thread_browser.vault.locked {
            self.thread_browser.vault.lock("jaal");
        }
        self.refresh_settings(cx);
    }

    fn vault_windows(&self) -> Vec<Window> {
        [
            self.thread_browser.vault_profile.as_str(),
            vault::AGENT_PROFILE,
        ]
        .into_iter()
        .filter_map(|profile| self.vault_window(profile))
        .collect()
    }

    /// Asks Windows Hello once per open profile, because the engine locks
    /// each profile's vault by itself.
    fn unlock_vault(&mut self, cx: &mut Context<Self>) {
        let windows = self.vault_windows();
        cx.spawn(async move |this, cx| {
            for window in windows {
                let (send, receive) = oneshot::channel();
                let started = this.update(cx, |shell, _| {
                    let reason = "Let agents use your saved logins again";
                    shell
                        .engine
                        .vault_authenticate(window, reason, move |result| {
                            let _ = send.send(result);
                        })
                });
                if !matches!(started, Ok(Ok(()))) || !matches!(receive.await, Ok(Ok(true))) {
                    return;
                }
            }
            let _ = this.update(cx, |shell, cx| {
                log("ui: vault unlocked");
                shell.thread_browser.vault.locked = false;
                shell.refresh_settings(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
