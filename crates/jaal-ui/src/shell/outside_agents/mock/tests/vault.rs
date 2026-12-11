use jaal_engine::{BrowserLease, Tab};

use super::*;
use crate::shell::{thread_browser::AgentTab, vault_ops::SignInChoice};
use crate::vault::{AGENT_PROFILE, Access, Kind, Policy, Scope, grants::LoginRule};

const ASK_FIRST: Access = Access {
    enabled: true,
    logins: LoginRule::AskFirst,
};

/// An outside session on a site with two saved logins that then calls
/// `sign_in` with a hint that fits one of them.
fn sign_in(cx: &mut TestAppContext, access: Option<Access>) -> (Browser, Tab) {
    sign_in_at(cx, "https://github.com/login", access)
}

fn sign_in_at(cx: &mut TestAppContext, url: &str, access: Option<Access>) -> (Browser, Tab) {
    let browser = paired(cx);
    let tab = browser
        .window
        .update(cx, |shell, _, cx| {
            drop(send(shell, "first", tabs(), cx));
            if let Some(access) = access {
                shell.set_vault_access(AGENT_PROFILE, access, cx);
            }
            let tab = shell.tabs()[0].tab;
            shell.engine.load(tab, url).unwrap();
            tab
        })
        .unwrap();
    cx.run_until_parked();
    browser
        .window
        .update(cx, |shell, _, cx| {
            let thread = shell.outside_groups()[0].running.clone().unwrap();
            let run = shell.thread_browser.runs.keys().next().unwrap().clone();
            let mut held = AgentTab::new(run.clone(), thread.clone());
            held.lease = Some(BrowserLease { tab, epoch: 1 });
            held.queue.push_back(json!({
                "id":"call", "runId":run, "threadId":thread,
                "call":{"method":"sign_in", "title":"Sign in", "hint":"work"},
            }));
            shell.thread_browser.tabs.insert(tab, held);
            shell.pump_browser_tab(tab, cx);
        })
        .unwrap();
    cx.run_until_parked();
    (browser, tab)
}

/// The `sign_in` answers jaal sent its agent backend.
fn statuses(shell: &Shell) -> Vec<String> {
    let requests = shell.ai.requests.as_ref().unwrap().borrow();
    requests
        .iter()
        .filter(|request| request["kind"] == "browser-result")
        .filter_map(|request| request["value"]["status"].as_str().map(str::to_owned))
        .collect()
}

fn kinds(shell: &Shell) -> Vec<(Kind, String)> {
    let entries = shell.thread_browser.vault.log.entries().iter();
    entries
        .map(|entry| (entry.kind, entry.agent.clone()))
        .collect()
}

#[gpui::test]
fn a_login_saved_for_agents_signs_in_without_a_prompt(cx: &mut TestAppContext) {
    let (browser, tab) = sign_in(cx, None);
    let window = browser.window;
    window
        .update(cx, |shell, _, _| {
            assert_eq!(statuses(shell), ["signed_in"]);
            assert_eq!(kinds(shell), [(Kind::Filled, "Claude Code".into())]);
            assert!(shell.thread_browser.vault.seals.is_sealed(tab));
        })
        .unwrap();
}

#[gpui::test]
fn a_site_without_a_login_says_so_while_1password_is_unavailable(cx: &mut TestAppContext) {
    let (browser, _) = sign_in_at(cx, "https://example.net/login", None);
    let window = browser.window;
    window
        .update(cx, |shell, _, _| {
            assert_eq!(statuses(shell), ["no_account"]);
        })
        .unwrap();
}

#[gpui::test]
fn the_switch_off_denies_an_outside_agent(cx: &mut TestAppContext) {
    let off = Access {
        enabled: false,
        ..Access::AGENT
    };
    let (browser, tab) = sign_in(cx, Some(off));
    let window = browser.window;
    window
        .update(cx, |shell, _, _| {
            assert_eq!(statuses(shell), ["denied"]);
            assert!(!shell.thread_browser.vault.seals.is_sealed(tab));
        })
        .unwrap();
}

#[gpui::test]
fn a_prompt_nobody_answers_ends_after_two_minutes(cx: &mut TestAppContext) {
    let (browser, tab) = sign_in(cx, Some(ASK_FIRST));
    let window = browser.window;
    window
        .update(cx, |shell, _, _| {
            assert!(statuses(shell).is_empty(), "the call waits");
            assert!(shell.thread_browser.tabs[&tab].sign_in.is_some());
        })
        .unwrap();
    cx.executor().advance_clock(Duration::from_secs(121));
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            assert_eq!(statuses(shell), ["needs_user"]);
            assert!(shell.thread_browser.tabs[&tab].sign_in.is_none());
            let kinds = kinds(shell).into_iter().map(|(kind, _)| kind);
            assert_eq!(kinds.collect::<Vec<_>>(), [Kind::Asked, Kind::Refused]);
        })
        .unwrap();
}

#[gpui::test]
fn an_approval_belongs_to_the_pairing_and_ends_with_it(cx: &mut TestAppContext) {
    let (browser, tab) = sign_in(cx, Some(ASK_FIRST));
    let window = browser.window;
    window
        .update(cx, |shell, _, cx| {
            let thread = shell.thread_browser.tabs[&tab].thread.clone();
            shell.choose_sign_in(&thread, tab, SignInChoice::Scope(Scope::Site), cx);
            shell.choose_sign_in(&thread, tab, SignInChoice::Approve, cx);
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |shell, _, cx| {
            assert_eq!(statuses(shell), ["signed_in"]);
            let vault = &shell.thread_browser.vault;
            assert!(vault.grants.list().is_empty(), "not the user's profile");
            let grants = vault.agent_grants.list();
            assert_eq!(grants.len(), 1);
            assert_eq!(grants[0].profile, "Jaal Agent:fixture");
            shell.revoke_outside_agent("fixture", cx);
            assert!(shell.thread_browser.vault.agent_grants.list().is_empty());
        })
        .unwrap();
}

#[gpui::test]
fn ask_every_time_takes_no_wider_answer(cx: &mut TestAppContext) {
    let browser = paired(cx);
    let window = browser.window;
    window
        .update(cx, |shell, _, cx| {
            shell.set_vault_policy(AGENT_PROFILE, "login-gh-2", Policy::Ask, cx);
            let settings = shell.vault_settings(AGENT_PROFILE);
            assert_eq!(settings.access, Access::AGENT);
            let own = shell.vault_settings(shell.own_vault_profile());
            let rule = |id: &str| own.logins.iter().find(|it| it.id == id).unwrap().policy;
            assert_eq!(rule("login-gh-2"), Policy::Ask, "its own default");
            assert_eq!(own.access, Access::OWN);
            let vault = &shell.thread_browser.vault;
            assert_eq!(vault.agent_grants.policy("login-gh-2"), Policy::Ask);
            assert_eq!(vault.grants.policy("login-gh-2"), Policy::Default);
            assert_eq!(
                vault.agent_grants.scopes("login-gh-2", false),
                [Scope::Once]
            );
        })
        .unwrap();
}

#[gpui::test]
fn lock_now_stops_agents_until_windows_hello(cx: &mut TestAppContext) {
    let browser = paired(cx);
    let window = browser.window;
    for locked in [true, false] {
        window
            .update(cx, |shell, _, cx| shell.lock_vault(cx))
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |shell, _, _| {
                assert_eq!(shell.thread_browser.vault.locked, locked);
            })
            .unwrap();
    }
}
