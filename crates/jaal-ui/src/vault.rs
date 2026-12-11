//! The vault's rules on the app side (docs/ai.md section 6): who may sign
//! in where, the seal on a filled tab, the statuses agents get back and the
//! activity log. The engine holds the secrets and fills them; nothing in
//! this module ever sees a password, a one-time code, a passkey or a cookie.

pub(crate) mod grants;
pub(crate) mod log;
pub(crate) mod seal;
pub(crate) mod status;
pub(crate) mod submit;

use std::path::Path;

use jaal_engine::{Tab, VaultAccount};
use serde_json::Value;

pub(crate) use grants::{Decision, Grants, Policy, Request, Scope};
pub(crate) use log::{Entry, Kind, Log};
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

/// The app's half of the vault, one per browser window's profile.
pub(crate) struct Vault {
    pub grants: Grants,
    pub seals: Seals,
    pub log: Log,
    /// Set by the engine's lock event or "Lock now"; cleared when Windows
    /// Hello confirms the user.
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
            seals: Seals::default(),
            log: profile.map_or_else(Log::in_memory, |profile| Log::open(Log::path(profile), now)),
            locked: false,
            submit: None,
        }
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
            match self.grants.decide(&one) {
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
        let ended = self.grants.locked();
        let now = now();
        for grant in ended {
            self.log.append(Entry {
                at: now,
                kind: Kind::GrantEnded,
                agent: grant.agent,
                site: grant.origin,
                account: None,
                status: Some(Status::Locked),
                scope: Some(grant.scope),
                thread: (!grant.thread.is_empty()).then_some(grant.thread),
            });
        }
        self.log.append(Entry {
            at: now,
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
