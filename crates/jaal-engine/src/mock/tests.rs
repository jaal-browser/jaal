use super::*;
use futures::StreamExt;

fn next(events: &mut UnboundedReceiver<Event>) -> Event {
    events
        .next()
        .now_or_never()
        .flatten()
        .expect("engine event")
}

fn states(events: &mut UnboundedReceiver<Event>) -> Vec<TabState> {
    std::iter::from_fn(|| events.next().now_or_never().flatten())
        .filter_map(|event| match event {
            Event::TabState(state) => Some(state),
            _ => None,
        })
        .collect()
}

use futures::FutureExt;

#[test]
fn find_in_the_mock_page_counts_and_cycles_through_its_title_and_url() {
    let (mock, mut events) = MockEngine::new();
    let engine = mock.engine();
    let window = engine.create_window().unwrap();
    let tab = engine.open_tab(window, START_PAGES[0], true).unwrap();
    states(&mut events);

    let mut find = |text, forward, matches, active| {
        engine.find(tab, text, forward, false).unwrap();
        assert_eq!(
            next(&mut events),
            Event::FindResult {
                tab,
                matches,
                active,
                last: true
            }
        );
    };
    find("RUST", true, 2, 1);
    find("rust", true, 2, 2);
    find("rust", true, 2, 1);
    find("rust", false, 2, 2);
    engine.stop_finding(tab).unwrap();
    find("rust", true, 2, 1);
    find("unmatched query", true, 0, 0);
}

#[test]
fn foreground_tabs_load_close_and_reopen_with_their_history() {
    let (mock, mut events) = MockEngine::new();
    let engine = mock.engine();
    assert_eq!(next(&mut events), Event::Started);
    let window = engine.create_window().unwrap();
    let other = engine.open_tab(window, START_PAGES[0], true).unwrap();
    let tab = engine.open_tab(window, START_PAGES[1], true).unwrap();

    let Event::TabInserted(first) = next(&mut events) else {
        panic!("expected the first tab's insertion");
    };
    assert_eq!(
        (first.tab, first.index, first.active),
        (other, Some(0), true)
    );
    assert!(first.loading);
    let opened = states(&mut events);
    assert!(
        opened
            .iter()
            .any(|state| state.tab == other && !state.active)
    );
    assert!(
        opened
            .iter()
            .any(|state| state.tab == tab && state.active && state.loading)
    );

    engine.finish_mock_loads().unwrap();
    let loaded = states(&mut events);
    assert_eq!(loaded.len(), 2);
    assert!(loaded.iter().all(|state| !state.loading));

    engine.load(tab, "https://example.net/first").unwrap();
    engine.navigate(tab, NavAction::Back).unwrap();
    let states_after_back = states(&mut events);
    let back = states_after_back.last().unwrap();
    assert_eq!((&*back.title, &*back.url), ("GPUI", "https://gpui.rs/"));
    assert!(!back.can_go_back && back.can_go_forward);

    engine.close_tab(tab).unwrap();
    assert_eq!(
        next(&mut events),
        Event::TabRemoved {
            tab,
            window_closing: false,
            closed_before_commit: false,
        }
    );
    assert_eq!(states(&mut events)[0].tab, other);
    assert_eq!(engine.activate_tab(tab), Err(Error::Gone));
    engine.restore_closed_tab(window).unwrap();
    let Event::TabInserted(restored) = next(&mut events) else {
        panic!("expected the reopened tab's insertion");
    };
    assert_ne!(restored.tab, tab);
    assert_eq!(restored.index, Some(1));
    assert!(restored.active && restored.can_go_forward);
    engine.navigate(restored.tab, NavAction::Forward).unwrap();
    let states_after_forward = states(&mut events);
    let forward = states_after_forward.last().unwrap();
    assert_eq!(forward.url, "https://example.net/first");
    assert!(forward.can_go_back && !forward.can_go_forward);
}

#[test]
fn suggestions_report_the_latest_query_and_clear_when_the_bar_closes() {
    let (mock, mut events) = MockEngine::new();
    let engine = mock.engine();
    assert_eq!(next(&mut events), Event::Started);
    let window = engine.create_window().unwrap();
    engine.suggest(window, "example.o", 9, false).unwrap();
    assert_eq!(next(&mut events), Event::SuggestionsChanged(window));
    let suggestions = engine.suggestions(window).unwrap();
    assert!(suggestions.done);
    assert_eq!(suggestions.text, "example.o");
    assert_eq!(suggestions.matches.len(), 1);
    let first = &suggestions.matches[0];
    assert_eq!(
        (
            &*first.kind,
            &*first.description,
            &*first.url,
            &*first.inline
        ),
        ("history", "Example Domain", "https://example.org/", "rg/")
    );
    engine.suggest(window, "example.o", 9, true).unwrap();
    assert!(
        engine.suggestions(window).unwrap().matches[0]
            .inline
            .is_empty()
    );
    engine.stop_suggesting(window).unwrap();
    assert_eq!(engine.suggestions(window).unwrap(), Suggestions::default());
    assert_eq!(engine.suggest(window, "é", 1, false), Err(Error::Invalid));
}

#[test]
fn closing_a_window_invalidates_its_handles_and_chromium_calls_explain_the_limit() {
    let (mock, mut events) = MockEngine::new();
    let engine = mock.engine();
    let window = engine.create_window().unwrap();
    let untouched = engine.create_window().unwrap();
    let tab = engine.open_tab(window, START_PAGES[0], true).unwrap();
    states(&mut events);
    assert_eq!(
        engine.tab_command(tab, TabCommand::Print),
        Err(Error::NotInMock)
    );
    assert_eq!(
        engine.site_autoplay(window, START_PAGES[0]),
        Err(Error::NotInMock)
    );
    assert_eq!(
        engine.set_site_autoplay(window, START_PAGES[0], true),
        Err(Error::NotInMock)
    );
    engine.close_window(window).unwrap();
    assert_eq!(
        next(&mut events),
        Event::TabRemoved {
            tab,
            window_closing: true,
            closed_before_commit: false,
        }
    );
    assert_eq!(next(&mut events), Event::WindowClosed(window));
    assert_eq!(
        engine.open_tab(window, START_PAGES[0], true),
        Err(Error::Gone)
    );
    assert_eq!(engine.navigate(tab, NavAction::Reload), Err(Error::Gone));
    assert!(engine.open_tab(untouched, START_PAGES[0], true).is_ok());
    drop(mock);
    assert_eq!(engine.create_window(), Err(Error::Gone));
}

#[test]
fn filling_a_value_seals_the_tab_unless_the_site_or_the_vault_refuses() {
    let (mock, _events) = MockEngine::new();
    let engine = mock.engine();
    let window = engine.create_window().unwrap();
    let fill = |tab| {
        let (send, receive) = std::sync::mpsc::channel();
        let lease = crate::BrowserLease { tab, epoch: 1 };
        let sent = engine.vault_fill_value(lease, "e5", "correct horse 9", move |status| {
            send.send(status).unwrap();
        });
        assert_eq!(sent, Ok(()));
        receive.try_recv().unwrap().unwrap()
    };
    let plain = engine
        .open_tab(window, "http://example.org/", true)
        .unwrap();
    assert_eq!(fill(plain), "wrong_site");
    let tab = engine
        .open_tab(window, "https://example.org/", true)
        .unwrap();
    assert_eq!(fill(tab), "filled");
    assert_eq!(engine.vault_sealed(tab), Ok(true));
    assert_eq!(engine.vault_sealed(plain), Ok(false));
    engine.vault_lock(window).unwrap();
    assert_eq!(fill(tab), "locked");
}
