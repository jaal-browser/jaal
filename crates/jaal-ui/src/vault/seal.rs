//! The seal on a tab the vault filled.
//!
//! From the fill until the tab leaves the filled document, `read`, `find`
//! and `screenshot` are refused, and every snapshot or diff the agent gets
//! goes through [`Seals::mask`]. The engine masks the same fields before
//! they leave Chromium; this is the second lock on the same door.

use std::collections::{HashMap, HashSet};

use jaal_engine::Tab;
use serde_json::Value;

pub(crate) const REFUSED: &str = "This tab is sealed after a sign-in, so read, find and \
     screenshot are unavailable until the page changes. Do not try another route.";

/// Words in a field's accessible name that mark it as holding a secret.
const SECRET_NAMES: &[&str] = &[
    "password",
    "passcode",
    "passphrase",
    "one-time",
    "one time",
    "otp",
    "verification code",
    "security code",
    "authentication code",
    "2fa",
    "two-factor",
    "cvc",
    "cvv",
];

const TEXT_ROLES: &[&str] = &["textbox", "searchbox", "combobox", "spinbutton"];

#[derive(Default)]
struct TabSeal {
    sealed: bool,
    /// Every ref that has ever been a password or code field in this
    /// document. A field keeps its mask after the page changes its type.
    secret_refs: HashSet<String>,
    /// Set on a seal this side made. An engine before ABI 1.30 doesn't seal
    /// for a secret's fill, so nothing else would end it.
    own: Option<Own>,
}

struct Own {
    url: String,
    /// The tab started to load something since.
    loading: bool,
}

#[derive(Default)]
pub(crate) struct Seals {
    tabs: HashMap<Tab, TabSeal>,
}

impl Seals {
    /// The engine's own seal, which it also ends.
    pub fn seal(&mut self, tab: Tab) {
        let seal = self.tabs.entry(tab).or_default();
        seal.sealed = true;
        seal.own = None;
    }

    /// Seals a tab whose `fields` are about to take a secret, until it
    /// shows another page.
    #[cfg_attr(not(windows), expect(dead_code, reason = "a Windows-only pipe"))]
    pub fn seal_until_left(&mut self, tab: Tab, url: &str, fields: Vec<String>) {
        let seal = self.tabs.entry(tab).or_default();
        seal.secret_refs.extend(fields);
        if seal.sealed && seal.own.is_none() {
            return;
        }
        seal.sealed = true;
        seal.own = Some(Own {
            url: url.to_owned(),
            loading: false,
        });
    }

    /// A tab's state changed. A script can change the address without a
    /// load and keep the filled field, so both have to happen.
    pub fn page(&mut self, tab: Tab, url: &str, loading: bool) {
        let Some(own) = self.tabs.get_mut(&tab).and_then(|seal| seal.own.as_mut()) else {
            return;
        };
        if loading {
            own.loading = true;
        } else if own.loading && own.url != url {
            self.unseal(tab);
        }
    }

    /// The tab left the filled document: its refs are gone with it.
    pub fn unseal(&mut self, tab: Tab) {
        self.tabs.remove(&tab);
    }

    pub fn is_sealed(&self, tab: Tab) -> bool {
        self.tabs.get(&tab).is_some_and(|seal| seal.sealed)
    }

    /// Whether `method` is refused on the tab right now.
    pub fn refuses(&self, tab: Tab, method: &str) -> bool {
        self.is_sealed(tab) && matches!(method, "read" | "find" | "screenshot")
    }

    /// Drops the value of every secret field in a snapshot or an action's
    /// diffs, in place, and marks the field `secret`.
    pub fn mask(&mut self, tab: Tab, reply: &mut Value) {
        let seal = self.tabs.entry(tab).or_default();
        mask_value(reply, &mut seal.secret_refs);
        if !seal.sealed && seal.secret_refs.is_empty() {
            self.tabs.remove(&tab);
        }
    }
}

fn mask_value(value: &mut Value, refs: &mut HashSet<String>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| mask_value(item, refs)),
        Value::Object(map) => {
            if let Some(Value::String(reference)) = map.get("ref") {
                let reference = reference.clone();
                if refs.contains(&reference) || is_secret(map) {
                    refs.insert(reference);
                    map.remove("value");
                    map.insert("secret".into(), Value::Bool(true));
                }
            }
            map.values_mut().for_each(|item| mask_value(item, refs));
        }
        _ => {}
    }
}

fn is_secret(node: &serde_json::Map<String, Value>) -> bool {
    let flag = |key: &str| node.get(key).and_then(Value::as_bool) == Some(true);
    if flag("secret") || flag("password") {
        return true;
    }
    let role = node.get("role").and_then(Value::as_str).unwrap_or("");
    if !TEXT_ROLES.contains(&role) {
        return false;
    }
    // Blink reports a password field's value as bullets, one per character.
    let bullets = node
        .get("value")
        .and_then(Value::as_str)
        .is_some_and(|text| !text.is_empty() && text.chars().all(|c| matches!(c, '•' | '●' | '*')));
    let name = node
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    bullets || SECRET_NAMES.iter().any(|word| name.contains(word))
}
