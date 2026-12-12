//! The vault's rules on the app side (docs/ai.md section 6): who may sign
//! in where, the seal on a filled tab, the statuses agents get back and the
//! activity log. The engine holds the secrets and fills them; nothing in
//! this module ever sees a password, a one-time code, a passkey or a cookie.

pub(crate) mod grants;
pub(crate) mod log;
pub(crate) mod onepassword;
pub(crate) mod seal;
pub(crate) mod status;
pub(crate) mod submit;

use std::path::Path;

use jaal_engine::{Tab, VaultAccount, VaultLogin};
use serde_json::Value;

pub(crate) use grants::{Access, Decision, Grant, Grants, Policy, Request, Scope};
pub(crate) use log::{Entry, Kind, Log};
pub(crate) use onepassword::OnePassword;
pub(crate) use seal::Seals;
pub(crate) use status::Status;

/// What [`Vault::plan`] decided for a `sign_in`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Plan {
    /// A grant or policy covers this account: fill it without asking.
    Fill(usize),
    /// Show the picker with these accounts, allowed ones first.
    Ask(Vec<usize>),
    /// Nothing fills.
    Refuse(Status),
}

/// Shortcuts that would copy a filled secret out of its field.
const CLIPBOARD_KEYS: &[&str] = &["c", "x", "v", "insert"];

/// The folder of the profile outside agents work in (agent_window.cc). A
/// request from one names it as `Jaal Agent:<pairing>`, so a grant given to
/// one pairing never covers another.
pub(crate) const AGENT_PROFILE: &str = "Jaal Agent";

/// The app's half of the vault, one per browser window.
pub(crate) struct Vault {
    /// The user's own profile.
    pub grants: Grants,
    /// The Agent profile, which has its own logins.
    pub agent_grants: Grants,
    pub seals: Seals,
    pub log: Log,
    /// Set by the engine's lock event or "Lock now", for both profiles;
    /// cleared when Windows Hello confirms the user.
    pub locked: bool,
    /// The submit a fill just started, until the tab's next held write.
    pub submit: Option<submit::Submit>,
}

impl Vault {
    pub fn open(profile: Option<&Path>) -> Self {
        let now = now();
        Self {
            grants: profile.map_or_else(Grants::default, |profile| {
                Grants::load(Grants::path(profile))
            }),
            agent_grants: profile.and_then(Path::parent).map_or_else(
                || Grants::empty(Access::AGENT, None),
                |user_data| {
                    Grants::load_with(Grants::path(&user_data.join(AGENT_PROFILE)), Access::AGENT)
                },
            ),
            seals: Seals::default(),
            log: profile.map_or_else(Log::in_memory, |profile| Log::open(Log::path(profile), now)),
            locked: false,
            submit: None,
        }
    }

    /// The rules of the profile a request or a login belongs to.
    pub fn rules(&self, profile: &str) -> &Grants {
        if profile.starts_with(AGENT_PROFILE) {
            &self.agent_grants
        } else {
            &self.grants
        }
    }

    pub fn rules_mut(&mut self, profile: &str) -> &mut Grants {
        if profile.starts_with(AGENT_PROFILE) {
            &mut self.agent_grants
        } else {
            &mut self.grants
        }
    }

    /// Ends grants in both profiles and logs each one.
    pub fn end(&mut self, status: Option<Status>, ends: impl Fn(&mut Grants) -> Vec<Grant>) {
        let ended: Vec<_> = [&mut self.grants, &mut self.agent_grants]
            .into_iter()
            .flat_map(ends)
            .collect();
        self.log_ended(status, ended);
    }

    pub fn log_ended(&mut self, status: Option<Status>, ended: Vec<Grant>) {
        let now = now();
        for grant in ended {
            self.log.append(Entry {
                at: now,
                kind: Kind::GrantEnded,
                agent: grant.agent,
                site: grant.origin,
                account: None,
                status,
                scope: Some(grant.scope),
                thread: (!grant.thread.is_empty()).then_some(grant.thread),
            });
        }
    }

    /// Ends the grants that ran out, and those of logins the user changed or
    /// deleted since. Run it before [`Vault::plan`].
    pub fn recheck(
        &mut self,
        profile: &str,
        accounts: &[VaultAccount],
        logins: Option<&[VaultLogin]>,
    ) {
        let now = now();
        self.end(None, |grants| grants.lapse(now));
        let changed = self.rules_mut(profile).recheck(accounts, logins);
        self.log_ended(None, changed);
    }

