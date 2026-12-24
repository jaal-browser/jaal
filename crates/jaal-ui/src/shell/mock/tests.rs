mod drag;
mod list_row;
mod peek;
mod rewind;

use super::super::*;
use crate::drag::{Dragged, Target};
use crate::library::How;
use crate::menu::Action;
use crate::sidebar::Node;
use gpui::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use jaal_engine::mock::MockEngine;

const PINNED: &str = "https://example.org/";
const OTHER: &str = "https://example.com/";

#[gpui::test]
fn ask_reads_the_browser_use_switch_for_each_request(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, cx| {
            shell.ai.requests = Some(Default::default());
            for enabled in [false, true] {
                shell.change_setting(
                    crate::settings::Setting::AiBrowser,
                    &enabled.to_string(),
                    cx,
                );
                let context = crate::command_bar::ask::AskContext {
                    tabs: Vec::new(),
                    pages: Vec::new(),
                    pick: None,
                };
                shell.ask("What is on this page?".into(), context, cx);
                let requests = shell.ai.requests.as_ref().unwrap().borrow();
                let request = requests.last().unwrap();
                assert_eq!(request["method"], "ask");
                assert_eq!(request["browserTools"], enabled);
            }
        })
        .unwrap();
}

#[gpui::test]
fn a_double_click_on_approve_leaves_the_next_question_open(cx: &mut TestAppContext) {
    use crate::ask::{Answer, Ask, Waiting};
    let (_mock, window) = browser(cx);
    let question = |id: &str| Waiting {
        id: id.into(),
        tab: None,
        icon: None,
        picture: None,
        ask: Ask::Tool {
            title: String::new(),
            detail: String::new(),
        },
    };
    window
        .update(cx, |shell, _, cx| {
            shell.ai.requests = Some(Default::default());
            shell.answer_ask("thread", &question("first"), Answer::Approve, cx);
            shell.answer_ask("thread", &question("second"), Answer::Approve, cx);
            let requests = shell.ai.requests.as_ref().unwrap().borrow();
            let answered: Vec<_> = requests
                .iter()
                .filter(|request| request["method"] == "answer")
                .map(|request| request["requestId"].clone())
                .collect();
            assert_eq!(answered, ["first"]);
        })
        .unwrap();
}

#[gpui::test]
fn a_followed_up_thread_keeps_its_effort(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, _| {
            shell.settings.ai.effort = "low".into();
            let mut thread = crate::ai::Thread {
                provider: "claude".into(),
                model: "opus".into(),
                effort: Some("high".into()),
                ..Default::default()
            };
            assert_eq!(shell.thread_pick(&thread).effort.as_deref(), Some("high"));
            thread.effort = None;
            assert_eq!(shell.thread_pick(&thread).effort.as_deref(), Some("low"));
        })
        .unwrap();
}

#[gpui::test]
fn a_thread_row_shows_whether_its_agent_works_or_waits(cx: &mut TestAppContext) {
    use super::super::thread_browser::AgentTab;
    use super::super::thread_ops::agent_rows::Status;
    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, _| {
            let tab = shell.tabs()[0].tab;
            assert_eq!(shell.thread_status("thread"), Status::Idle);
            shell
                .thread_browser
                .tabs
                .insert(tab, AgentTab::new("run".into(), "thread".into()));
            assert_eq!(shell.thread_status("thread"), Status::Working);
            shell
                .thread_browser
                .tabs
                .get_mut(&tab)
                .unwrap()
                .approvals
                .push(serde_json::json!({ "id": "approval" }));
            assert_eq!(shell.thread_status("thread"), Status::NeedsYou);
            assert_eq!(shell.thread_status("another thread"), Status::Idle);
            // A reply streaming, or a permission waiting, with no tab.
            shell.ai.threads.push(crate::ai::Thread {
                id: "tabless".into(),
                activity: crate::ai::Activity {
                    status: "running".into(),
                    ..Default::default()
                },
                ..Default::default()
            });
            assert_eq!(shell.thread_status("tabless"), Status::Working);
            if let Some(thread) = shell
                .ai
                .threads
                .iter_mut()
                .find(|thread| thread.id == "tabless")
            {
                thread.activity.waiting = 1;
            }
            assert_eq!(shell.thread_status("tabless"), Status::NeedsYou);
        })
        .unwrap();
}

