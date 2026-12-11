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
