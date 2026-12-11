//! Who may sign in where without asking again.
//!
//! The profile's switch comes first, then the login's policy: Never refuses,
//! Always allow fills, Ask every time asks, and Use default follows the
//! profile's rule for logins. Where that rule is Ask first, a grant answers
//! instead of the user. A grant names the agent, the profile, the site, the
//! frame's site, the login and, for the shorter scopes, the thread and tab it
//! was given in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jaal_engine::{VaultAccount, VaultLogin};
use serde::{Deserialize, Serialize};

/// A "Once" grant lapses this long after the approval.
pub(crate) const ONCE_SECS: i64 = 5 * 60;
/// A "This thread" grant lapses after this long without a sign-in.
pub(crate) const THREAD_IDLE_SECS: i64 = 30 * 60;
/// A "This thread" grant lapses this long after the approval, used or not.
pub(crate) const THREAD_SECS: i64 = 2 * 60 * 60;
/// An "Always for this site" grant lapses after this long unused.
pub(crate) const SITE_UNUSED_SECS: i64 = 30 * 24 * 60 * 60;

/// One profile's rules for agents, as the user set them.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Access {
    /// Off refuses every agent fill with `denied`.
    pub enabled: bool,
    pub logins: LoginRule,
}

impl Access {
    /// The user's own profiles.
    pub const OWN: Self = Self {
        enabled: true,
        logins: LoginRule::AskFirst,
    };
    /// The Agent profile, where every login is one the user saved for agents.
    pub const AGENT: Self = Self {
        enabled: true,
        logins: LoginRule::Allow,
    };
}

impl Default for Access {
    fn default() -> Self {
        Self::OWN
    }
}

/// What a login set to Use default does.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LoginRule {
    /// Fills on the sites the login is saved for, without a prompt.
    Allow,
    /// Asks once per site, and the answer can be a grant.
    AskFirst,
}

/// What the user set for one saved login.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Policy {
    /// The profile's [`LoginRule`].
    #[default]
    Default,
    /// Asks every time, and an approval covers that one sign-in.
    Ask,
    AlwaysAllow,
    Never,
}

impl Policy {
    pub const ALL: [Self; 3] = [Self::Ask, Self::AlwaysAllow, Self::Never];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Use default",
            Self::Ask => "Ask",
            Self::AlwaysAllow => "Always allow",
            Self::Never => "Never",
        }
    }
}

/// How far an approval reaches.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Scope {
    /// This sign-in in this tab: until it signs in, 5 minutes pass, the tab
    /// leaves the site, the tab closes, the thread ends or the vault locks.
    Once,
    /// Until the thread ends, the vault locks, 30 minutes pass without a
    /// sign-in, or 2 hours pass.
    Thread,
    /// This agent, site and login, until 30 days pass unused or the user
    /// revokes it. A lock pauses it without ending it.
    Site,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Once, Self::Thread, Self::Site];

    pub fn label(self) -> &'static str {
        match self {
            Self::Once => "Once",
            Self::Thread => "This thread",
            Self::Site => "Always for this site",
        }
    }
}

/// One sign-in an agent asked for.
#[derive(Clone, Debug)]
pub(crate) struct Request<'a> {
    pub agent: &'a str,
    pub profile: &'a str,
    /// The tab's top-level origin.
    pub origin: &'a str,
    /// The origin of the frame holding the sign-in form.
    pub frame: &'a str,
    pub account: &'a str,
    pub thread: &'a str,
    pub tab: u64,
    pub private: bool,
    /// A payment form: always asks, whatever the policy or grants say.
    pub payment: bool,
    pub now: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Grant {
    pub agent: String,
    pub profile: String,
    pub origin: String,
    pub frame: String,
    pub account: String,
    pub scope: Scope,
    /// The thread and tab a Once or Thread grant was given in. Empty for a
    /// site grant.
    #[serde(default)]
    pub thread: String,
    #[serde(default)]
    pub tab: u64,
    pub created: i64,
    pub last_used: i64,
}

impl Grant {
    fn covers(&self, request: &Request) -> bool {
        self.agent == request.agent
            && self.profile == request.profile
            && self.origin == request.origin
            && self.frame == request.frame
            && self.account == request.account
            && match self.scope {
                Scope::Once => self.thread == request.thread && self.tab == request.tab,
                Scope::Thread => self.thread == request.thread,
                Scope::Site => true,
            }
    }