#[gpui::test]
fn folding_back_mid_fold_turns_from_where_the_group_is(cx: &mut TestAppContext) {
    // With reduced motion a fold is over at once and there is no middle.
    if crate::motion::reduced() {
        return;
    }
    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, cx| {
            shell.toggle_thread_tabs("thread", cx);
            assert!(shell.thread_tabs_collapsed("thread"));
            assert!(shell.fold_open("thread").is_some_and(|open| open > 0.9));
            shell.toggle_thread_tabs("thread", cx);
            assert!(!shell.thread_tabs_collapsed("thread"));
            assert!(
                shell.fold_open("thread").is_some_and(|open| open > 0.9),
                "unfolding right after folding starts nearly open, not folded",
            );
        })
        .unwrap();
}

#[gpui::test]
fn a_new_thread_sends_the_model_and_reasoning_picked_with_the_keyboard(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, cx| {
            shell.ai.requests = Some(Default::default());
            shell.providers = crate::ai::providers::ProviderList::parse(
                br#"{"version":1,"checkedAt":1,"instances":[
                  {"id":"codex","name":"ChatGPT","status":"signedIn","models":[
                    {"id":"gpt-6.2-sol","name":"GPT-6.2-Sol","default":true,"efforts":["low","medium","high"],"defaultEffort":"medium"},
                    {"id":"gpt-6-luna","name":"GPT-6-Luna","small":true}]},
                  {"id":"claude","name":"Claude","status":"signedIn","models":[
                    {"id":"opus","name":"Opus 5.5","default":true,"efforts":["low","medium","high","xhigh","max"],"defaultEffort":"medium"},
                    {"id":"haiku","name":"Haiku 5.5","small":true}]}]}"#,
            );
            shell.open_new_thread("Plan a trip to Lisbon".into(), cx);
        })
        .unwrap();
    cx.run_until_parked();
    // The picker opens on ChatGPT. Left to the labs, down to Claude, right
    // to its models, Enter on Opus, then three steps from Medium to Max.
    for keys in [
        "secondary-shift-m",
        "left",
        "down",
        "right",
        "enter",
        "down",
        "down",
        "down",
        "enter",
    ] {
        cx.simulate_keystrokes(window.into(), keys);
        cx.run_until_parked();
    }
    window
        .update(cx, |shell, _, _| {
            let requests = shell.ai.requests.as_ref().unwrap().borrow();
            assert!(
                requests.iter().all(|request| request["method"] != "ask"),
                "nothing sends before Enter"
            );
        })
        .unwrap();
    cx.simulate_keystrokes(window.into(), "enter");
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            let requests = shell.ai.requests.as_ref().unwrap().borrow();
            let ask = requests
                .iter()
                .find(|request| request["method"] == "ask")
                .expect("an ask");
            assert_eq!(ask["text"], "Plan a trip to Lisbon");
            assert_eq!(ask["provider"], "claude");
            assert_eq!(ask["model"], "opus");
            assert_eq!(ask["effort"], "max");
            assert_eq!(ask["title"]["provider"], "claude");
            assert!(
                ask["pages"].is_null(),
                "the offered page goes only when taken"
            );
            // "Use the last model and reasoning I picked" is on by default.
            assert_eq!(shell.settings.ai.provider, "claude");
            assert_eq!(shell.settings.ai.effort, "max");
            assert_eq!(
                shell
                    .selected_thread
                    .as_ref()
                    .map(|thread| thread.title.as_str()),
                Some("Plan a trip to Lisbon")
            );
        })
        .unwrap();
}

