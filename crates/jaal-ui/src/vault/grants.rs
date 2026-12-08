//! Who may sign in where without asking again.
//!
//! A login's policy comes first: Never refuses, Always allow fills, Ask (the
//! default) looks for a grant and otherwise asks the user. A grant names the
//! agent, the profile, the site, the frame's site, the login and, for the
//! shorter scopes, the thread and tab it was given in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A "This thread" grant lapses after this long without a sign-in.
pub(crate) const THREAD_IDLE_SECS: i64 = 30 * 60;
/// An "Always for this site" grant lapses after this long unused.
pub(crate) const SITE_UNUSED_SECS: i64 = 30 * 24 * 60 * 60;

/// What the user set for one saved login in Settings › Passwords › Agent
/// access.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Policy {
    #[default]
    Ask,
    AlwaysAllow,
    Never,
}

impl Policy {
    pub const ALL: [Self; 3] = [Self::Ask, Self::AlwaysAllow, Self::Never];

    pub fn label(self) -> &'static str {
        match self {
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
    /// This sign-in in this tab: until it signs in, the tab leaves the
    /// site, the tab closes, the thread ends or the vault locks.
    Once,
    /// Until the thread ends, the vault locks, or 30 minutes pass without a
    /// sign-in.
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

    fn lapsed(&self, now: i64) -> bool {
        match self.scope {
            Scope::Once => false,
            Scope::Thread => now - self.last_used > THREAD_IDLE_SECS,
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

/// The saved part: per-login policies and site grants. Once and Thread
/// grants live only in memory.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct File {
    #[serde(default)]
    policies: BTreeMap<String, Policy>,
    #[serde(default)]
    grants: Vec<Grant>,
}

#[derive(Debug, Default)]
pub(crate) struct Grants {
    policies: BTreeMap<String, Policy>,
    grants: Vec<Grant>,
    path: Option<PathBuf>,
}

impl Grants {
    pub fn path(profile: &Path) -> PathBuf {
        profile.join("jaal-vault.json")
    }

    /// Reads the saved policies and site grants. A missing or unreadable
    /// file starts empty, which means every login asks.
    pub fn load(path: PathBuf) -> Self {
        let file: File = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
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
            policies: self.policies.clone(),
            grants: self
                .grants
                .iter()
                .filter(|grant| grant.scope == Scope::Site)
                .cloned()
                .collect(),
        };
        if let Ok(bytes) = serde_json::to_vec_pretty(&file) {
            let temporary = path.with_extension("json.tmp");
            if std::fs::write(&temporary, bytes).is_ok() {
                let _ = std::fs::rename(&temporary, path);
            }
        }
    }

    pub fn policy(&self, account: &str) -> Policy {
        self.policies.get(account).copied().unwrap_or_default()
    }

    pub fn set_policy(&mut self, account: &str, policy: Policy) {
        if policy == Policy::Ask {
            self.policies.remove(account);
        } else {
            self.policies.insert(account.to_owned(), policy);
        }
        if policy == Policy::Never {
            self.grants.retain(|grant| grant.account != account);
        }
        self.save();
    }

    pub fn list(&self) -> &[Grant] {
        &self.grants
    }

    /// Decides one request. An allowing grant counts as used now.
    pub fn decide(&mut self, request: &Request) -> Decision {
        self.lapse(request.now);
        if request.private {
            return Decision::Deny;
        }
        if request.payment {
            return Decision::Ask;
        }
        match self.policy(request.account) {
            Policy::Never => return Decision::Deny,
            Policy::AlwaysAllow => return Decision::Allow,
            Policy::Ask => {}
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

    /// Records the user's approval.
    pub fn grant(&mut self, request: &Request, scope: Scope) {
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
