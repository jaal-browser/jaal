use jaal_cli::secrets::SecretText;
use jaal_engine::Tab;

use super::*;
use crate::shell::thread_browser::AgentTab;

const VALUE: &str = "correct horse 9";

fn set(name: &str, host: Option<&str>) -> Request {
    Request::SecretSet {
        name: name.into(),
        host: host.map(str::to_owned),
        value: SecretText::new(VALUE.into()),
    }
}

/// A run driving `page`, with `actions` as its next call.
fn act(shell: &mut Shell, page: &str, actions: Value, cx: &mut Context<Shell>) -> Tab {
    act_leased(shell, None, page, actions, cx)
}

fn act_leased(
    shell: &mut Shell,
    lease: Option<jaal_engine::BrowserLease>,
    page: &str,
    actions: Value,
    cx: &mut Context<Shell>,
) -> Tab {
    drop(send(shell, "first", tabs(), cx));
    let (run, thread) = {
        let groups = shell.outside_groups();
        let thread = groups[0].running.clone().unwrap();
        let runs = &shell.thread_browser.runs;
        assert_eq!(runs.len(), 1);
        (runs.keys().next().unwrap().clone(), thread)
    };
    let tab = shell.tabs()[0].tab;
    let mut held = AgentTab::new(run.clone(), thread.clone());
    held.lease = lease;
    held.page = Some((page.into(), String::new()));
    held.queue.push_back(json!({
        "id":"call", "runId":run, "threadId":thread,
        "call":{"method":"act", "title":"Sign in", "actions":actions},
    }));
    shell.thread_browser.tabs.insert(tab, held);
    shell.pump_browser_tab(tab, cx);
    tab
}

fn fill(name: &str) -> Value {
    json!([{"type":"fill", "ref":"e5", "text":{"secret":name}}])
}

/// Everything jaal sent its agent backend.
fn sent(shell: &Shell) -> String {
    let requests = shell.ai.requests.as_ref().unwrap().borrow();
    requests.iter().map(Value::to_string).collect()
}

/// Every file under `folder`, as text.
fn files(folder: &Path) -> String {
    let entries = std::fs::read_dir(folder).unwrap().flatten();
    entries
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                return files(&path);
            }
            String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned()
        })
        .collect()
}

#[gpui::test]
fn a_value_stays_out_of_replies_threads_and_the_profile(cx: &mut TestAppContext) {
    let browser = paired(cx);
    let window = browser.window;
    window
        .update(cx, |shell, _, cx| {
            let kept = value(send(shell, "first", set("KEY", None), cx));
            assert_eq!(kept, json!({"status":"kept", "name":"KEY"}));
            let listed = value(send(shell, "second", Request::SecretList {}, cx));
            assert_eq!(listed[0]["name"], "KEY", "the pairing shares them");
            assert!(!listed.to_string().contains("horse"));

            drop(send(
                shell,
                "first",
                Request::Exec {
                    task: format!("Sign in with {VALUE}"),
                    session: None,
                    wait_secs: None,
                },
                cx,
            ));
            let sent = sent(shell);
            assert!(sent.contains("Sign in with [secret KEY]"), "{sent}");
            assert!(!sent.contains("horse"));

            let cleared = value(send(
                shell,
                "first",
                Request::SecretClear { name: None },
                cx,
            ));
            assert_eq!(cleared["count"], 1);
            let listed = value(send(shell, "first", Request::SecretList {}, cx));
            assert_eq!(listed, json!([]));
        })
        .unwrap();
    cx.run_until_parked();
    assert!(!files(&browser.profile).contains("horse"));
}

#[gpui::test]
fn a_handle_seals_the_tab_and_its_value_goes_no_further(cx: &mut TestAppContext) {
    let browser = paired(cx);
    let window = browser.window;
    let tab = window
        .update(cx, |shell, _, cx| {
            drop(send(shell, "first", set("KEY", Some("example.com")), cx));
            let tab = act(shell, "https://example.com/", fill("KEY"), cx);
            assert!(shell.thread_browser.vault.seals.refuses(tab, "read"));
            tab
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            // The engine answered, so the frame is done with. What the page
            // showed goes back without the value.
            let frame = json!({"runId":run_of(shell, tab), "call":{"method":"act"}});
            let shown = json!({"diffs":[{"upsert":[{"name":format!("Hi {VALUE}")}]}]});
            shell.browser_reply(&frame, Ok(shown));
            shell.browser_reply(&frame, Err(format!("no {VALUE}")));
            let sent = sent(shell);
            assert!(sent.contains("Hi [secret KEY]"), "{sent}");
            assert!(sent.contains("no [secret KEY]"), "{sent}");
            assert!(!sent.contains("horse"));

            let seals = &mut shell.thread_browser.vault.seals;
            seals.page(tab, "https://example.com/#top", false);
            assert!(seals.is_sealed(tab), "a script changed the address");
            seals.page(tab, "https://example.com/#top", true);
            seals.page(tab, "https://example.com/home", false);
            assert!(!seals.is_sealed(tab));
        })
        .unwrap();
}