#[gpui::test]
fn accounts_found_after_a_new_thread_opens_set_its_model(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    window
        .update(cx, |shell, _, cx| {
            shell.ai.requests = Some(Default::default());
            shell.providers = None;
            shell.open_new_thread("Plan a trip to Lisbon".into(), cx);
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |shell, _, cx| {
            assert_eq!(shell.settings.ai.provider, "codex");
            shell.providers = crate::ai::providers::ProviderList::parse(
                br#"{"version":1,"checkedAt":1,"instances":[
                  {"id":"codex","name":"ChatGPT","status":"signedOut","models":[]},
                  {"id":"claude","name":"Claude","status":"signedIn","models":[
                    {"id":"opus","name":"Opus 5.5","default":true}]}]}"#,
            );
            shell.update_thread(cx);
        })
        .unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes(window.into(), "enter");
    cx.run_until_parked();
    let requests = ai_requests(window, cx);
    let ask = requests
        .iter()
        .find(|request| request["method"] == "ask")
        .expect("an ask");
    assert_eq!(ask["provider"], "claude");
    assert_eq!(ask["model"], "opus");
}

fn browser(cx: &mut TestAppContext) -> (MockEngine, gpui::WindowHandle<Shell>) {
    let (mock, events) = MockEngine::new();
    let window = cx.update(|cx| {
        crate::bind_keys(cx);
        crate::start_browser(
            mock.engine(),
            Config {
                urls: vec![OTHER.into(), PINNED.into()],
                restore: false,
                startup_pages: false,
                fake_rows: 0,
                dark: Some(false),
                frameless: false,
                shared_overlay: false,
                bench: Default::default(),
            },
            events,
            Default::default(),
            cx,
        )
        .expect("mock browser window")
    });
    cx.run_until_parked();
    (mock, window)
}

fn pin(window: gpui::WindowHandle<Shell>, cx: &mut TestAppContext) -> Tab {
    let tab = window
        .update(cx, |shell, _, cx| {
            let tab = shell
                .tabs()
                .iter()
                .find(|row| row.url == PINNED)
                .unwrap()
                .tab;
            shell.drop_on(Target::PINNED_END, Dragged::Tab(tab), cx);
            shell.activate_tab(tab, cx);
            tab
        })
        .unwrap();
    cx.run_until_parked();
    tab
}

#[gpui::test]
fn closing_a_pinned_tab_removes_the_pin_and_reopens_in_today(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    pin(window, cx);
    cx.simulate_keystrokes(window.into(), "secondary-w");
    window
        .update(cx, |shell, _, _| {
            assert!(shell.layout.active().pinned.is_empty());
            assert!(shell.tabs().iter().all(|row| row.url != PINNED));
            let [task] = shell.library.tasks.as_slice() else {
                panic!("expected one closed task");
            };
            assert_eq!(task.how, How::Closed);
            assert_eq!(task.last_page().unwrap().url, PINNED);
        })
        .unwrap();
    cx.simulate_keystrokes(window.into(), "secondary-shift-t");
    cx.simulate_keystrokes(window.into(), "secondary-shift-t");
    window
        .update(cx, |shell, _, _| {
            assert!(shell.layout.active().pinned.is_empty());
            let today = shell.today_tabs(shell.layout.active_space);
            assert_eq!(
                shell
                    .tabs()
                    .iter()
                    .filter(|row| row.url == PINNED && today.contains(&row.tab))
                    .count(),
                1
            );
        })
        .unwrap();
}

