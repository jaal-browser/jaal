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
    // The user answered before the question's picture was in.
    tab.picturing.set(true);
    assert_eq!(tab.next_call(), None);
    tab.picturing.set(false);
    assert_eq!(tab.next_call(), Some(second));
    assert_eq!(tab.next_call(), None);
}

fn leased() -> AgentTab {
    let mut tab = AgentTab::new("run".into(), "thread".into());
    tab.lease = Some(BrowserLease {
        tab: Tab::from_raw(Default::default()),
        epoch: 1,
    });
    tab
}

#[test]
fn a_lease_that_ends_answers_the_call_waiting_for_approval() {
    let act = json!({"id": "1", "call": {"method": "act"}});
    let next = json!({"id": "2", "call": {"method": "snapshot"}});
    let mut tab = leased();
    tab.active = Some(act.clone());
    tab.result = Some(json!({"stopped": "approval_required"}));
    tab.approvals.push(json!({"id": "held"}));
    tab.queue.push_back(next.clone());
    assert_eq!(tab.lose_lease(), (vec![json!({"id": "held"})], Some(act)));
    assert_eq!(tab.lease, None);
    assert_eq!(tab.next_call(), Some(next));
}

#[test]
fn a_lease_that_ends_during_a_takeover_leaves_the_call_for_give_back() {
    let act = json!({"id": "1", "call": {"method": "act"}});
    let mut tab = leased();
    tab.active = Some(act.clone());
    tab.result = Some(json!({"stopped": "approval_required"}));
    tab.paused = true;
    assert_eq!(tab.lose_lease(), (vec![], None));
    assert_eq!(tab.active, Some(act));
}

#[test]
fn a_new_tab_is_the_agents_only_while_its_act_runs() {
    let mut tab = leased();
    assert!(!tab.acting());
    tab.active = Some(json!({"call": {"method": "act"}}));
    assert!(tab.acting());
    tab.approvals.push(json!({"id": "held"}));
    assert!(!tab.acting());
    tab.approvals.clear();
    tab.paused = true;
    assert!(!tab.acting());
    tab.paused = false;
    tab.active = Some(json!({"call": {"method": "read"}}));
    assert!(!tab.acting());
}

#[test]
fn a_new_tab_goes_to_the_agent_whose_page_opened_it() {
    let mut tab = leased();
    tab.active = Some(json!({"call": {"method": "act"}}));
    assert!(tab.opened_with(1));
    // Another agent's page opened it.
    assert!(!tab.opened_with(2));
    tab.active = None;
    assert!(!tab.opened_with(1));
}

#[test]
fn a_tab_mid_call_keeps_its_site_from_other_tabs() {
    let mut tab = AgentTab::new("run".into(), "thread".into());
    assert!(!tab.holds_site());
    // Taking the lease: the call is out, the lease not back yet.
    tab.active = Some(json!({"call": {"method": "read"}}));
    assert!(tab.holds_site() && !tab.idle());
    tab = leased();
    assert!(tab.holds_site() && tab.idle());
}

#[test]
fn only_engines_before_abi_1_31_hand_a_sites_lease_over() {
    assert!(leases::one_lease_per_site(30));
    assert!(!leases::one_lease_per_site(31));
}

#[test]
fn a_refused_file_goes_on_the_receipt_with_why() {
    let program = json!({"method": "Download", "url": "https://example.com/setup.exe",
        "outcome": "refused", "reason": "program"});
    assert_eq!(
        leases::refused_line(&program),
        "Download https://example.com/setup.exe · refused (a program)"
    );
    let folder = json!({"method": "Upload", "url": "https://example.com/form",
        "outcome": "refused", "reason": "unavailable"});
    assert_eq!(
        leases::refused_line(&folder),
        "Upload https://example.com/form · refused"
    );
}

#[cfg(feature = "mock-test")]
#[gpui::test]
fn a_question_goes_away_when_the_browser_ends_its_request(cx: &mut gpui::TestAppContext) {
    let (_mock, window) = crate::shell::mock::tests::browser(cx);
    window
        .update(cx, |shell, _, cx| {
            let tab = shell.tabs()[0].tab;
            let lease = BrowserLease { tab, epoch: 1 };
            let run = Run {
                thread: "thread".into(),
                space: 1,
                browser: true,
                rewind: false,
                pages: Vec::new(),
                effects: Vec::new(),
                step: None,
                outside: None,
            };
            shell.thread_browser.runs.insert("run".into(), run);
            let mut owned = AgentTab::new("run".into(), "thread".into());
            owned.lease = Some(lease);
            shell.thread_browser.tabs.insert(tab, owned);
            let mut say = |shell: &mut Shell, event: Value| {
                let json = event.to_string();
                shell.on_thread_browser_event(&Event::BrowserApproval { lease, json }, cx);
                shell.thread_browser.tabs[&tab].approvals.len()
            };
            let url = "https://example.com/form";
            let ask =
                |id: &str| json!({"id": id, "kind": "upload", "method": "Upload", "url": url});
            // A refused file was never held, so there is nothing to answer.
            let mut refused = ask("refused");
            refused["outcome"] = json!("refused");
            assert_eq!(say(shell, refused), 0);
            for outcome in ["timed_out", "page_gone", "an outcome from a newer engine"] {
                assert_eq!(say(shell, ask("held")), 1);
                assert_eq!(say(shell, json!({"id": "another", "outcome": outcome})), 1);
                assert_eq!(
                    say(shell, json!({"id": "held", "outcome": outcome})),
                    0,
                    "{outcome}"
                );
            }
            assert_eq!(
                shell.thread_browser.runs["run"].effects,
                [
                    "Upload https://example.com/form · refused",
                    "Upload https://example.com/form · denied (timed out)",
                    "Upload https://example.com/form · not sent (the page moved on)",
                    "Upload https://example.com/form · not sent",
                ]
            );
        })
        .unwrap();
}