#[gpui::test]
fn a_handle_fills_between_the_actions_around_it(cx: &mut TestAppContext) {
    let browser = paired(cx);
    let window = browser.window;
    let tab = window
        .update(cx, |shell, _, cx| {
            drop(send(shell, "first", set("KEY", Some("example.com")), cx));
            let tab = shell.tabs()[0].tab;
            let lease = jaal_engine::BrowserLease { tab, epoch: 1 };
            let mut actions = fill("KEY");
            let second = fill("KEY")[0].clone();
            actions.as_array_mut().unwrap().push(second);
            act_leased(shell, Some(lease), "https://example.com/", actions, cx)
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            assert_eq!(shell.engine.vault_sealed(tab), Ok(true));
            let requests = shell.ai.requests.as_ref().unwrap().borrow();
            let answer = requests
                .iter()
                .find(|request| request["kind"] == "browser-result")
                .expect("the batch was answered");
            assert_eq!(answer["value"]["diffs"].as_array().map(Vec::len), Some(2));
            assert_eq!(answer["value"]["stopped"], Value::Null);
        })
        .unwrap();
}

#[gpui::test]
fn a_fetch_is_refused_before_it_leaves(cx: &mut TestAppContext) {
    let browser = paired(cx);
    let window = browser.window;
    window
        .update(cx, |shell, _, cx| {
            drop(send(shell, "first", set("KEY", None), cx));
            let bound = set("API", Some("api.example.com"));
            drop(send(shell, "first", bound, cx));
            let tab = act(shell, "https://example.com/", json!([]), cx);
            let run = run_of(shell, tab);
            let frame = |url: &str, name: &str| {
                json!({
                    "id":"call", "runId":run, "threadId":shell.thread_browser.tabs[&tab].thread,
                    "call":{
                        "method":"fetch", "title":"Ask the API", "verb":"GET", "url":url,
                        "headers":[["Authorization", [{"secret":name}]]],
                    },
                })
            };
            let calls = [
                (frame("https://api.example.com/", "KEY"), "has no host"),
                (
                    frame("https://other.example/", "API"),
                    "bound to another host",
                ),
                (
                    frame("http://api.example.com/", "API"),
                    "full https address",
                ),
            ];
            for (frame, error) in calls {
                shell.browser_tool(&run, frame, cx);
                let sent = sent(shell);
                assert!(sent.contains(error), "{error}: {sent}");
            }
            assert!(!sent(shell).contains("horse"));
        })
        .unwrap();
}

fn run_of(shell: &Shell, tab: Tab) -> String {
    shell.thread_browser.tabs[&tab].run.clone()
}

#[gpui::test]
fn a_handle_is_refused_where_it_could_leak(cx: &mut TestAppContext) {
    for (page, name, locked, error) in [
        (
            "http://example.com/",
            "SITE",
            false,
            "only on an https page",
        ),
        (
            "https://example.com:8443/",
            "SITE",
            false,
            "only on an https page",
        ),
        ("https://example.com/", "SITE", true, "The vault is locked"),
        (
            "https://example.com/",
            "OTHER",
            false,
            "No secret has this name",
        ),
        (
            "https://example.com/",
            "API",
            false,
            "bound to another host",
        ),
        ("https://example.com/", "KEY", false, "--host SITE"),
    ] {
        let browser = paired(cx);
        let window = browser.window;
        window
            .update(cx, |shell, _, cx| {
                drop(send(shell, "first", set("KEY", None), cx));
                drop(send(shell, "first", set("SITE", Some("example.com")), cx));
                let bound = set("API", Some("api.example.com"));
                drop(send(shell, "first", bound, cx));
                shell.thread_browser.vault.locked = locked;
                let tab = act(shell, page, fill(name), cx);
                let sent = sent(shell);
                assert!(sent.contains(error), "{error}: {sent}");
                assert!(shell.thread_browser.tabs[&tab].active.is_none());
                assert!(!shell.thread_browser.vault.seals.is_sealed(tab));
            })
            .unwrap();
    }
}

#[gpui::test]
fn revoking_a_pairing_forgets_its_secrets(cx: &mut TestAppContext) {
    let browser = paired(cx);
    let window = browser.window;
    window
        .update(cx, |shell, _, cx| {
            drop(send(shell, "first", set("KEY", Some("example.com")), cx));
            // Secrets are kept by the pairing's key, and revoked by its id.
            let key = token_hash(TOKEN);
            let take = |shell: &Shell| shell.outside_secret(&key, "KEY", "example.com");
            assert!(take(shell).is_ok());
            shell.revoke_outside_agent("fixture", cx);
            assert!(take(shell).is_err());
        })
        .unwrap();
}