#[gpui::test]
fn an_agent_working_in_a_pinned_tab_leaves_it_pinned(cx: &mut TestAppContext) {
    const THREAD: &str = "6b1f0c9e-2a57-4a7f-9d0b-1f2e3d4c5b6a";
    let (_mock, window) = browser(cx);
    let pinned = pin(window, cx);
    window
        .update(cx, |shell, _, cx| {
            shell.ai.requests = Some(Default::default());
            let space = shell.layout.active_space;
            shell.ai.threads.push(crate::ai::Thread {
                id: THREAD.into(),
                space,
                ..Default::default()
            });
            let today = shell
                .tabs()
                .iter()
                .find(|row| row.url == OTHER)
                .unwrap()
                .tab;
            let pin = Place::Pinned(shell.layout.active().pinned[0].id());
            assert_eq!(shell.places.get(&pinned), Some(&pin));
            for tab in [pinned, today] {
                let lease = jaal_engine::BrowserLease { tab, epoch: 1 };
                shell.add_browser_tab("run", THREAD, space, lease, false);
            }
            assert_eq!(shell.places.get(&pinned), Some(&pin));
            assert!(matches!(
                shell.places.get(&today),
                Some(Place::Thread { .. })
            ));
            shell.archive_thread(THREAD, cx);
            assert_eq!(shell.places.get(&pinned), Some(&pin));
            assert_eq!(shell.places.get(&today), Some(&Place::Today(space)));
        })
        .unwrap();
}

#[gpui::test]
fn unloaded_pin_stays_until_its_close_button_is_used(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    let tab = pin(window, cx);
    window
        .update(cx, |shell, window, cx| {
            shell.run_menu_action(Action::UnloadTab(tab), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |shell, window, _| {
            let [Node::Item(pin)] = shell.layout.active().pinned.as_slice() else {
                panic!("expected the pin to stay");
            };
            assert_eq!(pin.url, PINNED);
            assert!(shell.tabs().iter().all(|row| row.url != PINNED));
            assert!(shell.library.tasks.is_empty());
            window.focus(&shell.focus_handle);
        })
        .unwrap();
    cx.simulate_keystrokes(window.into(), "tab");
    // GPUI buttons activate on release.
    VisualTestContext::from_window(window.into(), cx).simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").unwrap(),
    });
    window
        .update(cx, |shell, _, _| {
            assert!(shell.layout.active().pinned.is_empty());
            let [task] = shell.library.tasks.as_slice() else {
                panic!("expected one closed task");
            };
            assert_eq!(task.how, How::Closed);
            assert_eq!(task.last_page().unwrap().url, PINNED);
        })
        .unwrap();
    cx.simulate_keystrokes(window.into(), "secondary-shift-t");
    window
        .update(cx, |shell, _, _| {
            assert!(shell.layout.active().pinned.is_empty());
            assert!(shell.tabs().iter().any(|row| row.url == PINNED));
        })
        .unwrap();
}

#[gpui::test]
fn a_narrow_window_holds_the_sidebar_back_so_the_page_keeps_400_dips(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    let resize = |width: f32, cx: &mut TestAppContext| {
        VisualTestContext::from_window(window.into(), cx)
            .simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
        cx.run_until_parked();
    };
    let width = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, _, _| {
                (shell.sidebar_width(), shell.layout.sidebar_width)
            })
            .unwrap()
    };
    resize(1300., cx);
    window
        .update(cx, |shell, _, cx| {
            shell.resizing = Some((0., shell.sidebar_width()));
            shell.resize_sidebar_to(1000., cx);
            shell.resizing = None;
        })
        .unwrap();
    assert_eq!(width(cx), (480, 480));
    resize(700., cx);
    assert_eq!(width(cx), (292, 480));
    window
        .update(cx, |shell, _, cx| {
            shell.resizing = Some((0., shell.sidebar_width()));
            shell.resize_sidebar_to(100., cx);
            shell.resizing = None;
        })
        .unwrap();
    assert_eq!(width(cx), (292, 480));
    resize(1300., cx);
    assert_eq!(width(cx), (480, 480));
}

fn ai_requests(
    window: gpui::WindowHandle<Shell>,
    cx: &mut TestAppContext,
) -> Vec<serde_json::Value> {
    window
        .update(cx, |shell, _, _| {
            shell
                .ai
                .requests
                .get_or_insert_with(Default::default)
                .borrow()
                .clone()
        })
        .unwrap()
}