    /// Whether a tool call may reach the engine at all. The error is the
    /// fixed sentence the agent gets.
    pub fn gate(&self, tab: Tab, method: &str, call: &Value) -> Result<(), &'static str> {
        if self.seals.refuses(tab, method) {
            return Err(seal::REFUSED);
        }
        if method == "act" && self.seals.is_sealed(tab) {
            let actions = call["actions"].as_array().into_iter().flatten();
            for action in actions {
                if action["type"] == "press"
                    && let Some(key) = action["key"].as_str()
                    && copies(key)
                {
                    return Err(seal::REFUSED);
                }
            }
        }
        Ok(())
    }

    /// Seals a tab right after a fill and records its secret fields from
    /// jaal's own read of the page, which the agent never gets.
    pub fn prime(&mut self, tab: Tab, mut snapshot: Value) {
        self.seals.seal(tab);
        self.seals.mask(tab, &mut snapshot);
    }

    /// Masks a reply on its way to the agent.
    pub fn filter(&mut self, tab: Tab, reply: &mut Value) {
        self.seals.mask(tab, reply);
    }

    /// The engine's raw answer to a tool call, masked for the agent. The
    /// sidecar shapes `read` and `find` from this snapshot.
    pub fn answer(&mut self, tab: Tab, mut raw: Value) -> Value {
        self.filter(tab, &mut raw);
        raw
    }

    /// A write A4 held on `tab`. True when it is the vault's own submit,
    /// which goes through without a card; the tab's first held write after
    /// a fill uses that up either way. A filled tab's card shows no values.
    pub fn held_write(&mut self, tab: Tab, approval: &mut Value, now: std::time::Instant) -> bool {
        // A download or an upload never goes through by itself, whatever the
        // page names the file, and the user judges it by that name.
        if matches!(approval["kind"].as_str(), Some("download" | "upload")) {
            return false;
        }
        if let Some(submit) = self.submit.take_if(|submit| submit.tab == tab)
            && submit.covers(approval, now)
        {
            return true;
        }
        if self.seals.is_sealed(tab) {
            submit::mask(approval);
        }
        false
    }

    /// Picks what to do with an agent's `sign_in` before anything fills.
    /// `request.account` is ignored: each of `accounts` is decided in turn.
    pub fn plan(
        &mut self,
        request: &Request,
        accounts: &[VaultAccount],
        hint: Option<&str>,
    ) -> Plan {
        if !self.rules(request.profile).access().enabled {
            return Plan::Refuse(Status::Denied);
        }
        if self.locked {
            return Plan::Refuse(Status::Locked);
        }
        if accounts.is_empty() {
            return Plan::Refuse(Status::NoAccount);
        }
        let hint = hint
            .map(str::to_lowercase)
            .filter(|hint| !hint.trim().is_empty());
        let mut candidates: Vec<usize> = (0..accounts.len())
            .filter(|&index| {
                hint.as_ref().is_none_or(|hint| {
                    let account = &accounts[index];
                    account.username.to_lowercase().contains(hint.as_str())
                        || account.label.to_lowercase().contains(hint.as_str())
                })
            })
            .collect();
        if candidates.is_empty() {
            // A hint that matches nothing shows the whole list to the user.
            candidates = (0..accounts.len()).collect();
        }
        let mut allowed = Vec::new();
        let mut asked = Vec::new();
        for index in candidates {
            let one = Request {
                account: &accounts[index].id,
                ..request.clone()
            };
            match self.rules_mut(request.profile).decide(&one) {
                Decision::Allow => allowed.push(index),
                Decision::Ask => asked.push(index),
                Decision::Deny => {}
            }
        }
        match (allowed.as_slice(), asked.is_empty()) {
            ([one], true) => Plan::Fill(*one),
            ([], true) => Plan::Refuse(Status::Denied),
            _ => Plan::Ask(allowed.into_iter().chain(asked).collect()),
        }
    }

    pub fn record(&mut self, entry: Entry) {
        self.log.append(entry);
    }

    /// The vault locked: shorter grants end and every tab stays sealed.
    pub fn lock(&mut self, agent: &str) {
        self.locked = true;
        self.end(Some(Status::Locked), Grants::locked);
        self.log.append(Entry {
            at: now(),
            kind: Kind::Locked,
            agent: agent.to_owned(),
            site: String::new(),
            account: None,
            status: None,
            scope: None,
            thread: None,
        });
    }
}

/// `Control+C`, `Ctrl+Insert`, `Meta+V` and the like.
fn copies(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let mut parts = lower.split('+');
    let last = parts.next_back().unwrap_or("");
    let modified = lower.contains("control") || lower.contains("ctrl") || lower.contains("meta");
    let shifted_insert = lower.contains("shift") && last == "insert";
    (modified && CLIPBOARD_KEYS.contains(&last)) || shifted_insert
}

/// Seconds since the Unix epoch, the clock grants and the log share.
pub(crate) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// The site part of an HTTP(S) URL, `https://github.com`, or None for any
/// other scheme. Grants and the log store this and never the full URL.
pub(crate) fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    // Credentials in the URL never become part of a site's name.
    let host = authority.rsplit('@').next()?;
    if host.is_empty() {
        return None;
    }
    Some(format!(
        "{}://{}",
        scheme.to_ascii_lowercase(),
        host.to_ascii_lowercase()
    ))
}

/// `github.com` for `https://www.github.com`: how a site reads in the UI.
pub(crate) fn site_label(origin: &str) -> &str {
    let host = origin.split_once("://").map_or(origin, |(_, host)| host);
    host.strip_prefix("www.").unwrap_or(host)
}

#[cfg(test)]
mod tests;
