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
                    model: None,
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