fn active_url(window: gpui::WindowHandle<Shell>, cx: &mut TestAppContext) -> String {
    window
        .update(cx, |shell, _, _| shell.active_row().unwrap().url.clone())
        .unwrap()
}

#[gpui::test]
fn ctrl_enter_twice_from_the_composer_starts_a_thread_with_the_typed_words(
    cx: &mut TestAppContext,
) {
    let (_mock, window) = browser(cx);
    ai_requests(window, cx);
    cx.simulate_keystrokes(window.into(), "secondary-t h e l l o secondary-enter");
    let opened = window
        .update(cx, |shell, _, _| {
            (shell.command_bar.is_some(), shell.selected_thread.clone())
        })
        .unwrap();
    assert!(!opened.0, "the composer closed");
    assert_eq!(
        opened.1.map(|thread| thread.title).as_deref(),
        Some("New thread")
    );
    assert!(
        ai_requests(window, cx).is_empty(),
        "the thread waits for its prompt"
    );
    cx.simulate_keystrokes(window.into(), "secondary-enter");
    let requests = ai_requests(window, cx);
    let [ask] = requests.as_slice() else {
        panic!("expected one request, got {requests:?}");
    };
    assert_eq!(ask["method"], "ask");
    assert_eq!(ask["text"], "hello");
    let title = window
        .update(cx, |shell, _, _| {
            shell.selected_thread.clone().map(|thread| thread.title)
        })
        .unwrap();
    assert_eq!(title.as_deref(), Some("hello"));
}

#[gpui::test]
fn typing_new_thread_and_enter_opens_an_empty_thread_page(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    ai_requests(window, cx);
    cx.simulate_keystrokes(window.into(), "secondary-t n e w space t h r e a d enter");
    let thread = window
        .update(cx, |shell, _, _| shell.selected_thread.clone())
        .unwrap();
    assert_eq!(
        thread.map(|thread| thread.title).as_deref(),
        Some("New thread")
    );
    assert!(ai_requests(window, cx).is_empty());
    cx.simulate_keystrokes(window.into(), "h i enter");
    let requests = ai_requests(window, cx);
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["text"], "hi");
}

#[gpui::test]
fn esc_clears_the_words_before_it_closes_the_composer(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    let open = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, _, _| shell.command_bar.is_some())
            .unwrap()
    };
    cx.simulate_keystrokes(window.into(), "secondary-t g i t escape");
    assert!(open(cx), "the first Esc only clears");
    cx.simulate_keystrokes(window.into(), "escape");
    assert!(!open(cx));
    // Nothing was left typed, so the next composer opens empty and one Esc
    // closes it.
    cx.simulate_keystrokes(window.into(), "secondary-t escape");
    assert!(!open(cx));
    // Ctrl+L edits this tab's address, and one Esc leaves it as it was.
    cx.simulate_keystrokes(window.into(), "secondary-l g i t");
    assert!(open(cx));
    cx.simulate_keystrokes(window.into(), "escape");
    assert!(!open(cx));
}

#[gpui::test]
fn reopening_the_composer_soon_brings_back_its_words_selected(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx);
    cx.simulate_keystrokes(window.into(), "secondary-t z e b r a secondary-k");
    cx.simulate_keystrokes(window.into(), "secondary-t enter");
    assert!(
        active_url(window, cx).contains("zebra"),
        "{}",
        active_url(window, cx)
    );
    // Taken once: typing replaces the words that came back.
    cx.simulate_keystrokes(window.into(), "secondary-t o k a p i secondary-k");
    cx.simulate_keystrokes(window.into(), "secondary-t q u a g g a enter");
    let url = active_url(window, cx);
    assert!(url.contains("quagga") && !url.contains("okapi"), "{url}");
}
