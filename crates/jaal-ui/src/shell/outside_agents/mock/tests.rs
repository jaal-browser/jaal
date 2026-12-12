use std::sync::mpsc::{Receiver, sync_channel};

use gpui::{TestAppContext, WindowHandle};
use jaal_cli::{Envelope, VERSION};
use jaal_engine::mock::MockEngine;
use serde_json::Value;

use super::super::*;
use crate::shell::Config;

const TOKEN: &str = "a fixture credential";
const EXE: &str = r"C:\fixture\jaal.exe";

struct Browser {
    _mock: MockEngine,
    window: WindowHandle<Shell>,
    profile: std::path::PathBuf,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

/// A browser with one paired client, whose agent backend accepts every
/// request and never answers.
fn paired(cx: &mut TestAppContext) -> Browser {
    let (mock, events) = MockEngine::new();
    let window = cx.update(|cx| {
        crate::bind_keys(cx);
        let config = Config {
            urls: vec!["https://example.com/".into()],
            restore: false,
            startup_pages: false,
            fake_rows: 0,
            dark: Some(false),
            frameless: false,
            shared_overlay: false,
            bench: Default::default(),
        };
        crate::start_browser(mock.engine(), config, events, Default::default(), cx)
            .expect("mock browser window")
    });
    cx.run_until_parked();
    let profile = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/profiles")
        .join(format!("outside-{}", ai::id()));
    window
        .update(cx, |shell, _, _| {
            shell.ai.requests = Some(Default::default());
            shell.settings.ai.enabled = true;
            shell.settings.ai.browser_use = true;
            shell.settings.ai.other_apps = true;
            let now = timestamp();
            let mut store = GrantStore::open(&profile).unwrap();
            let record = GrantRecord {
                id: "fixture".into(),
                name: "jaal.exe".into(),
                executable: EXE.into(),
                access: Access::ReadAndAct,
                paired_at: now,
                last_used: now,
            };
            store.put(token_hash(TOKEN), record).unwrap();
            shell.load_outside_grants(&profile);
        })
        .unwrap();
    Browser {
        _mock: mock,
        window,
        profile,
    }
}

/// Sends one request from a conversation of Claude Code, as the pipe does.
fn send(
    shell: &mut Shell,
    conversation: &str,
    request: Request,
    cx: &mut Context<Shell>,
) -> Receiver<Reply> {
    let (reply, answer) = sync_channel(1);
    let envelope = Envelope {
        version: VERSION,
        id: ai::id(),
        credential: Some(TOKEN.into()),
        client: Some("Claude Code".into()),
        conversation: Some(conversation.into()),
        session_title: Some(format!("The {conversation} task")),
        request,
    };
    let incoming = Incoming {
        executable: EXE.into(),
        envelope,
        reply,
    };
    shell.on_outside_request(incoming, cx);
    answer
}

fn value(answer: Receiver<Reply>) -> Value {
    match answer.try_recv() {
        Ok(Reply::Ok { value }) => value,
        Ok(Reply::Error { message }) => Value::String(message),
        _ => panic!("jaal did not answer"),
    }
}

mod secrets;
mod vault;

fn tabs() -> Request {
    Request::Tool {
        name: "tabs".into(),
        arguments: json!({"title":"List tabs"}),
    }
}

#[gpui::test]
fn two_conversations_on_one_pairing_see_only_their_own_sessions(cx: &mut TestAppContext) {
    let browser = paired(cx);
    browser
        .window
        .update(cx, |shell, _, cx| {
            for name in ["first", "second"] {
                drop(send(shell, name, tabs(), cx));
            }
            let list = |shell: &mut Shell, name: &str, cx: &mut Context<Shell>| {
                value(send(shell, name, Request::SessionList {}, cx))
            };
            let first = list(shell, "first", cx);
            let second = list(shell, "second", cx);
            assert_eq!(first.as_array().map(Vec::len), Some(1));
            assert_eq!(second.as_array().map(Vec::len), Some(1));
            assert_ne!(first[0]["id"], second[0]["id"]);

            let theirs = first[0]["id"].as_str().unwrap().to_owned();
            for request in [
                Request::SessionInspect {
                    session: theirs.clone(),
                    run: None,
                },
                Request::SessionStop {
                    session: theirs.clone(),
                },
                Request::SessionArchive {
                    session: theirs.clone(),
                },
            ] {
                let refused = value(send(shell, "second", request, cx));
                assert_eq!(refused, "Unknown outside session");
            }
            assert_eq!(list(shell, "first", cx), first, "it still runs");
            assert_eq!(list(shell, "third", cx), json!([]));
        })
        .unwrap();
}

#[gpui::test]
fn a_script_runs_on_the_callers_own_session(cx: &mut TestAppContext) {
    let browser = paired(cx);
    browser
        .window
        .update(cx, |shell, _, cx| {
            let repl = |session: Option<String>| Request::Repl {
                code: "listBrowserTabs()".into(),
                title: Some("Look at the tabs \u{202e}".into()),
                session,
            };
            drop(send(shell, "first", repl(None), cx));
            let groups = shell.outside_groups();
            let thread = groups[0].running.clone().unwrap();
            let call = |shell: &Shell| {
                let requests = shell.ai.requests.as_ref().unwrap().borrow();
                let calls = requests.iter().filter(|call| call["name"] == "repl");
                calls.cloned().collect::<Vec<_>>()
            };
            let calls = call(shell);
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0]["threadId"], thread.as_str());
            assert_eq!(
                calls[0]["arguments"],
                json!({"title":"Look at the tabs", "code":"listBrowserTabs()"})
            );

            drop(send(shell, "first", repl(Some(thread.clone())), cx));
            assert_eq!(call(shell).len(), 2, "the running session takes it");
            let refused = value(send(shell, "second", repl(Some(thread)), cx));
            assert!(refused.as_str().unwrap().contains("isn't running"));
            assert_eq!(call(shell).len(), 2);
        })
        .unwrap();
}