    pub fn lapsed(&self, now: i64) -> bool {
        match self.scope {
            Scope::Once => now - self.created > ONCE_SECS,
            Scope::Thread => {
                now - self.last_used > THREAD_IDLE_SECS || now - self.created > THREAD_SECS
            }
            Scope::Site => now - self.last_used > SITE_UNUSED_SECS,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Decision {
    /// Fill without asking: a policy or a grant allows it.
    Allow,
    /// Show the picker and the thread's card.
    Ask,
    Deny,
}

/// The saved part: the profile's rules, per-login policies and site grants.
/// Once and Thread grants live only in memory.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct File {
    /// Absent until the user changes a rule, so a later default reaches them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    access: Option<Access>,
    #[serde(default)]
    policies: BTreeMap<String, Policy>,
    #[serde(default)]
    grants: Vec<Grant>,
}

#[derive(Debug)]
pub(crate) struct Grants {
    default: Access,
    access: Option<Access>,
    policies: BTreeMap<String, Policy>,
    grants: Vec<Grant>,
    path: Option<PathBuf>,
}

impl Default for Grants {
    fn default() -> Self {
        Self::empty(Access::OWN, None)
    }
}

impl Grants {
    pub(super) fn empty(default: Access, path: Option<PathBuf>) -> Self {
        Self {
            default,
            access: None,
            policies: BTreeMap::new(),
            grants: Vec::new(),
            path,
        }
    }

    pub fn path(profile: &Path) -> PathBuf {
        profile.join("jaal-vault.json")
    }

    /// Reads the user's own profile's rules. A missing or unreadable file
    /// starts empty, which means every login asks.
    pub fn load(path: PathBuf) -> Self {
        Self::load_with(path, Access::OWN)
    }

    /// Reads a profile's rules, with `default` until the user changes them.
    /// A file jaal can't read may have held a Never, so its logins ask.
    pub fn load_with(path: PathBuf, default: Access) -> Self {
        let file: File = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or(File {
                access: Some(Access::OWN),
                ..File::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => File::default(),
            Err(_) => File {
                access: Some(Access::OWN),
                ..File::default()
            },
        };
        Self {
            default,
            access: file.access,
            policies: file.policies,
            grants: file
                .grants
                .into_iter()
                .filter(|grant| grant.scope == Scope::Site)
                .collect(),
            path: Some(path),
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let file = File {
            access: self.access,
            policies: self.policies.clone(),
            grants: self
                .grants
                .iter()
                .filter(|grant| grant.scope == Scope::Site)
                .cloned()
                .collect(),
        };
        if let Some(folder) = path.parent() {
            // The Agent profile's folder doesn't exist before the first pairing.
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&file) {
            let temporary = path.with_extension("json.tmp");
            if std::fs::write(&temporary, bytes).is_ok() {
                let _ = std::fs::rename(&temporary, path);
            }
        }
    }

    pub fn access(&self) -> Access {
        self.access.unwrap_or(self.default)
    }

    pub fn set_access(&mut self, access: Access) {
        self.access = Some(access);
        self.save();
    }

    /// What the user set for `account`.
    pub fn policy(&self, account: &str) -> Policy {
        self.policies.get(account).copied().unwrap_or_default()
    }

    /// What `account`'s policy comes to, with Use default worked out.
    pub fn rule(&self, account: &str) -> Policy {
        match (self.policy(account), self.access().logins) {
            (Policy::Default, LoginRule::Allow) => Policy::AlwaysAllow,
            (Policy::Default, LoginRule::AskFirst) => Policy::Ask,
            (policy, _) => policy,
        }
    }

    /// Sets one login's policy. Never ends its grants, and Ask every time
    /// ends those that would answer for the user.
    pub fn set_policy(&mut self, account: &str, policy: Policy) -> Vec<Grant> {
        if policy == Policy::Default {
            self.policies.remove(account);
        } else {
            self.policies.insert(account.to_owned(), policy);
        }
        let ended = self.end(|grant| {
            grant.account == account
                && (policy == Policy::Never || policy == Policy::Ask && grant.scope != Scope::Once)
        });
        self.save();
        ended
    }

    /// The scopes an approval for `account` may have.
    pub fn scopes(&self, account: &str, payment: bool) -> &'static [Scope] {
        if self.policy(account) == Policy::Ask {
            &[Scope::Once]
        } else if payment {
            &[Scope::Once, Scope::Thread]
        } else {
            &Scope::ALL
        }
    }

    pub fn list(&self) -> &[Grant] {
        &self.grants
    }

    /// Decides one request. An allowing grant counts as used now.
    pub fn decide(&mut self, request: &Request) -> Decision {
        self.lapse(request.now);
        if request.private
            || !self.access().enabled
            || self.policy(request.account) == Policy::Never
        {
            return Decision::Deny;
        }
        if request.payment {
            return Decision::Ask;
        }
        if self.rule(request.account) == Policy::AlwaysAllow {
            return Decision::Allow;
        }
        let Some(grant) = self.grants.iter_mut().find(|grant| grant.covers(request)) else {
            return Decision::Ask;
        };
        grant.last_used = request.now;
        if grant.scope == Scope::Site {
            self.save();
        }
        Decision::Allow
    }

    /// Records the user's approval. A scope the login doesn't offer becomes
    /// Once.
    pub fn grant(&mut self, request: &Request, scope: Scope) {
        let offered = self.scopes(request.account, request.payment);
        let scope = if offered.contains(&scope) {
            scope
        } else {
            Scope::Once
        };
        let shared = scope == Scope::Site;
        self.grants
            .retain(|grant| !(grant.covers(request) && grant.scope == scope));
        self.grants.push(Grant {
            agent: request.agent.to_owned(),
            profile: request.profile.to_owned(),
            origin: request.origin.to_owned(),
            frame: request.frame.to_owned(),
            account: request.account.to_owned(),
            scope,
            thread: if shared {
                String::new()
            } else {
                request.thread.to_owned()
            },
            tab: if scope == Scope::Once { request.tab } else { 0 },
            created: request.now,
            last_used: request.now,
        });
        if shared {
            self.save();
        }
    }

    /// The fill under a Once grant signed in, so the grant is spent.
    pub fn used(&mut self, tab: u64, account: &str) -> Vec<Grant> {
        self.end(|grant| grant.scope == Scope::Once && grant.tab == tab && grant.account == account)
    }

    /// The tab's top-level site changed: its Once grants end.
    pub fn navigated(&mut self, tab: u64, origin: Option<&str>) -> Vec<Grant> {
        self.end(|grant| {
            grant.scope == Scope::Once && grant.tab == tab && Some(grant.origin.as_str()) != origin
        })
    }

    pub fn tab_closed(&mut self, tab: u64) -> Vec<Grant> {
        self.end(|grant| grant.scope == Scope::Once && grant.tab == tab)
    }

    pub fn thread_ended(&mut self, thread: &str) -> Vec<Grant> {
        self.end(|grant| grant.scope != Scope::Site && grant.thread == thread)
    }

    /// The vault locked: Once and Thread grants end. Site grants stay, and
    /// nothing fills until the user unlocks.
    pub fn locked(&mut self) -> Vec<Grant> {
        self.end(|grant| grant.scope != Scope::Site)
    }

    pub fn revoke(&mut self, index: usize) -> Option<Grant> {
        (index < self.grants.len()).then(|| {
            let grant = self.grants.remove(index);
            self.save();
            grant
        })
    }

    /// Ends the grants of logins that changed since the approval. `accounts`
    /// are the tab's, with the time each password last changed where the
    /// engine reports it. A login whose site or username changed has a new
    /// ID, so the old one is missing from `logins`.
    pub fn recheck(
        &mut self,
        accounts: &[VaultAccount],
        logins: Option<&[VaultLogin]>,
    ) -> Vec<Grant> {
        self.end(|grant| {
            let gone =
                logins.is_some_and(|logins| !logins.iter().any(|login| login.id == grant.account));
            gone || accounts.iter().any(|account| {
                account.id == grant.account
                    && account
                        .password_changed
                        .is_some_and(|changed| changed >= grant.created)
            })
        })
    }

    /// Ends the grants of a pairing the user revoked.
    #[cfg_attr(
        not(any(windows, test)),
        expect(dead_code, reason = "a Windows-only pipe")
    )]
    pub fn profile_ended(&mut self, profile: &str) -> Vec<Grant> {
        self.end(|grant| grant.profile == profile)
    }

    /// Drops lapsed grants and returns them, for the log.
    pub fn lapse(&mut self, now: i64) -> Vec<Grant> {
        self.end(|grant| grant.lapsed(now))
    }

    fn end(&mut self, ends: impl Fn(&Grant) -> bool) -> Vec<Grant> {
        let mut ended = Vec::new();
        let mut saved = false;
        self.grants.retain(|grant| {
            if ends(grant) {
                saved |= grant.scope == Scope::Site;
                ended.push(grant.clone());
                false
            } else {
                true
            }
        });
        if saved {
            self.save();
        }
        ended
    }
}
