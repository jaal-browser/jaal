use super::*;

#[test]
fn same_tab_calls_wait_for_input_and_approval() {
    let mut tab = AgentTab::new("run".into(), "thread".into());
    let first = json!({"id": "1", "call": {"method": "act"}});
    let second = json!({"id": "2", "call": {"method": "snapshot"}});
    tab.queue.extend([first.clone(), second.clone()]);
    tab.active = tab.next_call();
    assert_eq!(tab.active.as_ref(), Some(&first));
    assert_eq!(tab.next_call(), None);
    tab.active = None;
    tab.paused = true;
    assert_eq!(tab.next_call(), None);
    tab.approvals.push(json!({"id": "held"}));
    tab.paused = false;
    assert_eq!(tab.next_call(), None);
    tab.approvals.clear();
    assert_eq!(tab.next_call(), Some(second));
    assert_eq!(tab.next_call(), None);
}

#[cfg(feature = "mock-test")]
#[gpui::test]
fn only_an_idle_background_tab_opened_by_this_run_can_close(cx: &mut gpui::TestAppContext) {
    let (_mock, window) = crate::shell::mock::tests::browser(cx);
    window
        .update(cx, |shell, _, _| {
            let space = shell.layout.active_space;
            let thread = crate::ai::Thread {
                id: ai::id(),
                space,
                ..Default::default()
            };
            let owner = thread.owner_key().unwrap();
            let mut work = AgentTab::new("run".into(), thread.id.clone());
            let id = work.id.clone();
            shell.thread_browser.runs.insert(
                "run".into(),
                Run {
                    thread: thread.id.clone(),
                    space,
                    browser: true,
                    rewind: false,
                    pages: vec![],
                    effects: vec![],
                    step: None,
                    outside: None,
                },
            );
            shell.ai.threads.push(thread);
            let tab = shell
                .tabs()
                .iter()
                .find(|row| Some(row.tab) != shell.active)
                .unwrap()
                .tab;
            shell.places.insert(tab, Place::Thread { space, owner });
            work.opening = false;
            shell.thread_browser.tabs.insert(tab, work);
            assert!(shell.close_finished_tab("run", &id).is_err(), "borrowed");
            let work = shell.thread_browser.tabs.get_mut(&tab).unwrap();
            work.disposable = true;
            work.paused = true;
            assert!(shell.close_finished_tab("run", &id).is_err());
            let work = shell.thread_browser.tabs.get_mut(&tab).unwrap();
            work.paused = false;
            work.approvals.push(json!({"id":"held"}));
            assert!(shell.close_finished_tab("run", &id).is_err());
            shell
                .thread_browser
                .tabs
                .get_mut(&tab)
                .unwrap()
                .approvals
                .clear();
            assert!(shell.close_finished_tab("another", &id).is_err());
            let old = shell.active.replace(tab);
            assert!(shell.close_finished_tab("run", &id).is_err());
            shell.active = old;
            shell.places.insert(tab, Place::Today(space));
            assert!(shell.close_finished_tab("run", &id).is_err());
            shell.places.insert(tab, Place::Thread { space, owner });
            assert_eq!(
                shell.close_finished_tab("run", &id).unwrap(),
                json!({"closed":true})
            );
            assert!(!shell.is_agent_tab(tab));
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| assert_eq!(shell.tabs().len(), 1))
        .unwrap();
}