#[gpui::test]
fn memory_is_empty_and_history_is_refused(cx: &mut TestAppContext) {
    let browser = paired(cx);
    browser
        .window
        .update(cx, |shell, _, cx| {
            let queries = vec!["mugs".to_owned()];
            let memory = Request::MemorySearch {
                queries: queries.clone(),
            };
            let found = value(send(shell, "first", memory, cx));
            assert_eq!(found["results"], json!([]));
            for request in [
                Request::HistorySearch { queries },
                Request::HistoryRead { id: "1".into() },
            ] {
                let refused = value(send(shell, "first", request, cx));
                assert!(
                    refused
                        .as_str()
                        .unwrap()
                        .contains("hasn't let your pairing")
                );
            }
            assert!(
                shell
                    .outside_groups()
                    .iter()
                    .all(|group| group.running.is_none())
            );
        })
        .unwrap();
}

#[gpui::test]
fn each_conversation_is_one_group_with_its_title_and_tabs(cx: &mut TestAppContext) {
    let browser = paired(cx);
    browser
        .window
        .update(cx, |shell, _, cx| {
            for name in ["first", "second", "first"] {
                drop(send(shell, name, tabs(), cx));
            }
            let groups = shell.outside_groups();
            let titles: Vec<_> = groups.iter().map(|group| group.title.as_deref()).collect();
            assert_eq!(titles, [Some("The second task"), Some("The first task")]);
            assert!(groups.iter().all(|group| group.agent == "Claude Code"));
            assert_ne!(groups[0].id, groups[1].id);

            let thread = groups[1].running.clone().unwrap();
            assert_eq!(groups[1].threads, [thread.clone()]);
            let tab = shell.tabs()[0].tab;
            let held = crate::shell::thread_browser::AgentTab::new("run".into(), thread);
            shell.thread_browser.tabs.insert(tab, held);
            let groups = shell.outside_groups();
            assert_eq!(groups[1].tabs, [tab]);
            assert!(groups[0].tabs.is_empty());

            let status = value(send(shell, "first", Request::Status {}, cx));
            assert_eq!(status["title"], "The first task");
            assert_eq!(status["session"]["tabs"], 1);

            shell.revoke_outside_agent("fixture", cx);
            assert!(shell.outside_groups().is_empty());
        })
        .unwrap();
}
