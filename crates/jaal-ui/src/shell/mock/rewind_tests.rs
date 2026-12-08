//! Library › Rewind against the scripted week: scrub to its moment,
//! restore it, search it, and the off, first-day and paused states.

use super::super::*;
use crate::library_view::rewind::fixture::{MOMENT_TABS, MOMENT_THREAD, MOMENT_URL};
use crate::library_view::rewind::source::Source;
use crate::library_view::rewind::{Seen, model};
use crate::library_view::{LibraryView, Section};
use crate::sidebar::Node;
use gpui::{Entity, TestAppContext};
use jaal_engine::mock::MockEngine;

/// Yesterday's first stretch is five stretches before "TLBs and paging",
/// whose seventh page, the Wikipedia one, opens at 3:40 PM.
const TO_THE_MOMENT: &str = "home shift-right shift-right shift-right shift-right shift-right \
                             right right right right right right";

fn browser(cx: &mut TestAppContext, ai_on: bool) -> (MockEngine, gpui::WindowHandle<Shell>) {
    let (mock, events) = MockEngine::new();
    let window = cx.update(|cx| {
        crate::bind_keys(cx);
        crate::start_browser(
            mock.engine(),
            Config {
                urls: vec!["https://example.com/".into(), "https://example.org/".into()],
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
    window
        .update(cx, |shell, _, _| {
            shell.settings.rewind.enabled = true;
            shell.settings.ai.enabled = ai_on;
        })
        .expect("shell");
    (mock, window)
}

/// Adds a space named School, as the fixture's moment was in, and leaves
/// the first space active.
fn add_school(window: gpui::WindowHandle<Shell>, cx: &mut TestAppContext) -> Id {
    window
        .update(cx, |shell, _, _| {
            let mut school = shell.layout.active().clone();
            school.id = shell.layout.new_id();
            school.name = "School".into();
            school.pinned.clear();
            let id = school.id;
            shell.layout.spaces.push(school);
            id
        })
        .expect("shell")
}

fn open_rewind(window: gpui::WindowHandle<Shell>, cx: &mut TestAppContext) -> Entity<LibraryView> {
    cx.simulate_keystrokes(window.into(), "ctrl-shift-h");
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            shell
                .library_view
                .as_ref()
                .expect("the Library opened")
                .entity
                .clone()
        })
        .expect("shell")
}

fn keys(window: gpui::WindowHandle<Shell>, keys: &str, cx: &mut TestAppContext) {
    for key in keys.split_whitespace() {
        cx.simulate_keystrokes(window.into(), key);
        cx.run_until_parked();
    }
}

fn seen(library: &Entity<LibraryView>, cx: &mut TestAppContext) -> Seen {
    library.read_with(cx, |view, _| view.rewind_seen())
}

fn yesterday() -> String {
    let offset = library::local_offset();
    let today = model::day_of(library::now() * 1000, offset);
    model::day_title(today - 1, today)
}

#[gpui::test]
fn scrubbing_to_the_moment_shows_its_page_tabs_and_thread(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    let library = open_rewind(window, cx);
    assert!(seen(&library, cx).at_now);
    keys(window, "pageup", cx);
    keys(window, TO_THE_MOMENT, cx);
    let seen = seen(&library, cx);
    assert_eq!(seen.date, yesterday());
    assert_eq!(seen.time, "3:40 PM");
    assert_eq!(seen.stretch.as_deref(), Some("TLBs and paging"));
    let urls: Vec<&str> = MOMENT_TABS.iter().map(|(url, _)| *url).collect();
    assert_eq!(seen.tabs, urls);
    assert_eq!(seen.threads, [MOMENT_THREAD]);
}

#[gpui::test]
fn restore_opens_the_tabs_in_a_new_folder_and_leaves_today_alone(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    let school = add_school(window, cx);
    let (first, today_before) = window
        .update(cx, |shell, _, _| {
            let first = shell.layout.active_space;
            (first, shell.today_tabs(first))
        })
        .expect("shell");
    let tabs_before = window.update(cx, |shell, _, _| shell.tabs().len()).expect("shell");
    let library = open_rewind(window, cx);
    keys(window, "pageup", cx);
    keys(window, TO_THE_MOMENT, cx);
    keys(window, "shift-enter", cx);
    assert!(seen(&library, cx).restoring);
    keys(window, "enter", cx);
    let folder = window
        .update(cx, |shell, _, _| {
            assert!(shell.library_view.is_none(), "the Library closes");
            assert_eq!(shell.layout.active_space, school);
            assert_eq!(shell.today_tabs(first), today_before, "Today is untouched");
            let space = shell.layout.space(school).expect("School");
            let [Node::Folder { id, title, children, .. }] = space.pinned.as_slice() else {
                panic!("expected one new folder, got {:?}", space.pinned);
            };
            assert_eq!(title, "TLBs and paging");
            let urls: Vec<&str> = children
                .iter()
                .map(|node| match node {
                    Node::Item(saved) => saved.url.as_str(),
                    Node::Folder { .. } => "a folder",
                })
                .collect();
            let expected: Vec<&str> = MOMENT_TABS.iter().map(|(url, _)| *url).collect();
            assert_eq!(urls, expected);
            let toast = shell.toast.as_ref().expect("a toast");
            assert_eq!(
                toast.text,
                format!("Restored 7 tabs from {}, 3:40 PM", yesterday().split(',').next().unwrap())
            );
            assert_eq!(toast.action.map(|(label, _)| label), Some("Undo"));
            *id
        })
        .expect("shell");
    window
        .update(cx, |shell, _, _| {
            let open: Vec<&str> = shell.tabs().iter().map(|row| row.url.as_str()).collect();
            assert_eq!(open.len(), tabs_before + 1, "only the front tab opens: {open:?}");
            assert!(open.contains(&MOMENT_URL));
        })
        .expect("shell");
    window
        .update(cx, |shell, _, cx| shell.undo_rewind_restore(folder, cx))
        .expect("shell");
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| {
            assert!(shell.layout.space(school).expect("School").pinned.is_empty());
            assert!(shell.tabs().iter().all(|row| row.url != MOMENT_URL));
            assert_eq!(shell.today_tabs(first), today_before);
        })
        .expect("shell");
}

#[gpui::test]
fn searching_finds_the_phrase_and_enter_puts_the_playhead_on_it(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    let library = open_rewind(window, cx);
    keys(window, "/ t l b space m i s s", cx);
    let hits = seen(&library, cx).hits;
    let at = hits
        .iter()
        .position(|url| url == MOMENT_URL)
        .expect("the Wikipedia page matches");
    for _ in 0..at {
        keys(window, "down", cx);
    }
    keys(window, "enter", cx);
    let seen = seen(&library, cx);
    assert!(seen.hits.is_empty(), "Enter ends the search");
    assert_eq!(seen.date, yesterday());
    assert_eq!(seen.time, "3:40 PM");
    library.read_with(cx, |view, _| assert!(view.query_text.is_empty()));
}

#[gpui::test]
fn with_ai_off_stretches_are_named_by_rule_and_threads_are_not_listed(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, false);
    let library = open_rewind(window, cx);
    keys(window, "pageup", cx);
    keys(window, TO_THE_MOMENT, cx);
    let seen = seen(&library, cx);
    assert_eq!(seen.stretch.as_deref(), Some("“tlb reach formula”"));
    assert!(seen.threads.is_empty());
    assert_eq!(seen.tabs.len(), 7);
}

