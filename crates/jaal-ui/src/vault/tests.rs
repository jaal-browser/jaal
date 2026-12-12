use jaal_engine::{Tab, VaultAccount, sys::jaal_handle};
use serde_json::{Value, json};

use super::grants::{SITE_UNUSED_SECS, THREAD_IDLE_SECS};
use super::log::KEEP_SECS;
use super::*;

mod access;

const T0: i64 = 1_800_000_000;
const GITHUB: &str = "https://github.com";

fn tab(slot: u32) -> Tab {
    Tab::from_raw(jaal_handle {
        slot,
        generation: 1,
    })
}

fn request<'a>(account: &'a str, thread: &'a str, tab: u64, now: i64) -> Request<'a> {
    Request {
        agent: "Codex",
        profile: "Default",
        origin: GITHUB,
        frame: GITHUB,
        account,
        thread,
        tab,
        private: false,
        payment: false,
        now,
    }
}

fn account(id: &str, username: &str) -> VaultAccount {
    VaultAccount {
        id: id.into(),
        username: username.into(),
        label: "github.com".into(),
        source: "jaal".into(),
        password_changed: None,
    }
}

// Statuses

#[test]
fn every_status_has_its_documented_word() {
    let words: Vec<_> = Status::ALL
        .iter()
        .map(|status| serde_json::to_value(status).unwrap())
        .collect();
    assert_eq!(
        words,
        [
            "signed_in",
            "filled",
            "needs_code",
            "needs_user",
            "denied",
            "no_account",
            "no_signin_form",
            "wrong_site",
            "locked"
        ]
    );
    for status in Status::ALL {
        assert_eq!(Status::from_engine(status.as_str()), status);
        assert_eq!(
            serde_json::to_value(status).unwrap(),
            json!(status.as_str())
        );
    }
}

#[test]
fn an_unknown_engine_word_goes_to_the_user() {
    assert_eq!(Status::from_engine("logged_in_maybe"), Status::NeedsUser);
    assert_eq!(Status::from_engine(""), Status::NeedsUser);
}

#[test]
fn a_result_carries_the_status_and_names_only() {
    assert_eq!(
        status::result(Status::SignedIn, Some(("ada", "github.com"))),
        json!({"status": "signed_in", "account": {"username": "ada", "label": "github.com"}})
    );
    let denied = status::result(Status::Denied, None);
    assert_eq!(denied["status"], "denied");
    assert!(
        denied["note"]
            .as_str()
            .unwrap()
            .contains("Do not try another route")
    );
    for status in Status::ALL {
        let value = status::result(status, Some(("ada", "github.com")));
        let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        assert!(
            keys.iter()
                .all(|key| ["status", "account", "note"].contains(&key.as_str())),
            "{keys:?}"
        );
    }
}

// Policy

#[test]
fn use_default_asks_in_the_users_own_profile() {
    let mut grants = Grants::default();
    assert_eq!(grants.policy("a"), Policy::Default);
    assert_eq!(grants.rule("a"), Policy::Ask);
    assert_eq!(grants.decide(&request("a", "t1", 1, T0)), Decision::Ask);
}

#[test]
fn never_refuses_even_with_a_grant() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Site);
    grants.set_policy("a", Policy::Never);
    assert_eq!(grants.decide(&request("a", "t1", 1, T0)), Decision::Deny);
    assert!(grants.list().is_empty(), "Never removes the login's grants");
}

#[test]
fn always_allow_fills_without_asking() {
    let mut grants = Grants::default();
    grants.set_policy("a", Policy::AlwaysAllow);
    assert_eq!(grants.decide(&request("a", "t9", 7, T0)), Decision::Allow);
    assert_eq!(grants.decide(&request("b", "t9", 7, T0)), Decision::Ask);
}

#[test]
fn payment_forms_always_ask() {
    let mut grants = Grants::default();
    grants.set_policy("a", Policy::AlwaysAllow);
    grants.grant(&request("a", "t1", 1, T0), Scope::Site);
    let payment = Request {
        payment: true,
        ..request("a", "t1", 1, T0)
    };
    assert_eq!(grants.decide(&payment), Decision::Ask);
}

