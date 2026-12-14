//! The agent access rules: the switch, the defaults, what a policy does to a
//! grant, and when a grant ends by itself.

use jaal_engine::VaultLogin;

use super::super::grants::{ONCE_SECS, THREAD_SECS};
use super::*;

const OUTSIDE: &str = "Jaal Agent:pairing-1";

fn directory(name: &str) -> std::path::PathBuf {
    let directory = std::env::temp_dir().join(format!("jaal-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory
}

fn login(id: &str) -> VaultLogin {
    VaultLogin {
        id: id.into(),
        origin: GITHUB.into(),
        username: "ada".into(),
        label: "github.com".into(),
    }
}

fn kinds(vault: &Vault) -> Vec<Kind> {
    vault.log.entries().iter().map(|entry| entry.kind).collect()
}

#[test]
fn the_switch_off_refuses_every_fill() {
    let directory = directory("vault-switch-off");
    let off = Access {
        enabled: false,
        ..Access::OWN
    };
    let mut vault = Vault::open(None);
    vault.grants = Grants::load_with(Grants::path(&directory), off);
    vault.grants.set_policy("a", Policy::AlwaysAllow);
    vault.grants.grant(&request("a", "t1", 1, T0), Scope::Site);
    let accounts = [account("a", "ada")];
    let base = request("", "t1", 1, T0);
    assert_eq!(
        vault.plan(&base, &accounts, None),
        Plan::Refuse(Status::Denied)
    );
    assert_eq!(
        vault.grants.decide(&request("a", "t1", 1, T0)),
        Decision::Deny
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn the_agent_profile_has_its_own_rules_and_allows_its_logins() {
    let directory = directory("vault-profiles");
    let own = directory.join("Default");
    let mut vault = Vault::open(Some(&own));
    let accounts = [account("a", "ada")];
    let outside = Request {
        profile: OUTSIDE,
        ..request("", "t1", 1, T0)
    };
    let inside = request("", "t1", 1, T0);
    assert_eq!(vault.plan(&outside, &accounts, None), Plan::Fill(0));
    assert_eq!(vault.plan(&inside, &accounts, None), Plan::Ask(vec![0]));

    // A rule for one profile's login leaves the same login in the other be.
    vault.rules_mut(OUTSIDE).set_policy("a", Policy::Never);
    vault.grants.set_policy("a", Policy::AlwaysAllow);
    let mut again = Vault::open(Some(&own));
    assert_eq!(
        again.plan(&outside, &accounts, None),
        Plan::Refuse(Status::Denied)
    );
    assert_eq!(again.plan(&inside, &accounts, None), Plan::Fill(0));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_grant_for_one_pairing_never_covers_another() {
    let mut grants = Grants::default();
    let first = Request {
        profile: OUTSIDE,
        ..request("a", "t1", 1, T0)
    };
    grants.grant(&first, Scope::Site);
    let second = Request {
        profile: "Jaal Agent:pairing-2",
        ..first.clone()
    };
    assert_eq!(grants.decide(&second), Decision::Ask);
    assert_eq!(grants.decide(&first), Decision::Allow);
    assert_eq!(grants.profile_ended(OUTSIDE).len(), 1);
    assert_eq!(grants.decide(&first), Decision::Ask);
}

#[test]
fn rules_survive_a_restart_and_an_unreadable_file_asks() {
    let directory = directory("vault-rules");
    let path = Grants::path(&directory.join("not made yet"));
    let mut grants = Grants::load_with(path.clone(), Access::AGENT);
    assert_eq!(grants.access(), Access::AGENT);
    grants.set_policy("a", Policy::Never);
    let reloaded = Grants::load_with(path.clone(), Access::AGENT);
    assert_eq!(reloaded.policy("a"), Policy::Never);
    assert_eq!(reloaded.access(), Access::AGENT);
    std::fs::write(&path, "{ not json").unwrap();
    let mut broken = Grants::load_with(path, Access::AGENT);
    assert_eq!(
        broken.decide(&request("a", "t1", 1, T0)),
        Decision::Ask,
        "the file may have held a Never"
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn ask_every_time_offers_once_only() {
    let mut grants = Grants::default();
    let base = request("a", "t1", 1, T0);
    grants.grant(&base, Scope::Site);
    grants.grant(&base, Scope::Thread);
    assert_eq!(grants.scopes("a", false), Scope::ALL);
    assert_eq!(grants.set_policy("a", Policy::Ask).len(), 2);
    assert_eq!(grants.decide(&base), Decision::Ask);
    assert_eq!(grants.scopes("a", false), [Scope::Once]);
    // A wider answer still covers this one sign-in only.
    grants.grant(&base, Scope::Site);
    assert_eq!(grants.list()[0].scope, Scope::Once);
    assert_eq!(grants.decide(&base), Decision::Allow);
    assert_eq!(grants.decide(&request("a", "t2", 2, T0)), Decision::Ask);
}

#[test]
fn a_payment_form_offers_no_site_grant_and_never_still_refuses_it() {
    let mut grants = Grants::default();
    assert_eq!(grants.scopes("a", true), [Scope::Once, Scope::Thread]);
    grants.set_policy("a", Policy::Never);
    let payment = Request {
        payment: true,
        ..request("a", "t1", 1, T0)
    };
    assert_eq!(grants.decide(&payment), Decision::Deny);
}

#[test]
fn a_once_grant_lapses_after_5_minutes() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Once);
    let late = T0 + ONCE_SECS;
    assert_eq!(grants.decide(&request("a", "t1", 1, late)), Decision::Allow);
    assert_eq!(
        grants.decide(&request("a", "t1", 1, late + 1)),
        Decision::Ask,
        "using it doesn't extend it"
    );
}

#[test]
fn a_thread_grant_lapses_after_2_hours_however_busy() {
    let mut grants = Grants::default();
    grants.grant(&request("a", "t1", 1, T0), Scope::Thread);
    let step = THREAD_IDLE_SECS / 2;
    for at in (T0..=T0 + THREAD_SECS).step_by(step as usize) {
        let asked = grants.decide(&request("a", "t1", 1, at));
        assert_eq!(asked, Decision::Allow, "{}", at - T0);
    }
    let over = T0 + THREAD_SECS + 1;
    assert_eq!(grants.decide(&request("a", "t1", 1, over)), Decision::Ask);
}

#[test]
fn a_changed_password_ends_the_logins_grants() {
    let mut vault = Vault::open(None);
    let at = now();
    vault.grants.grant(&request("a", "t1", 1, at), Scope::Site);
    vault.grants.grant(&request("b", "t1", 1, at), Scope::Site);
    let changed = |id: &str, changed: i64| VaultAccount {
        password_changed: Some(changed),
        ..account(id, "ada")
    };
    let known = [login("a"), login("b")];
    let before = [changed("a", at - 10), changed("b", at - 10)];
    vault.recheck("Default", &before, Some(&known));
    assert_eq!(vault.grants.list().len(), 2, "changed before the approval");
    let after = [changed("a", at + 5), changed("b", at - 10)];
    vault.recheck("Default", &after, Some(&known));
    let left: Vec<_> = vault.grants.list().iter().map(|it| &it.account).collect();
    assert_eq!(left, ["b"]);
    assert_eq!(kinds(&vault), [Kind::GrantEnded]);
}

#[test]
fn a_login_moved_to_another_site_loses_its_grants() {
    let mut vault = Vault::open(None);
    vault
        .grants
        .grant(&request("a", "t1", 1, now()), Scope::Site);
    // An engine still loading the logins says nothing about this one.
    vault.recheck("Default", &[], None);
    assert_eq!(vault.grants.list().len(), 1);
    vault.recheck("Default", &[], Some(&[login("b")]));
    assert!(vault.grants.list().is_empty());
}

#[test]
fn recent_activity_is_the_last_30_days_newest_first() {
    let mut vault = Vault::open(None);
    let day = 24 * 60 * 60;
    let asked = |at| Entry {
        at,
        kind: Kind::Asked,
        agent: "Codex".into(),
        site: GITHUB.into(),
        account: None,
        status: None,
        scope: None,
        thread: None,
    };
    for at in [T0 - 30 * day - 1, T0 - 30 * day, T0] {
        vault.record(asked(at));
    }
    let recent: Vec<_> = vault.log.recent(T0).map(|entry| entry.at).collect();
    assert_eq!(recent, [T0, T0 - 30 * day]);
    // A browser left open drops old entries as new ones arrive.
    vault.record(asked(T0 + 2 * day));
    assert_eq!(vault.log.entries().len(), 2);
}