#[gpui::test]
fn escape_closes_the_popover_then_returns_to_now_then_closes(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    let library = open_rewind(window, cx);
    keys(window, "pageup", cx);
    keys(window, TO_THE_MOMENT, cx);
    keys(window, "shift-enter", cx);
    keys(window, "escape", cx);
    let after_one = seen(&library, cx);
    assert!(!after_one.restoring);
    assert_eq!(after_one.time, "3:40 PM");
    keys(window, "escape", cx);
    assert!(seen(&library, cx).at_now);
    keys(window, "escape", cx);
    window
        .update(cx, |shell, _, _| assert!(shell.library_view.is_none()))
        .expect("shell");
}

#[gpui::test]
fn the_first_day_says_rewind_starts_now(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    let library = open_rewind(window, cx);
    let now = library::now() * 1000;
    library.update(cx, |view, cx| {
        view.set_rewind_source(Source::empty_fixture(now, library::local_offset()), cx);
    });
    cx.run_until_parked();
    let seen = seen(&library, cx);
    assert!(seen.first_day);
    assert_eq!(seen.summary, "Nothing recorded yet");
    assert!(seen.status.is_some_and(|status| status.starts_with("Recording since")));
}

#[gpui::test]
fn pausing_hatches_the_rest_of_today(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, true);
    let library = open_rewind(window, cx);
    window
        .update(cx, |shell, _, cx| shell.set_rewind_paused(true, cx))
        .expect("shell");
    cx.run_until_parked();
    assert_eq!(seen(&library, cx).paused_spans, 1);
    window
        .update(cx, |shell, _, cx| shell.set_rewind_paused(false, cx))
        .expect("shell");
    cx.run_until_parked();
    assert_eq!(seen(&library, cx).paused_spans, 0);
}

#[gpui::test]
fn rewind_off_offers_its_own_switch(cx: &mut TestAppContext) {
    let (_mock, window) = browser(cx, false);
    window
        .update(cx, |shell, _, _| shell.settings.rewind.enabled = false)
        .expect("shell");
    let library = open_rewind(window, cx);
    library.read_with(cx, |view, _| assert_eq!(view.section, Section::Rewind));
    window
        .update(cx, |shell, _, cx| shell.set_rewind_enabled(true, cx))
        .expect("shell");
    cx.run_until_parked();
    window
        .update(cx, |shell, _, _| assert!(shell.settings.rewind.enabled))
        .expect("shell");
    assert!(!seen(&library, cx).summary.is_empty());
}