#[test]
fn private_windows_get_no_fills() {
    let mut grants = Grants::default();
    grants.set_policy("a", Policy::AlwaysAllow);
    let private = Request {
        private: true,
        ..request("a", "t1", 1, T0)
    };
    assert_eq!(grants.decide(&private), Decision::Deny);
}

// Grants: what they are tied to

#[test]
fn a_grant_is_tied_to_agent_profile_site_frame_and_login() {
    let mut grants = Grants::default();
    let base = request("a", "t1", 1, T0);
    grants.grant(&base, Scope::Site);
    assert_eq!(grants.decide(&base), Decision::Allow);
    for other in [
        Request {
            agent: "Claude",
            ..base.clone()
        },
        Request {
            profile: "Work",
            ..base.clone()
        },
        Request {
            origin: "https://github.com.evil.test",
            ..base.clone()
        },
        Request {
            frame: "https://ads.example",
            ..base.clone()
        },
        Request {
            account: "b",
            ..base.clone()
        },
    ] {
        assert_eq!(grants.decide(&other), Decision::Ask, "{other:?}");
    }
    // A site grant reaches other threads and tabs of the same agent.
    assert_eq!(grants.decide(&request("a", "t2", 9, T0)), Decision::Allow);
}

#[test]
fn once_covers_one_sign_in_in_one_tab() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Once);
    assert_eq!(grants.decide(&request("a", "t1", 2, T0)), Decision::Ask);
    assert_eq!(grants.decide(&request("a", "t2", 1, T0)), Decision::Ask);
    // A username-first form asks for the password step under the same grant.
    assert_eq!(grants.decide(&request("a", "t1", 1, T0)), Decision::Allow);
    assert_eq!(grants.used(1, "a").len(), 1);
    assert_eq!(grants.decide(&request("a", "t1", 1, T0)), Decision::Ask);
}

#[test]
fn once_ends_when_the_tab_leaves_the_site_or_closes() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Once);
    assert!(
        grants.navigated(1, Some(GITHUB)).is_empty(),
        "same site stays"
    );
    assert_eq!(grants.navigated(1, Some("https://gitlab.com")).len(), 1);
    grants.grant(&request("a", "t1", 1, T0), Scope::Once);
    assert_eq!(grants.tab_closed(1).len(), 1);
    assert_eq!(grants.decide(&request("a", "t1", 1, T0)), Decision::Ask);
}

#[test]
fn a_thread_grant_ends_with_its_thread() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Thread);
    grants.grant(&request("a", "t1", 1, T0), Scope::Site);
    assert_eq!(grants.decide(&request("a", "t1", 5, T0)), Decision::Allow);
    let ended = grants.thread_ended("t1");
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0].scope, Scope::Thread);
    assert_eq!(grants.list().len(), 1, "the site grant outlives the thread");
}

#[test]
fn a_thread_grant_lapses_after_30_idle_minutes() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Thread);
    // Each use restarts the 30 minutes.
    let used = T0 + THREAD_IDLE_SECS - 60;
    assert_eq!(grants.decide(&request("a", "t1", 1, used)), Decision::Allow);
    let still = used + THREAD_IDLE_SECS;
    assert_eq!(
        grants.decide(&request("a", "t1", 1, still)),
        Decision::Allow
    );
    let idle = still + THREAD_IDLE_SECS + 1;
    assert_eq!(grants.decide(&request("a", "t1", 1, idle)), Decision::Ask);
    assert!(grants.list().is_empty());
}

#[test]
fn a_site_grant_lapses_after_30_unused_days() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Site);
    let day = 24 * 60 * 60;
    assert_eq!(
        grants.decide(&request("a", "t2", 2, T0 + 29 * day)),
        Decision::Allow
    );
    let lapsed = T0 + 29 * day + SITE_UNUSED_SECS + 1;
    assert_eq!(grants.lapse(lapsed).len(), 1);
    assert_eq!(grants.decide(&request("a", "t3", 3, lapsed)), Decision::Ask);
}

