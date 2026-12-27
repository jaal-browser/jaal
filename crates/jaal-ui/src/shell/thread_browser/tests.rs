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
            let work = shell.thread_browser.tabs.get_mut(&tab).unwrap();
            work.approvals.clear();
            work.picturing.set(true);
            assert!(shell.close_finished_tab("run", &id).is_err());
            shell.thread_browser.tabs[&tab].picturing.set(false);
            assert!(shell.close_finished_tab("another", &id).is_err());
            let old = shell.active.replace(tab);
            assert!(shell.close_finished_tab("run", &id).is_err());
            shell.active = old;
            shell.places.insert(tab, Place::Today(space));
            assert!(shell.close_finished_tab("run", &id).is_err());
            shell.places.insert(tab, Place::Thread { space, owner });
            assert_eq!(
                shell.close_finished_tab("run", &id).unwrap(),
                json!({"closeRequested":true})
            );
            assert!(shell.is_agent_tab(tab));
            assert!(shell.close_finished_tab("run", &id).is_err());
        })
        .unwrap();
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            assert_eq!(shell.tabs().len(), 1);
            assert!(shell.thread_browser.tabs.is_empty());
        })
        .unwrap();
}

#[cfg(feature = "mock-test")]
#[gpui::test]
fn takeover_before_the_first_lease_blocks_pending_and_stale_calls(cx: &mut gpui::TestAppContext) {
    let (_mock, window) = crate::shell::mock::tests::browser(cx);
    window
        .update(cx, |shell, _, cx| {
            let tab = shell
                .tabs()
                .iter()
                .find(|row| Some(row.tab) != shell.active)
                .unwrap()
                .tab;
            let mut work = AgentTab::new("run".into(), "thread".into());
            let id = work.id.clone();
            work.dispatch_serial = 1;
            shell.thread_browser.tabs.insert(tab, work);
            shell.take_over_tab("thread", tab, cx);
            assert!(shell.thread_browser.tabs[&tab].paused);
            assert_eq!(shell.lease_for_call(tab, &id, 1), Err(Error::Gone));
            shell.give_back_browser_tab("thread", tab, cx);
            assert!(!shell.thread_browser.tabs[&tab].paused);
            assert_eq!(shell.lease_for_call(tab, &id, 1), Err(Error::Gone));
            assert!(shell.thread_browser.tabs[&tab].lease.is_none());
        })
        .unwrap();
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
    let reply = Err(leases::MOVED_ON.to_owned());
    assert_eq!(
        tab.lose_lease(),
        (vec![json!({"id": "held"})], Some((act, reply)))
    );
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
fn an_approved_request_is_reported_whatever_became_of_the_other_one() {
    let act = json!({"id": "1", "call": {"method": "act"}});
    let mut tab = leased();
    let held = |tab: &mut AgentTab| {
        tab.active = Some(act.clone());
        tab.result = Some(json!({"stopped": "approval_required"}));
        tab.approvals = vec![json!({"id": "telemetry"})];
    };
    for approved_first in [true, false] {
        held(&mut tab);
        let answers = [Ok(()), Err("The user denied the browser request")];
        let [first, last] = if approved_first {
            answers
        } else {
            [answers[1], answers[0]]
        };
        assert_eq!(tab.request_over(first), None);
        tab.approvals.clear();
        let (frame, reply) = tab.request_over(last).expect("the act's reply");
        assert_eq!(frame, act);
        let reply = reply.expect("the approved request went out");
        assert_eq!(reply["approval"], "approved");
        assert_eq!(reply["withheld"], "The user denied the browser request");
    }
    held(&mut tab);
    assert_eq!(tab.request_over(Ok(())), None);
    let (_, reply) = tab.lose_lease().1.expect("the act's reply");
    assert_eq!(reply.expect("it went out")["approval"], "approved");
    held(&mut tab);
    tab.approvals.clear();
    let (_, reply) = tab.request_over(Err("no")).expect("the act's reply");
    assert_eq!(reply, Err("no".into()));
}

#[test]
fn a_read_the_question_cut_off_runs_after_the_answer() {
    let read = json!({"id": "1", "call": {"method": "snapshot"}});
    let mut tab = leased();
    tab.active = Some(read.clone());
    // Nothing is held, so the refusal stands.
    assert!(!tab.read_again());
    tab.approvals.push(json!({"id": "held"}));
    assert!(tab.read_again());
    assert_eq!(tab.next_call(), None);
    tab.approvals.clear();
    tab.mark_waited();
    let next = tab.next_call().expect("the read runs again");
    assert_eq!((&next["id"], &next["waited"]), (&read["id"], &json!(true)));
    // An act may have done part of its work.
    tab.active = Some(json!({"id": "2", "call": {"method": "act"}}));
    tab.approvals.push(json!({"id": "held"}));
    assert!(!tab.read_again());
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

#[test]
fn only_an_address_that_is_a_download_says_so() {
    let mut tab = leased();
    // The page is open, so a file it offers isn't the address.
    tab.opened_a_download(Err("jaal refused it."));
    assert_eq!(tab.download, None);
    tab.opening = true;
    tab.opened_a_download(Err("jaal refused it."));
    assert_eq!(
        tab.download,
        Some(Err(
            "The address is a download, not a page. jaal refused it.".into()
        ))
    );
}

/// Gives the first tab of a mock browser to an agent.
#[cfg(feature = "mock-test")]
fn give_tab(shell: &mut Shell) -> BrowserLease {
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
    lease
}

#[cfg(feature = "mock-test")]
#[gpui::test]
fn picking_too_many_files_keeps_the_question_and_says_why(cx: &mut gpui::TestAppContext) {
    let (_mock, window) = crate::shell::mock::tests::browser(cx);
    window
        .update(cx, |shell, _, cx| {
            let lease = give_tab(shell);
            let json =
                json!({"id": "held", "kind": "upload", "method": "Upload", "choosing": true})
                    .to_string();
            shell.on_thread_browser_event(&Event::BrowserApproval { lease, json }, cx);
            let files = vec![r"C:\photo.jpg".to_owned(); 101];
            shell.supply_upload(lease.tab, "held".into(), files, cx);
            let held = &shell.thread_browser.tabs[&lease.tab].approvals;
            assert_eq!(held.len(), 1);
            assert_eq!(held[0]["problem"], "too_many");
            // The card's button opens the picker again.
            assert_eq!(held[0]["choosing"], false);
        })
        .unwrap();
}

#[cfg(feature = "mock-test")]
#[gpui::test]
fn a_question_goes_away_when_the_browser_ends_its_request(cx: &mut gpui::TestAppContext) {
    let (_mock, window) = crate::shell::mock::tests::browser(cx);
    window
        .update(cx, |shell, _, cx| {
            let lease = give_tab(shell);
            let tab = lease.tab;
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