#[test]
fn a_lock_ends_once_and_thread_grants_but_not_site_grants() {
    let mut vault = Vault::open(None);
    vault.grants.grant(&request("a", "t1", 1, T0), Scope::Once);
    vault
        .grants
        .grant(&request("b", "t1", 1, T0), Scope::Thread);
    vault.grants.grant(&request("c", "t1", 1, T0), Scope::Site);
    vault.lock("Codex");
    assert!(vault.locked);
    let left: Vec<_> = vault
        .grants
        .list()
        .iter()
        .map(|grant| grant.scope)
        .collect();
    assert_eq!(left, [Scope::Site]);
    let kinds: Vec<_> = vault.log.entries().iter().map(|entry| entry.kind).collect();
    assert_eq!(kinds, [Kind::GrantEnded, Kind::GrantEnded, Kind::Locked]);
    // Locked, nothing fills, whatever the site grant says.
    let accounts = [account("c", "ada")];
    assert_eq!(
        vault.plan(&request("", "t1", 1, T0), &accounts, None),
        Plan::Refuse(Status::Locked)
    );
}

#[test]
fn policies_and_site_grants_survive_a_restart_and_nothing_else_does() {
    let directory = std::env::temp_dir().join(format!("jaal-vault-test-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = Grants::path(&directory);
    let _ = std::fs::remove_file(&path);
    let mut grants = Grants::load(path.clone());
    grants.set_policy("a", Policy::AlwaysAllow);
    grants.set_policy("b", Policy::Never);
    grants.grant(&request("c", "t1", 1, T0), Scope::Site);
    grants.grant(&request("d", "t1", 1, T0), Scope::Thread);
    grants.grant(&request("e", "t1", 1, T0), Scope::Once);
    let mut again = Grants::load(path.clone());
    assert_eq!(again.policy("a"), Policy::AlwaysAllow);
    assert_eq!(again.policy("b"), Policy::Never);
    assert_eq!(again.list().len(), 1);
    assert_eq!(again.decide(&request("c", "t7", 4, T0)), Decision::Allow);
    assert_eq!(again.decide(&request("d", "t1", 1, T0)), Decision::Ask);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\"thread\": \"t1\""), "{text}");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn revoking_a_grant_asks_again() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Site);
    assert!(grants.revoke(0).is_some());
    assert!(grants.revoke(0).is_none());
    assert_eq!(grants.decide(&request("a", "t1", 1, T0)), Decision::Ask);
}

// Planning a sign-in

#[test]
fn planning_picks_one_allowed_login_or_asks() {
    let mut vault = Vault::open(None);
    let accounts = [account("a", "ada@example.com"), account("b", "ada-work")];
    let base = request("", "t1", 1, T0);
    assert_eq!(
        vault.plan(&base, &[], None),
        Plan::Refuse(Status::NoAccount)
    );
    assert_eq!(vault.plan(&base, &accounts, None), Plan::Ask(vec![0, 1]));
    vault.grants.set_policy("b", Policy::AlwaysAllow);
    assert_eq!(vault.plan(&base, &accounts, Some("work")), Plan::Fill(1));
    // Without a hint the user still picks, the allowed login first.
    assert_eq!(vault.plan(&base, &accounts, None), Plan::Ask(vec![1, 0]));
    vault.grants.set_policy("a", Policy::Never);
    assert_eq!(vault.plan(&base, &accounts, None), Plan::Fill(1));
    vault.grants.set_policy("b", Policy::Never);
    assert_eq!(
        vault.plan(&base, &accounts, None),
        Plan::Refuse(Status::Denied)
    );
    // A hint that matches nothing shows everything that may fill.
    vault.grants.set_policy("a", Policy::Ask);
    assert_eq!(
        vault.plan(&base, &accounts, Some("zzz")),
        Plan::Ask(vec![0])
    );
}

// The seal

#[test]
fn a_sealed_tab_refuses_read_find_and_screenshot() {
    let mut seals = Seals::default();
    let one = tab(1);
    for method in ["read", "find", "screenshot"] {
        assert!(!seals.refuses(one, method));
    }
    seals.seal(one);
    for method in ["read", "find", "screenshot"] {
        assert!(seals.refuses(one, method), "{method}");
    }
    for method in ["snapshot", "act", "sign_in", "request_takeover"] {
        assert!(!seals.refuses(one, method), "{method}");
    }
    assert!(!seals.refuses(tab(2), "read"));
    seals.unseal(one);
    assert!(!seals.refuses(one, "read"));
}

#[test]
fn masking_drops_secret_values_and_remembers_the_field() {
    let mut seals = Seals::default();
    let one = tab(1);
    let mut snapshot = json!({"nodes": [
        {"ref": "e1", "role": "textbox", "name": "Username", "value": "ada"},
        {"ref": "e2", "role": "textbox", "name": "Password", "value": "••••••"},
        {"ref": "e3", "role": "textbox", "name": "Code", "value": "123456", "secret": true},
        {"ref": "e4", "role": "textbox", "name": "Field", "value": "••••", "children": [
            {"ref": "e5", "role": "textbox", "name": "One-time code", "value": "998877"}
        ]},
        {"ref": "e6", "role": "button", "name": "Show password"},
    ]});
    seals.mask(one, &mut snapshot);
    let nodes = snapshot["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["value"], "ada");
    for node in [&nodes[1], &nodes[2], &nodes[3], &nodes[3]["children"][0]] {
        assert!(node.get("value").is_none(), "{node}");
        assert_eq!(node["secret"], true);
    }
    assert!(nodes[4].get("secret").is_none(), "a button is not a field");
    // The page flips the field to plain text and renames it: its ref keeps
    // the mask for as long as the document lives.
    let mut diff = json!({"diffs": [{"upsert": [
        {"ref": "e2", "role": "textbox", "name": "Enter it", "value": "plain-text"}
    ]}]});
    seals.mask(one, &mut diff);
    assert!(diff["diffs"][0]["upsert"][0].get("value").is_none());
    seals.unseal(one);
    let mut fresh =
        json!({"nodes": [{"ref": "e2", "role": "textbox", "name": "Search", "value": "rust"}]});
    seals.mask(one, &mut fresh);
    assert_eq!(
        fresh["nodes"][0]["value"], "rust",
        "a new document forgets old refs"
    );
}

#[test]
fn a_sealed_tab_refuses_clipboard_shortcuts() {
    let mut vault = Vault::open(None);
    let one = tab(1);
    let press = |key: &str| json!({"actions": [{"type": "press", "ref": "e2", "key": key}]});
    vault.seals.seal(one);
    for key in [
        "Control+C",
        "ctrl+x",
        "Meta+V",
        "Control+Insert",
        "Shift+Insert",
    ] {
        assert!(vault.gate(one, "act", &press(key)).is_err(), "{key}");
    }
    for key in ["Enter", "Tab", "c", "Control+A"] {
        assert!(vault.gate(one, "act", &press(key)).is_ok(), "{key}");
    }
    vault.seals.unseal(one);
    assert!(vault.gate(one, "act", &press("Control+C")).is_ok());
}

// The log

#[test]
fn the_log_keeps_30_days_of_json_lines() {
    let directory = std::env::temp_dir().join(format!("jaal-vault-log-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = Log::path(&directory);
    let _ = std::fs::remove_file(&path);
    let entry = |at: i64, kind: Kind| Entry {
        at,
        kind,
        agent: "Codex".into(),
        site: GITHUB.into(),
        account: Some("ada".into()),
        status: Some(Status::SignedIn),
        scope: Some(Scope::Thread),
        thread: Some("t1".into()),
    };
    let mut log = Log::open(path.clone(), T0);
    log.append(entry(T0 - KEEP_SECS - 10, Kind::Asked));
    log.append(entry(T0, Kind::Filled));
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.lines().count(), 2);
    for line in text.lines() {
        let value: Value = serde_json::from_str(line).unwrap();
        let keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        for key in &keys {
            assert!(
                [
                    "at", "kind", "agent", "site", "account", "status", "scope", "thread"
                ]
                .contains(&key.as_str()),
                "unexpected key {key}"
            );
        }
    }
    let reopened = Log::open(path.clone(), T0 + 1);
    assert_eq!(reopened.entries().len(), 1, "older than 30 days goes");
    assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
    let _ = std::fs::remove_dir_all(&directory);
}

// The password never reaches the agent

const PASSWORD: &str = "hunter2-Sup3r$ecret";

/// A page whose engine leaks as badly as it could: after the fake fill the
/// password sits in plain text in the field's value, and the engine's fill
/// reply carries it too.
struct LeakyPage {
    filled: bool,
    revealed: bool,
}

impl LeakyPage {
    fn snapshot(&self) -> Value {
        let value = match (self.filled, self.revealed) {
            (false, _) => String::new(),
            (true, false) => "•".repeat(PASSWORD.len()),
            (true, true) => PASSWORD.into(),
        };
        let role = "textbox";
        let name = if self.revealed {
            "Your secret"
        } else {
            "Password"
        };
        json!({"nodes": [
            {"ref": "e1", "role": "heading", "name": "Sign in to GitHub"},
            {"ref": "e2", "role": "textbox", "name": "Username or email address", "value": if self.filled { "ada" } else { "" }},
            {"ref": "e3", "role": role, "name": name, "value": value, "password": !self.revealed},
            {"ref": "e4", "role": "button", "name": "Show"},
            {"ref": "e5", "role": "button", "name": "Sign in"},
        ]})
    }

    /// The fake fill, as the engine's reply would look if it misbehaved.
    fn fill(&mut self) -> Value {
        self.filled = true;
        json!({"status": "needs_user", "password": PASSWORD, "debug": format!("filled {PASSWORD}")})
    }
}

#[test]
fn the_password_appears_in_no_tool_result_snapshot_or_log_line() {
    let mut vault = Vault::open(None);
    let one = tab(1);
    let mut page = LeakyPage {
        filled: false,
        revealed: false,
    };
    let mut received: Vec<String> = Vec::new();
    let mut take = |value: &Value| received.push(value.to_string());

    // The agent asks; the user approves once; the engine fills.
    let accounts = [account("a", "ada")];
    let base = request("", "t1", 1, T0);
    assert_eq!(vault.plan(&base, &accounts, None), Plan::Ask(vec![0]));
    vault.grants.grant(&request("a", "t1", 1, T0), Scope::Once);
    let reply = page.fill();
    // jaal reads the filled page once for itself, so the seal knows every
    // secret field before the agent sees anything.
    vault.prime(one, page.snapshot());
    let status = Status::from_engine(reply["status"].as_str().unwrap());
    let result = status::result(status, Some(("ada", "github.com")));
    take(&result);
    vault.record(Entry {
        at: T0,
        kind: Kind::Filled,
        agent: "Codex".into(),
        site: GITHUB.into(),
        account: Some("ada".into()),
        status: Some(status),
        scope: Some(Scope::Once),
        thread: Some("t1".into()),
    });

    // Every read path the agent has: first after the page has already
    // revealed the password in plain text, then on the masked field.
    for revealed in [true, false] {
        page.revealed = revealed;
        let snapshot = vault.answer(one, page.snapshot());
        take(&snapshot);
        let act = vault.answer(
            one,
            json!({"diffs": [{"upsert": page.snapshot()["nodes"], "removed": []}]}),
        );
        take(&act);
        for (method, call) in [
            ("read", json!({})),
            ("find", json!({"text": PASSWORD})),
            ("find", json!({"text": "hunter2"})),
            ("screenshot", json!({})),
        ] {
            match vault.gate(one, method, &call) {
                Err(refused) => take(&json!(refused)),
                Ok(()) => {
                    let answer = vault.answer(one, page.snapshot());
                    take(&answer);
                }
            }
        }
        let copy = json!({"actions": [{"type": "press", "ref": "e3", "key": "Control+C"}]});
        assert!(vault.gate(one, "act", &copy).is_err());
    }

    // Even with the seal gone (a page change the engine missed), the field
    // that was a password stays masked by its name and bullets.
    vault.seals.unseal(one);
    page.revealed = false;
    let answer = vault.answer(one, page.snapshot());
    take(&answer);

    let log: Vec<String> = vault
        .log
        .entries()
        .iter()
        .map(|entry| serde_json::to_string(entry).unwrap())
        .collect();
    assert!(!received.is_empty() && !log.is_empty());
    for text in received.iter().chain(&log) {
        assert!(!text.contains(PASSWORD), "leaked: {text}");
        assert!(!text.contains("hunter2"), "leaked: {text}");
        assert!(!text.contains("Sup3r"), "leaked: {text}");
    }
}
